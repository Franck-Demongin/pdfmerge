use anyhow::Result;
use clap::Parser;
use pdfmerge_core::output::{ensure_pdf_extension, resolve_output_path, validate_output};
use pdfmerge_core::{
    LayoutOptions, PageSpec, PaperSize, Progress, SourceEntry, SourceKind, merge_with_layout,
    plan_image, probe_image, render_report, sources,
};

/// Interface en ligne de commande.
#[derive(Parser)]
#[command(
    name = "pdfmerge",
    version,
    about = "Fusion de PDF et d'images avec selection de pages"
)]
pub struct Cli {
    /// Fichiers PDF, images, dossiers, ou chemins avec une selection (ex. a.pdf[3-6,1]).
    #[arg(value_name = "ENTREE")]
    pub inputs: Vec<String>,

    /// Fichier de sortie complet (dossier + nom).
    #[arg(short = 'o', long = "output", conflicts_with_all = ["output_dir", "name"])]
    pub output: Option<std::path::PathBuf>,

    /// Dossier de sortie.
    #[arg(short = 'd', long = "output-dir", conflicts_with = "output")]
    pub output_dir: Option<std::path::PathBuf>,

    /// Nom du fichier de sortie.
    #[arg(short = 'n', long = "name", conflicts_with = "output")]
    pub name: Option<String>,

    /// Marge d'impression des images, en millimetres.
    #[arg(long = "margin", value_name = "MM", default_value_t = 5.0)]
    pub margin: f64,

    /// Taille de feuille pour les images : A4, A3 ou SRA3.
    #[arg(long = "page-size", value_name = "FORMAT", default_value = "A4")]
    pub page_size: String,

    /// Ajuste les images a la zone imprimable.
    #[arg(long = "scale-images")]
    pub scale_images: bool,

    /// Tourne les images paysage de 90 degres avant mise a l'echelle.
    #[arg(long = "rotate-images")]
    pub rotate_images: bool,

    /// Ecrit le rapport d'execution dans un fichier texte.
    #[arg(long = "report", value_name = "CHEMIN")]
    pub report: Option<std::path::PathBuf>,

    /// Ecrase la sortie existante.
    #[arg(short = 'f', long = "force")]
    pub force: bool,

    /// Affiche le plan sans ecrire le fichier.
    #[arg(long = "dry-run")]
    pub dry_run: bool,

    /// Sortie silencieuse.
    #[arg(short = 'q', long = "quiet")]
    pub quiet: bool,

    /// Sortie detaillee.
    #[arg(short = 'v', long = "verbose")]
    pub verbose: bool,

    /// Force le lancement de l'interface graphique.
    #[arg(long = "gui")]
    pub gui: bool,
}

#[derive(Debug)]
enum CliError {
    Usage(String),
    Selection(String),
    PdfRead(String),
    Output(String),
}

impl CliError {
    const fn code(&self) -> i32 {
        match self {
            Self::Usage(_) => 1,
            Self::Selection(_) => 2,
            Self::PdfRead(_) => 3,
            Self::Output(_) => 4,
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Usage(message)
            | Self::Selection(message)
            | Self::PdfRead(message)
            | Self::Output(message) => message,
        }
    }
}

fn map_source_error(path: &std::path::Path, error: &pdfmerge_core::SourceError) -> CliError {
    match error {
        pdfmerge_core::SourceError::ReadDirectory { source, .. }
        | pdfmerge_core::SourceError::ReadFile { source, .. } => {
            if source.kind() == std::io::ErrorKind::NotFound {
                CliError::PdfRead(format!("source introuvable : {}", path.display()))
            } else {
                CliError::PdfRead(format!("impossible de lire {} : {source}", path.display()))
            }
        }
        pdfmerge_core::SourceError::Unsupported { .. } => CliError::Usage(format!(
            "type de fichier non pris en charge : {}",
            path.display()
        )),
    }
}

fn parse_source(value: &str) -> Result<(std::path::PathBuf, Option<String>), CliError> {
    let trimmed = value.trim();
    if let Some(close) = trimmed.rfind(']') {
        if close == trimmed.len().saturating_sub(1) {
            if let Some(open) = trimmed.rfind('[') {
                if open > 0 {
                    let path = trimmed[..open].trim();
                    let selection = &trimmed[open + 1..close];
                    if path.is_empty() {
                        return Err(CliError::Usage(
                            "chemin source vide avant la selection".to_owned(),
                        ));
                    }
                    return Ok((std::path::PathBuf::from(path), Some(selection.to_owned())));
                }
            }
        }
    }
    Ok((std::path::PathBuf::from(trimmed), None))
}

fn parse_selection(path: &std::path::Path, selection: &str) -> Result<PageSpec, CliError> {
    PageSpec::parse(selection).map_err(|error| {
        CliError::Selection(format!(
            "selection invalide pour {} : {error}",
            path.display()
        ))
    })
}

fn expand_sources(cli: &Cli) -> Result<Vec<SourceEntry>, CliError> {
    if cli.inputs.is_empty() {
        return Err(CliError::Usage("aucune entree a traiter".to_owned()));
    }

    let mut sources = Vec::new();
    for input in &cli.inputs {
        let (path, selection) = parse_source(input)?;
        let direct_kind = SourceKind::from_path(&path);

        if let Some(selection) = selection.as_ref() {
            parse_selection(&path, selection)?;
            if direct_kind == Some(SourceKind::Image) {
                return Err(CliError::Selection(format!(
                    "la selection de pages ne s'applique pas a une image : {}",
                    path.display()
                )));
            }
        }

        let expanded =
            sources::expand_input(&path).map_err(|error| map_source_error(&path, &error))?;
        for mut entry in expanded {
            if let Some(selection) = selection.as_ref() {
                // Sur un dossier mixte, la selection s'applique aux PDFs.
                if SourceKind::from_path(&entry.path) == Some(SourceKind::Pdf) {
                    entry.spec = parse_selection(&entry.path, selection)?;
                }
            }
            sources.push(entry);
        }
    }
    if sources.is_empty() {
        return Err(CliError::Usage(
            "aucun fichier PDF ou image trouve".to_owned(),
        ));
    }
    Ok(sources)
}

fn build_layout(cli: &Cli) -> Result<LayoutOptions, CliError> {
    let paper_size = PaperSize::parse(&cli.page_size).ok_or_else(|| {
        CliError::Usage(format!(
            "format de feuille inconnu : {} (valeurs acceptees : A4, A3, SRA3)",
            cli.page_size
        ))
    })?;
    let layout = LayoutOptions::new(paper_size, cli.margin, cli.scale_images, cli.rotate_images);
    layout
        .printable_area()
        .map_err(|error| CliError::Usage(error.to_string()))?;
    Ok(layout)
}

fn format_pages(pages: &[u32]) -> String {
    if pages.len() > 24 {
        let mut head = pages[..12]
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        head.push_str("...");
        head
    } else {
        pages
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn run(cli: Cli) -> i32 {
    match run_inner(cli) {
        Ok(()) => 0,
        Err(error) => {
            let stderr = std::io::stderr();
            writeln_simple(stderr, error.message());
            error.code()
        }
    }
}

fn run_inner(cli: Cli) -> Result<(), CliError> {
    let layout = build_layout(&cli)?;
    let sources = expand_sources(&cli)?;
    let first = sources
        .first()
        .map(|source| source.path.clone())
        .ok_or_else(|| CliError::Usage("aucune entree a traiter".to_owned()))?;

    // Preflight so read errors have the right exit code before writing.
    for entry in &sources {
        match SourceKind::from_path(&entry.path) {
            Some(SourceKind::Pdf) => {
                let document = lopdf::Document::load(&entry.path).map_err(|error| {
                    CliError::PdfRead(format!(
                        "impossible de lire {} : {error}",
                        entry.path.display()
                    ))
                })?;
                if document.is_encrypted() {
                    return Err(CliError::PdfRead(format!(
                        "fichier PDF chiffre non pris en charge : {}",
                        entry.path.display()
                    )));
                }
                let count = document.get_pages().len() as u32;
                entry
                    .spec
                    .resolve(count)
                    .map_err(|error| CliError::Selection(error.to_string()))?;
            }
            Some(SourceKind::Image) => {
                let probe = probe_image(&entry.path).map_err(|error| {
                    CliError::PdfRead(format!(
                        "impossible de lire l'image {} : {error}",
                        entry.path.display()
                    ))
                })?;
                plan_image(&probe, &layout).map_err(|error| CliError::Usage(error.to_string()))?;
            }
            None => {
                return Err(CliError::Usage(format!(
                    "type de fichier non pris en charge : {}",
                    entry.path.display()
                )));
            }
        }
    }

    let output = if let Some(path) = cli.output.clone() {
        ensure_pdf_extension(path)
    } else {
        resolve_output_path(
            &first,
            cli.output_dir.as_ref().map(std::path::Path::new),
            cli.name.as_deref(),
        )
    };

    if cli.dry_run {
        for entry in &sources {
            match SourceKind::from_path(&entry.path) {
                Some(SourceKind::Pdf) => {
                    let document = lopdf::Document::load(&entry.path).map_err(|error| {
                        CliError::PdfRead(format!(
                            "impossible de lire {} : {error}",
                            entry.path.display()
                        ))
                    })?;
                    let count = document.get_pages().len() as u32;
                    let pages = entry
                        .spec
                        .resolve(count)
                        .map_err(|error| CliError::Selection(error.to_string()))?;
                    println!(
                        "{} ({} pages) -> {}",
                        entry.path.display(),
                        count,
                        format_pages(&pages)
                    );
                }
                Some(SourceKind::Image) => {
                    let probe = probe_image(&entry.path).map_err(|error| {
                        CliError::PdfRead(format!(
                            "impossible de lire l'image {} : {error}",
                            entry.path.display()
                        ))
                    })?;
                    let plan = plan_image(&probe, &layout)
                        .map_err(|error| CliError::Usage(error.to_string()))?;
                    let (width, height) = probe.oriented_dimensions();
                    println!(
                        "{} (image {}x{} px) -> {:.1} x {:.1} mm | {:.0} dpi | rotation {} deg",
                        entry.path.display(),
                        width,
                        height,
                        pdfmerge_core::pt_to_mm(plan.display_width_pt),
                        pdfmerge_core::pt_to_mm(plan.display_height_pt),
                        plan.effective_dpi,
                        plan.rotation_degrees
                    );
                }
                None => {}
            }
        }
        println!("Sortie : {}", output.display());
        return Ok(());
    }

    validate_output(
        &output,
        &sources
            .iter()
            .map(|source| source.path.clone())
            .collect::<Vec<_>>(),
        cli.force,
    )
    .map_err(map_output_error)?;

    let request = pdfmerge_core::MergeRequest {
        sources,
        output: output.clone(),
        overwrite: cli.force,
    };
    let report =
        merge_with_layout(&request, &layout, |_progress: Progress| {}).map_err(map_merge_error)?;

    if let Some(report_path) = cli.report.clone() {
        let report_path = ensure_txt_extension(report_path);
        let text = render_report(&report, &layout);
        std::fs::write(&report_path, text).map_err(|error| {
            CliError::Output(format!(
                "impossible d'ecrire le rapport {} : {error}",
                report_path.display()
            ))
        })?;
        if !cli.quiet {
            println!("Rapport : {}", report_path.display());
        }
    }

    if cli.verbose {
        print!("{}", render_report(&report, &layout));
    }

    if !cli.quiet {
        println!("Cree : {}", output.display());
    }
    Ok(())
}

fn ensure_txt_extension(path: std::path::PathBuf) -> std::path::PathBuf {
    if path.extension().is_some() {
        path
    } else {
        path.with_extension("txt")
    }
}

fn map_output_error(error: pdfmerge_core::MergeError) -> CliError {
    match error {
        pdfmerge_core::MergeError::OutputExists(path) => CliError::Output(format!(
            "la sortie existe deja : {} (utiliser --force)",
            path.display()
        )),
        pdfmerge_core::MergeError::OutputOverwritesSource(path) => CliError::Output(format!(
            "la sortie ne peut pas ecraser une source : {}",
            path.display()
        )),
        other => CliError::Output(other.to_string()),
    }
}

fn map_merge_error(error: pdfmerge_core::MergeError) -> CliError {
    match error {
        pdfmerge_core::MergeError::Selection { .. }
        | pdfmerge_core::MergeError::ImageSelection(_) => CliError::Selection(error.to_string()),
        pdfmerge_core::MergeError::Encrypted(path) => CliError::PdfRead(format!(
            "fichier PDF chiffre non pris en charge : {}",
            path.display()
        )),
        pdfmerge_core::MergeError::Io(ref io_error) => {
            if io_error.kind() == std::io::ErrorKind::NotFound {
                CliError::PdfRead(error.to_string())
            } else {
                CliError::Output(error.to_string())
            }
        }
        pdfmerge_core::MergeError::Pdf(_)
        | pdfmerge_core::MergeError::ImageDecode { .. }
        | pdfmerge_core::MergeError::UnsupportedSource(_) => CliError::PdfRead(error.to_string()),
        pdfmerge_core::MergeError::OutputExists(path) => CliError::Output(format!(
            "la sortie existe deja : {} (utiliser --force)",
            path.display()
        )),
        pdfmerge_core::MergeError::OutputOverwritesSource(path) => CliError::Output(format!(
            "la sortie ne peut pas ecraser une source : {}",
            path.display()
        )),
        pdfmerge_core::MergeError::NoSources | pdfmerge_core::MergeError::InvalidLayout(_) => {
            CliError::Usage(error.to_string())
        }
        pdfmerge_core::MergeError::ImageEncode(_) => CliError::Output(error.to_string()),
    }
}

fn writeln_simple(mut writer: std::io::Stderr, message: &str) {
    use std::io::Write;
    let _ = writeln!(writer, "{message}");
}
