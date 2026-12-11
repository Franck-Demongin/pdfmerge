use std::fmt::Write;

use crate::geometry::{LayoutOptions, pt_to_mm};
use crate::{MergeReport, ReportItem, SourceKind};

/// Rend le rapport d'exécution sous forme de texte déterministe.
pub fn render_report(report: &MergeReport, options: &LayoutOptions) -> String {
    let mut output = String::new();
    let (paper_width_mm, paper_height_mm) = options.paper_size.dimensions_mm();

    let _ = writeln!(output, "PDFMerge report v1");
    let _ = writeln!(output, "Date: {}", report.started_at);
    let _ = writeln!(
        output,
        "Options: feuille={} ({:.1} x {:.1} mm), marge={:.1} mm, dpi=300,",
        options.paper_size.label(),
        paper_width_mm,
        paper_height_mm,
        options.margin_mm
    );
    let _ = writeln!(
        output,
        "         echelle_images={}, rotation_images_paysage={}",
        yes_no(options.scale_images),
        yes_no(options.rotate_landscape_images)
    );
    let _ = writeln!(output);
    let _ = writeln!(output, "Sortie: {}", report.output.display());
    let _ = writeln!(
        output,
        "Pages: {} | PDF: {} | Images: {} | Taille: {} | Duree: {}",
        report.page_count,
        report.pdf_page_count,
        report.image_page_count,
        human_size(report.output_bytes),
        human_duration(report.duration_ms)
    );
    let _ = writeln!(output);
    let _ = writeln!(output, "Sources:");

    for (index, item) in report.items.iter().enumerate() {
        render_item(&mut output, index + 1, item);
    }

    let _ = writeln!(output);
    let _ = writeln!(output, "Limites:");
    let _ = writeln!(
        output,
        "- profils ICC et CMYK non conserves (conversion sRGB)"
    );
    let _ = writeln!(
        output,
        "- les PDFs conservent leur taille et leur orientation d'origine"
    );

    let _ = writeln!(output);
    let _ = writeln!(output, "Avertissements:");
    if report.warnings.is_empty() {
        let _ = writeln!(output, "- aucune");
    } else {
        for warning in &report.warnings {
            match &warning.path {
                Some(path) => {
                    let _ = writeln!(output, "- {}: {}", path.display(), warning.message);
                }
                None => {
                    let _ = writeln!(output, "- {}", warning.message);
                }
            }
        }
    }

    output
}

fn render_item(output: &mut String, index: usize, item: &ReportItem) {
    match item.kind {
        SourceKind::Pdf => {
            let _ = writeln!(
                output,
                "{index}. {} | PDF | {} page(s) | selection {}",
                item.path.display(),
                item.source_pages,
                format_pages(&item.selected_pages)
            );
            let _ = writeln!(
                output,
                "   -> pages {} (taille d'origine conservee)",
                format_pages(&item.selected_pages)
            );
        }
        SourceKind::Image => {
            let (source_width, source_height) = item
                .image
                .as_ref()
                .map(|image| (image.source_pixel_width, image.source_pixel_height))
                .unwrap_or((0, 0));
            let _ = writeln!(
                output,
                "{index}. {} | IMAGE | {source_width} x {source_height} px",
                item.path.display()
            );
            if let Some(image) = &item.image {
                let _ = writeln!(
                    output,
                    "   -> orientation {} | rotation {} | affichee {:.1} x {:.1} mm | echelle {:.1} % | {:.0} dpi | {}",
                    image.orientation_value,
                    image.rotation_degrees,
                    pt_to_mm(image.display_width_pt),
                    pt_to_mm(image.display_height_pt),
                    image.scale * 100.0,
                    image.effective_dpi,
                    image.encoding
                );
            }
        }
    }

    for warning in &item.warnings {
        let _ = writeln!(output, "   ! {warning}");
    }
}

fn format_pages(pages: &[u32]) -> String {
    if pages.is_empty() {
        return "aucune".to_owned();
    }
    let shown = pages
        .iter()
        .take(24)
        .map(u32::to_string)
        .collect::<Vec<_>>();
    if pages.len() > 24 {
        format!("{}...", shown.join(","))
    } else {
        shown.join(",")
    }
}

fn yes_no(value: bool) -> &'static str {
    if value { "oui" } else { "non" }
}

fn human_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    let value = bytes as f64;
    if value >= MIB {
        format!("{:.1} Mo", value / MIB)
    } else if value >= KIB {
        format!("{:.1} Ko", value / KIB)
    } else {
        format!("{bytes} o")
    }
}

fn human_duration(milliseconds: u64) -> String {
    format!("{:.1} s", milliseconds as f64 / 1000.0)
}
