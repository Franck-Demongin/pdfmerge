use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use pdfmerge_core::output;
use pdfmerge_core::sources;
use pdfmerge_core::{
    LayoutOptions, MergeError, PageSpec, PaperSize, SourceEntry, SourceKind, SpecError,
    probe_image, render_report,
};
#[cfg(target_os = "linux")]
use slint::winit_030::winit::platform::startup_notify::WindowAttributesExtStartupNotify;
#[cfg(target_os = "linux")]
use slint::winit_030::winit::window::ActivationToken;
use slint::{ComponentHandle, Model, VecModel};

#[derive(Clone)]
struct SourceState {
    path: PathBuf,
    kind: SourceKind,
    page_count: u32,
    spec_input: String,
    spec: Result<PageSpec, SpecError>,
    status: String,
    error: bool,
    image_dimensions: Option<(u32, u32)>,
}

#[derive(Clone, Default)]
struct OutputState {
    input: String,
    explicit: bool,
    cleared: bool,
    timestamp: bool,
}

#[derive(Clone)]
struct LayoutState {
    paper: PaperSize,
    margin_input: String,
    scale_images: bool,
    rotate_images: bool,
}

impl Default for LayoutState {
    fn default() -> Self {
        Self {
            paper: PaperSize::A4,
            margin_input: "5".to_owned(),
            scale_images: false,
            rotate_images: false,
        }
    }
}

fn source_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string_lossy().to_string())
}

fn source_folder(path: &std::path::Path) -> String {
    path.parent()
        .map(|parent| parent.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".to_owned())
}

fn source_panel_title(source_count: usize) -> String {
    if source_count == 0 {
        "Sources · 0 fichier".to_owned()
    } else if source_count == 1 {
        "Sources · 1 fichier".to_owned()
    } else {
        format!("Sources · {source_count} fichiers")
    }
}

fn page_word_for(count: usize) -> &'static str {
    if count > 1 { "pages" } else { "page" }
}

fn open_location(location: &PathBuf) -> Result<(), String> {
    opener::open(location)
        .map_err(|error| format!("Impossible d'ouvrir le fichier ou le dossier : {error}"))
}

fn parse_margin(input: &str) -> Result<f64, String> {
    let normalized = input.trim().replace(',', ".");
    if normalized.is_empty() {
        return Err("la marge est obligatoire".to_owned());
    }
    normalized
        .parse::<f64>()
        .map_err(|_| "marge invalide : saisissez un nombre en millimètres".to_owned())
}

fn layout_options(state: &LayoutState) -> Result<LayoutOptions, String> {
    let margin = parse_margin(&state.margin_input)?;
    let options = LayoutOptions::new(state.paper, margin, state.scale_images, state.rotate_images);
    options
        .printable_area()
        .map_err(|error| error.to_string())?;
    Ok(options)
}

fn paper_from_index(index: i32) -> PaperSize {
    match index {
        1 => PaperSize::A3,
        2 => PaperSize::Sra3,
        _ => PaperSize::A4,
    }
}

fn paper_index(paper: PaperSize) -> i32 {
    match paper {
        PaperSize::A4 => 0,
        PaperSize::A3 => 1,
        PaperSize::Sra3 => 2,
    }
}

fn default_output_path(sources: &[SourceState], timestamp: bool) -> Option<PathBuf> {
    let first = sources.first()?;
    let name = if timestamp { None } else { Some("fusion") };
    Some(output::resolve_output_path(&first.path, None, name))
}

fn output_placeholder(sources: &[SourceState], timestamp: bool) -> String {
    match default_output_path(sources, timestamp) {
        Some(path) => format!("Sortie automatique : {}", path.display()),
        None => "Sortie automatique".to_owned(),
    }
}

fn output_display(sources: &[SourceState], output: &OutputState) -> String {
    if output.explicit {
        return output.input.clone();
    }
    if output.cleared {
        return String::new();
    }
    default_output_path(sources, output.timestamp)
        .map(|path| path.display().to_string())
        .unwrap_or_default()
}

fn resolve_output_path(sources: &[SourceState], output: &OutputState) -> Result<PathBuf, String> {
    if output.explicit && !output.input.trim().is_empty() {
        let raw = PathBuf::from(output.input.trim());
        let path = if raw.is_absolute() {
            raw
        } else {
            let first = sources
                .first()
                .ok_or_else(|| "aucune source pour résoudre la sortie".to_owned())?;
            output::default_output_dir(&first.path).join(raw)
        };
        return Ok(output::ensure_pdf_extension(path));
    }

    default_output_path(sources, output.timestamp)
        .ok_or_else(|| "aucune source pour calculer la sortie".to_owned())
}

fn refresh_derived_ui(
    app: &crate::AppWindow,
    state: &Arc<Mutex<Vec<SourceState>>>,
    output_state: &Arc<Mutex<OutputState>>,
    layout_state: &Arc<Mutex<LayoutState>>,
) {
    let state_guard = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let source_count = state_guard.len();
    let total_pages: u32 = state_guard
        .iter()
        .filter_map(|item| {
            item.spec
                .as_ref()
                .ok()
                .and_then(|spec| spec.resolve(item.page_count).ok())
                .map(|pages| pages.len() as u32)
        })
        .sum();

    let status = if state_guard.is_empty() {
        "Aucune source · Ajoutez au moins un PDF ou une image.".to_owned()
    } else if state_guard.iter().any(|item| item.error) {
        format!(
            "Corrigez les sélections en rouge. · {} sources · {} {}",
            source_count,
            total_pages,
            page_word_for(total_pages as usize)
        )
    } else if source_count == 1 {
        format!(
            "1 source · {} {} · prête",
            total_pages,
            page_word_for(total_pages as usize)
        )
    } else {
        format!(
            "{} sources · {} {} · prêtes",
            source_count,
            total_pages,
            page_word_for(total_pages as usize)
        )
    };
    let level = if state_guard.is_empty() || !state_guard.iter().any(|item| item.error) {
        "neutral".to_owned()
    } else {
        "error".to_owned()
    };

    let layout_guard = layout_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let layout_error = layout_options(&layout_guard).err().unwrap_or_default();
    let output_guard = output_state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let display = output_display(&state_guard, &output_guard);
    let placeholder = output_placeholder(&state_guard, output_guard.timestamp);
    let timestamp = output_guard.timestamp;
    let timestamp_enabled = !output_guard.explicit;
    let can_merge = !state_guard.is_empty()
        && !state_guard
            .iter()
            .any(|item| item.error || item.spec.is_err())
        && layout_error.is_empty()
        && resolve_output_path(&state_guard, &output_guard).is_ok();

    let layout_paper_index = paper_index(layout_guard.paper);
    let layout_margin = layout_guard.margin_input.clone();
    let scale_images = layout_guard.scale_images;
    let rotate_images = layout_guard.rotate_images;

    drop(output_guard);
    drop(layout_guard);
    drop(state_guard);

    app.set_source_count(source_count as i32);
    app.set_source_panel_title(source_panel_title(source_count).into());
    app.set_status_text(status.into());
    app.set_status_level(level.into());
    app.set_output_path_str(display.into());
    app.set_output_placeholder(placeholder.into());
    app.set_output_timestamp(timestamp);
    app.set_output_timestamp_enabled(timestamp_enabled);
    app.set_layout_margin_str(layout_margin.into());
    app.set_layout_paper_index(layout_paper_index);
    app.set_layout_scale_images(scale_images);
    app.set_layout_rotate_images(rotate_images);
    app.set_layout_error(layout_error.into());
    app.set_can_merge(can_merge);
}

pub fn run() {
    #[cfg(target_os = "linux")]
    let selector = slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attributes| {
            match std::env::var("XDG_ACTIVATION_TOKEN")
                .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
            {
                Ok(token) => attributes.with_activation_token(ActivationToken::from_raw(token)),
                Err(_) => attributes,
            }
        });

    #[cfg(not(target_os = "linux"))]
    let selector = slint::BackendSelector::new().backend_name("winit".into());

    let selected = selector.select();
    if let Err(error) = selected {
        eprintln!("sélection du backend Slint impossible : {error}");
    }

    if let Err(error) = slint::set_xdg_app_id("io.github.Franck-Demongin.PDFMerge") {
        eprintln!("set_xdg_app_id a échoué : {error}");
    }

    let Ok(app) = crate::AppWindow::new() else {
        eprintln!("impossible de créer l'interface PDFMerge");
        return;
    };

    let app_weak = app.as_weak();
    let weak = app_weak.clone();
    let state = Arc::new(Mutex::new(Vec::<SourceState>::new()));
    let output_state = Arc::new(Mutex::new(OutputState::default()));
    let layout_state = Arc::new(Mutex::new(LayoutState::default()));
    let result_output = Arc::new(Mutex::new(None::<PathBuf>));
    let report_text = Arc::new(Mutex::new(None::<String>));
    let result_output_for_page = Arc::clone(&result_output);
    let result_output_for_output = Arc::clone(&result_output);

    let merging = Arc::new(AtomicBool::new(false));
    let progress_processed = Arc::new(AtomicUsize::new(0));
    let progress_total = Arc::new(AtomicUsize::new(0));

    let weak_add_files = weak.clone();
    let state_add_files = Arc::clone(&state);
    let output_add_files = Arc::clone(&output_state);
    let layout_add_files = Arc::clone(&layout_state);
    app.on_add_files(move || {
        let weak = weak_add_files.clone();
        let state = Arc::clone(&state_add_files);
        let output = Arc::clone(&output_add_files);
        let layout = Arc::clone(&layout_add_files);
        std::thread::spawn(move || {
            let Some(paths) = rfd::FileDialog::new()
                .add_filter(
                    "Documents et images",
                    &["pdf", "jpg", "jpeg", "png", "webp"],
                )
                .add_filter("PDF", &["pdf"])
                .add_filter("Images", &["jpg", "jpeg", "png", "webp"])
                .pick_files()
            else {
                return;
            };
            enqueue_sources(weak, state, output, layout, paths);
        });
    });

    let weak_add_directory = weak.clone();
    let state_add_directory = Arc::clone(&state);
    let output_add_directory = Arc::clone(&output_state);
    let layout_add_directory = Arc::clone(&layout_state);
    app.on_add_directory(move || {
        let weak = weak_add_directory.clone();
        let state = Arc::clone(&state_add_directory);
        let output = Arc::clone(&output_add_directory);
        let layout = Arc::clone(&layout_add_directory);
        std::thread::spawn(move || {
            let Some(folder) = rfd::FileDialog::new().pick_folder() else {
                return;
            };
            enqueue_sources(weak, state, output, layout, vec![folder]);
        });
    });

    let weak_remove = weak.clone();
    let state_remove = Arc::clone(&state);
    let output_remove = Arc::clone(&output_state);
    let layout_remove = Arc::clone(&layout_state);
    app.on_remove_source(move |index| {
        let Some(app) = weak_remove.upgrade() else {
            return;
        };
        let index = index as usize;
        {
            let mut lock = state_remove
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if index < lock.len() {
                lock.remove(index);
            }
        }
        rebuild_ui(&app, &state_remove, &output_remove, &layout_remove);
    });

    let weak_move = weak.clone();
    let state_move = Arc::clone(&state);
    let output_move = Arc::clone(&output_state);
    let layout_move = Arc::clone(&layout_state);
    app.on_move_source(move |from, to| {
        let Some(app) = weak_move.upgrade() else {
            return;
        };
        let from = from as usize;
        let to = to as usize;
        {
            let mut lock = state_move
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !lock.is_empty() && from < lock.len() && from != to {
                let entry = lock.remove(from);
                let target = to.min(lock.len());
                lock.insert(target, entry);
            }
        }
        rebuild_ui(&app, &state_move, &output_move, &layout_move);
    });

    let weak_pages = weak.clone();
    let state_pages = Arc::clone(&state);
    let output_pages = Arc::clone(&output_state);
    let layout_pages = Arc::clone(&layout_state);
    app.on_pages_edited(move |index, value| {
        let Some(app) = weak_pages.upgrade() else {
            return;
        };
        let index = index as usize;
        let typed = value.to_string();
        let mut updated_row = None;
        {
            let mut lock = state_pages
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if index < lock.len() {
                if lock[index].kind == SourceKind::Image {
                    return;
                }
                lock[index].spec_input = typed.clone();
                validate_source(&mut lock[index]);
                updated_row = Some(crate::SourceRow {
                    name: source_name(&lock[index].path).into(),
                    folder: source_folder(&lock[index].path).into(),
                    path: lock[index].path.to_string_lossy().to_string().into(),
                    page_count: lock[index].page_count as i32,
                    pages: typed.clone().into(),
                    status: lock[index].status.clone().into(),
                    status_error: lock[index].error,
                    is_image: false,
                });
            }
        }
        if let Some(row) = updated_row {
            let model = app.get_source_model();
            model.set_row_data(index, row);
        }
        app.set_has_result(false);
        app.set_result_path("".into());
        if let Ok(mut guard) = result_output_for_page.lock() {
            *guard = None;
        }
        refresh_derived_ui(&app, &state_pages, &output_pages, &layout_pages);
    });

    let weak_output_path = weak.clone();
    let output_path_state = Arc::clone(&output_state);
    let state_output_path = Arc::clone(&state);
    let layout_output_path = Arc::clone(&layout_state);
    app.on_output_path_changed(move |value| {
        if let Some(app) = weak_output_path.upgrade() {
            {
                let mut guard = output_path_state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.input = value.to_string();
                if guard.input.trim().is_empty() {
                    guard.explicit = false;
                    guard.cleared = true;
                } else {
                    guard.explicit = true;
                    guard.cleared = false;
                }
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            if let Ok(mut guard) = result_output_for_output.lock() {
                *guard = None;
            }
            refresh_derived_ui(
                &app,
                &state_output_path,
                &output_path_state,
                &layout_output_path,
            );
        }
    });

    let weak_browse_path = weak.clone();
    let state_browse_path = Arc::clone(&state);
    let output_browse_path = Arc::clone(&output_state);
    let layout_browse_path = Arc::clone(&layout_state);
    app.on_browse_output_path(move || {
        let weak = weak_browse_path.clone();
        let state = Arc::clone(&state_browse_path);
        let output = Arc::clone(&output_browse_path);
        let layout = Arc::clone(&layout_browse_path);
        std::thread::spawn(move || {
            let current = {
                let state_guard = state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                let output_guard = output
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                resolve_output_path(&state_guard, &output_guard).ok()
            };

            let mut dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]);
            if let Some(path) = current {
                if let Some(parent) = path.parent() {
                    dialog = dialog.set_directory(parent);
                }
                if let Some(name) = path.file_name() {
                    dialog = dialog.set_file_name(name.to_string_lossy().to_string());
                }
            }

            let Some(path) = dialog.save_file() else {
                return;
            };
            let path = output::ensure_pdf_extension(path);
            {
                let mut guard = output
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.input = path.display().to_string();
                guard.explicit = true;
                guard.cleared = false;
            }
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = weak.upgrade() {
                    refresh_derived_ui(&app, &state, &output, &layout);
                }
            });
        });
    });

    let weak_clear_output = weak.clone();
    let output_clear_output = Arc::clone(&output_state);
    let state_clear_output = Arc::clone(&state);
    let layout_clear_output = Arc::clone(&layout_state);
    app.on_clear_output_path(move || {
        if let Some(app) = weak_clear_output.upgrade() {
            {
                let mut guard = output_clear_output
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.input.clear();
                guard.explicit = false;
                guard.cleared = true;
            }
            refresh_derived_ui(
                &app,
                &state_clear_output,
                &output_clear_output,
                &layout_clear_output,
            );
        }
    });

    let weak_timestamp = weak.clone();
    let output_timestamp_state = Arc::clone(&output_state);
    let state_timestamp = Arc::clone(&state);
    let layout_timestamp = Arc::clone(&layout_state);
    let result_output_for_timestamp = Arc::clone(&result_output);
    app.on_output_timestamp_changed(move |checked| {
        if let Some(app) = weak_timestamp.upgrade() {
            {
                let mut guard = output_timestamp_state
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if guard.explicit {
                    return;
                }
                guard.timestamp = checked;
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            if let Ok(mut guard) = result_output_for_timestamp.lock() {
                *guard = None;
            }
            refresh_derived_ui(
                &app,
                &state_timestamp,
                &output_timestamp_state,
                &layout_timestamp,
            );
        }
    });

    let weak_margin = weak.clone();
    let layout_margin = Arc::clone(&layout_state);
    let state_margin = Arc::clone(&state);
    let output_margin = Arc::clone(&output_state);
    app.on_margin_changed(move |value| {
        if let Some(app) = weak_margin.upgrade() {
            {
                let mut guard = layout_margin
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.margin_input = value.to_string();
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            refresh_derived_ui(&app, &state_margin, &output_margin, &layout_margin);
        }
    });

    let weak_paper = weak.clone();
    let layout_paper = Arc::clone(&layout_state);
    let state_paper = Arc::clone(&state);
    let output_paper = Arc::clone(&output_state);
    app.on_paper_size_changed(move |index| {
        if let Some(app) = weak_paper.upgrade() {
            {
                let mut guard = layout_paper
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.paper = paper_from_index(index);
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            refresh_derived_ui(&app, &state_paper, &output_paper, &layout_paper);
        }
    });

    let weak_scale = weak.clone();
    let layout_scale = Arc::clone(&layout_state);
    let state_scale = Arc::clone(&state);
    let output_scale = Arc::clone(&output_state);
    app.on_scale_images_changed(move |checked| {
        if let Some(app) = weak_scale.upgrade() {
            {
                let mut guard = layout_scale
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.scale_images = checked;
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            refresh_derived_ui(&app, &state_scale, &output_scale, &layout_scale);
        }
    });

    let weak_rotate = weak.clone();
    let layout_rotate = Arc::clone(&layout_state);
    let state_rotate = Arc::clone(&state);
    let output_rotate = Arc::clone(&output_state);
    app.on_rotate_images_changed(move |checked| {
        if let Some(app) = weak_rotate.upgrade() {
            {
                let mut guard = layout_rotate
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                guard.rotate_images = checked;
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            refresh_derived_ui(&app, &state_rotate, &output_rotate, &layout_rotate);
        }
    });

    let weak_merge = weak.clone();
    let state_merge = Arc::clone(&state);
    let output_merge = Arc::clone(&output_state);
    let layout_merge = Arc::clone(&layout_state);
    let merging_merge = Arc::clone(&merging);
    let progress_processed_merge = Arc::clone(&progress_processed);
    let progress_total_merge = Arc::clone(&progress_total);
    let result_output_merge = Arc::clone(&result_output);
    let report_text_merge = Arc::clone(&report_text);
    app.on_merge_clicked(move || {
        let Some(app) = weak_merge.upgrade() else {
            return;
        };
        if merging_merge.load(Ordering::Relaxed) {
            return;
        }

        let snapshot = state_merge
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if snapshot.is_empty() {
            app.set_status_text("Ajoutez au moins un PDF ou une image.".into());
            app.set_status_level("error".into());
            return;
        }
        if snapshot.iter().any(|item| item.error) {
            app.set_status_text("Corrigez les sélections en rouge.".into());
            app.set_status_level("error".into());
            return;
        }

        let options = {
            let guard = layout_merge
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match layout_options(&guard) {
                Ok(options) => options,
                Err(error) => {
                    app.set_status_text(error.into());
                    app.set_status_level("error".into());
                    return;
                }
            }
        };

        let output_path = {
            let guard = output_merge
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            match resolve_output_path(&snapshot, &guard) {
                Ok(path) => path,
                Err(error) => {
                    app.set_status_text(error.into());
                    app.set_status_level("error".into());
                    return;
                }
            }
        };

        let source_paths: Vec<PathBuf> = snapshot.iter().map(|item| item.path.clone()).collect();
        match output::validate_output(&output_path, &source_paths, false) {
            Ok(()) => {
                start_merge(
                    weak_merge.clone(),
                    Arc::clone(&state_merge),
                    Arc::clone(&output_merge),
                    Arc::clone(&layout_merge),
                    options,
                    Arc::clone(&merging_merge),
                    Arc::clone(&progress_processed_merge),
                    Arc::clone(&progress_total_merge),
                    Arc::clone(&result_output_merge),
                    Arc::clone(&report_text_merge),
                    false,
                );
            }
            Err(MergeError::OutputExists(_)) => {
                app.set_confirm_open(true);
                app.set_confirm_path(output_path.display().to_string().into());
                app.set_status_text(
                    "Le fichier de sortie existe déjà. Confirmer l'écrasement ?".into(),
                );
                app.set_status_level("neutral".into());
                app.set_has_result(false);
            }
            Err(error) => {
                app.set_status_text(error.to_string().into());
                app.set_status_level("error".into());
            }
        }
    });

    let weak_confirm = weak.clone();
    let state_confirm = Arc::clone(&state);
    let output_confirm = Arc::clone(&output_state);
    let layout_confirm = Arc::clone(&layout_state);
    let merging_confirm = Arc::clone(&merging);
    let progress_processed_confirm = Arc::clone(&progress_processed);
    let progress_total_confirm = Arc::clone(&progress_total);
    let result_output_confirm = Arc::clone(&result_output);
    let report_text_confirm = Arc::clone(&report_text);
    app.on_confirm_overwrite(move || {
        if let Some(app) = weak_confirm.upgrade() {
            let options = {
                let guard = layout_confirm
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                layout_options(&guard)
            };
            let Ok(options) = options else {
                app.set_confirm_open(false);
                app.set_status_text("Options de mise en page invalides.".into());
                app.set_status_level("error".into());
                return;
            };
            app.set_confirm_open(false);
            start_merge(
                weak_confirm.clone(),
                Arc::clone(&state_confirm),
                Arc::clone(&output_confirm),
                Arc::clone(&layout_confirm),
                options,
                Arc::clone(&merging_confirm),
                Arc::clone(&progress_processed_confirm),
                Arc::clone(&progress_total_confirm),
                Arc::clone(&result_output_confirm),
                Arc::clone(&report_text_confirm),
                true,
            );
        }
    });

    let weak_cancel = weak.clone();
    app.on_cancel_overwrite(move || {
        if let Some(app) = weak_cancel.upgrade() {
            app.set_confirm_open(false);
            app.set_status_text("Écrasement annulé.".into());
            app.set_status_level("neutral".into());
        }
    });

    let weak_duplicate = weak.clone();
    let state_duplicate = Arc::clone(&state);
    let output_duplicate = Arc::clone(&output_state);
    let layout_duplicate = Arc::clone(&layout_state);
    app.on_duplicate_source(move |index| {
        if let Some(app) = weak_duplicate.upgrade() {
            let index = index as usize;
            {
                let mut lock = state_duplicate
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if index < lock.len() {
                    let duplicated = lock[index].clone();
                    lock.push(duplicated);
                }
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            rebuild_ui(&app, &state_duplicate, &output_duplicate, &layout_duplicate);
        }
    });

    let weak_clear = weak.clone();
    let state_clear = Arc::clone(&state);
    let output_clear = Arc::clone(&output_state);
    let layout_clear = Arc::clone(&layout_state);
    app.on_clear_sources(move || {
        if let Some(app) = weak_clear.upgrade() {
            {
                let mut lock = state_clear
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                lock.clear();
            }
            app.set_has_result(false);
            app.set_result_path("".into());
            app.set_status_text("Liste vide.".into());
            app.set_status_level("neutral".into());
            rebuild_ui(&app, &state_clear, &output_clear, &layout_clear);
        }
    });

    let weak_open_file = weak.clone();
    app.on_open_result_file(move || {
        if let Some(app) = weak_open_file.upgrade() {
            let path = app.get_result_path().to_string();
            if path.is_empty() {
                return;
            }
            match open_location(&PathBuf::from(path)) {
                Ok(()) => {
                    app.set_status_text("Fichier ouvert.".into());
                    app.set_status_level("success".into());
                }
                Err(error) => {
                    app.set_status_text(error.into());
                    app.set_status_level("error".into());
                }
            }
        }
    });

    let weak_open_directory = weak.clone();
    app.on_open_result_directory(move || {
        if let Some(app) = weak_open_directory.upgrade() {
            let path = app.get_result_path().to_string();
            if path.is_empty() {
                return;
            }
            let location = PathBuf::from(&path)
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(&path));
            match open_location(&location) {
                Ok(()) => {
                    app.set_status_text("Dossier ouvert.".into());
                    app.set_status_level("success".into());
                }
                Err(error) => {
                    app.set_status_text(error.into());
                    app.set_status_level("error".into());
                }
            }
        }
    });

    let weak_close_report = weak.clone();
    app.on_close_report(move || {
        if let Some(app) = weak_close_report.upgrade() {
            app.set_report_open(false);
        }
    });

    let weak_save_report = weak.clone();
    let report_text_save = Arc::clone(&report_text);
    app.on_save_report(move || {
        let Some(app) = weak_save_report.upgrade() else {
            return;
        };
        let text = report_text_save
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        let Some(text) = text else {
            app.set_status_text("Aucun rapport à enregistrer.".into());
            app.set_status_level("error".into());
            return;
        };
        let weak = weak_save_report.clone();
        std::thread::spawn(move || {
            let default_name = format!(
                "rapport_{}.txt",
                chrono::Local::now().format("%Y%m%d-%H%M%S")
            );
            let Some(path) = rfd::FileDialog::new()
                .add_filter("Texte", &["txt"])
                .set_file_name(default_name)
                .save_file()
            else {
                return;
            };
            let path = if path.extension().is_some() {
                path
            } else {
                path.with_extension("txt")
            };
            let result = std::fs::write(&path, text);
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = weak.upgrade() {
                    match result {
                        Ok(()) => {
                            app.set_status_text(
                                format!("Rapport enregistré : {}", path.display()).into(),
                            );
                            app.set_status_level("success".into());
                        }
                        Err(error) => {
                            app.set_status_text(
                                format!("Impossible d'enregistrer le rapport : {error}").into(),
                            );
                            app.set_status_level("error".into());
                        }
                    }
                }
            });
        });
    });

    rebuild_ui(&app, &state, &output_state, &layout_state);
    app.set_result_path("".into());
    app.set_has_result(false);
    app.set_confirm_open(false);
    app.set_report_open(false);
    app.set_report_text("".into());
    app.set_merging(false);
    app.set_progress_processed(0);
    app.set_progress_total(0);
    app.set_progress_ratio(0.0);
    let _ = app.run();
}

#[allow(clippy::too_many_arguments)]
fn start_merge(
    weak: slint::Weak<crate::AppWindow>,
    state: Arc<Mutex<Vec<SourceState>>>,
    output_state: Arc<Mutex<OutputState>>,
    layout_state: Arc<Mutex<LayoutState>>,
    layout_options: LayoutOptions,
    merging: Arc<AtomicBool>,
    progress_processed: Arc<AtomicUsize>,
    progress_total: Arc<AtomicUsize>,
    result_output: Arc<Mutex<Option<PathBuf>>>,
    report_text: Arc<Mutex<Option<String>>>,
    overwrite: bool,
) {
    let Some(app) = weak.upgrade() else {
        return;
    };
    if merging.load(Ordering::Relaxed) {
        return;
    }

    let snapshot = state
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    if snapshot.is_empty() {
        app.set_status_text("Ajoutez au moins un PDF ou une image.".into());
        app.set_status_level("error".into());
        return;
    }
    if snapshot.iter().any(|item| item.error) {
        app.set_status_text("Corrigez les sélections en rouge.".into());
        app.set_status_level("error".into());
        return;
    }

    let output_path = {
        let guard = output_state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match resolve_output_path(&snapshot, &guard) {
            Ok(path) => path,
            Err(error) => {
                app.set_status_text(error.into());
                app.set_status_level("error".into());
                return;
            }
        }
    };
    let source_paths: Vec<PathBuf> = snapshot.iter().map(|item| item.path.clone()).collect();
    if let Err(error) = output::validate_output(&output_path, &source_paths, overwrite) {
        app.set_status_text(error.to_string().into());
        app.set_status_level("error".into());
        return;
    }

    let mut request_sources = Vec::new();
    for item in &snapshot {
        let spec = match &item.spec {
            Ok(spec) => spec.clone(),
            Err(_) => {
                app.set_status_text("Sélection invalide.".into());
                app.set_status_level("error".into());
                return;
            }
        };
        request_sources.push(SourceEntry {
            path: item.path.clone(),
            spec,
        });
    }

    merging.store(true, Ordering::Relaxed);
    progress_processed.store(0, Ordering::Relaxed);
    progress_total.store(0, Ordering::Relaxed);
    app.set_merging(true);
    app.set_confirm_open(false);
    app.set_report_open(false);
    app.set_has_result(false);
    app.set_result_path("".into());
    if let Ok(mut guard) = result_output.lock() {
        *guard = None;
    }
    if let Ok(mut guard) = report_text.lock() {
        *guard = None;
    }
    app.set_status_text("Fusion en cours...".into());
    app.set_status_level("neutral".into());
    app.set_can_merge(false);
    app.set_progress_processed(0);
    app.set_progress_total(0);
    app.set_progress_ratio(0.0);

    let state_thread = Arc::clone(&state);
    let output_thread = Arc::clone(&output_state);
    let layout_thread = Arc::clone(&layout_state);
    let merging_thread = Arc::clone(&merging);
    let processed_thread = Arc::clone(&progress_processed);
    let total_thread = Arc::clone(&progress_total);
    let result_thread = Arc::clone(&result_output);
    let report_thread = Arc::clone(&report_text);
    let weak_thread = weak.clone();
    let last_publish = Arc::new(Mutex::new(Instant::now()));
    let request = pdfmerge_core::MergeRequest {
        sources: request_sources,
        output: output_path.clone(),
        overwrite,
    };
    thread::spawn(move || {
        let result = pdfmerge_core::merge_with_layout(&request, &layout_options, |progress| {
            let processed = processed_thread.clone();
            let total = total_thread.clone();
            processed.store(progress.processed, Ordering::Relaxed);
            total.store(progress.total, Ordering::Relaxed);

            let should_publish = progress.total == 0
                || progress.processed == progress.total
                || progress.processed == 0
                || {
                    let mut last = last_publish
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    if last.elapsed() >= Duration::from_millis(100) {
                        *last = Instant::now();
                        true
                    } else {
                        false
                    }
                };
            if !should_publish {
                return;
            }

            let weak = weak_thread.clone();
            let _ = slint::invoke_from_event_loop(move || {
                if let Some(app) = weak.upgrade() {
                    let processed = processed.load(Ordering::Relaxed);
                    let total = total.load(Ordering::Relaxed);
                    let ratio = if total == 0 {
                        0.0
                    } else {
                        processed as f32 / total as f32
                    };
                    app.set_progress_processed(processed as i32);
                    app.set_progress_total(total as i32);
                    app.set_progress_ratio(ratio);
                }
            });
        });

        merging_thread.store(false, Ordering::Relaxed);
        let total_value = match &result {
            Ok(report) => report.page_count,
            Err(_) => total_thread.load(Ordering::Relaxed),
        };
        let processed_value = if result.is_ok() {
            total_value
        } else {
            progress_processed.load(Ordering::Relaxed)
        };
        total_thread.store(total_value, Ordering::Relaxed);
        progress_processed.store(processed_value, Ordering::Relaxed);

        let rendered_report = result
            .as_ref()
            .ok()
            .map(|report| render_report(report, &layout_options));

        let weak = weak_thread.clone();
        let state = Arc::clone(&state_thread);
        let output = Arc::clone(&output_thread);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(app) = weak.upgrade() {
                let status_level = if result.is_ok() { "success" } else { "error" };
                let status = match &result {
                    Ok(report) => {
                        if let Ok(mut guard) = result_thread.lock() {
                            *guard = Some(report.output.clone());
                        }
                        if let Some(text) = rendered_report {
                            if let Ok(mut guard) = report_thread.lock() {
                                *guard = Some(text.clone());
                            }
                            app.set_report_text(text.into());
                            app.set_report_open(true);
                        }
                        app.set_result_path(report.output.display().to_string().into());
                        app.set_has_result(true);
                        let page_word = if report.page_count > 1 {
                            "pages"
                        } else {
                            "page"
                        };
                        format!(
                            "Fusion terminée : {} ({} {})",
                            report.output.display(),
                            report.page_count,
                            page_word
                        )
                    }
                    Err(error) => error.to_string(),
                };
                app.set_status_text(status.into());
                app.set_status_level(status_level.into());
                app.set_progress_processed(processed_value as i32);
                app.set_progress_total(total_value as i32);
                let ratio = if total_value == 0 {
                    0.0
                } else {
                    processed_value as f32 / total_value as f32
                };
                app.set_progress_ratio(ratio);
                app.set_merging(false);
                refresh_derived_ui(&app, &state, &output, &layout_thread);
            }
        });
    });
}

fn enqueue_sources(
    weak: slint::Weak<crate::AppWindow>,
    state: Arc<Mutex<Vec<SourceState>>>,
    output_state: Arc<Mutex<OutputState>>,
    layout_state: Arc<Mutex<LayoutState>>,
    paths: Vec<PathBuf>,
) {
    thread::spawn(move || {
        let rows = collect_sources(paths);
        let state_event = Arc::clone(&state);
        let output_event = Arc::clone(&output_state);
        let layout_event = Arc::clone(&layout_state);
        let weak_event = weak.clone();
        let _invoke_result = slint::invoke_from_event_loop(move || {
            if let Some(app) = weak_event.upgrade() {
                {
                    let mut lock = state_event
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    lock.extend(rows);
                }
                rebuild_ui(&app, &state_event, &output_event, &layout_event);
            }
        });
    });
}

fn collect_sources(paths: Vec<PathBuf>) -> Vec<SourceState> {
    let mut result = Vec::new();
    for path in paths {
        match sources::expand_input(&path) {
            Ok(entries) => {
                for entry in entries {
                    result.push(create_source_state(entry));
                }
            }
            Err(error) => {
                result.push(SourceState {
                    path: path.clone(),
                    kind: SourceKind::from_path(&path).unwrap_or(SourceKind::Pdf),
                    page_count: 0,
                    spec_input: String::new(),
                    spec: Err(SpecError::new(1, error.to_string())),
                    status: error.to_string(),
                    error: true,
                    image_dimensions: None,
                });
            }
        }
    }
    result
}

fn create_source_state(entry: pdfmerge_core::SourceEntry) -> SourceState {
    let path = entry.path.clone();
    match SourceKind::from_path(&path) {
        Some(SourceKind::Pdf) => match lopdf::Document::load(&path) {
            Ok(document) => {
                if document.is_encrypted() {
                    SourceState {
                        path,
                        kind: SourceKind::Pdf,
                        page_count: 0,
                        spec_input: String::new(),
                        spec: Err(SpecError::new(1, "document chiffré".to_owned())),
                        status: "PDF chiffré non pris en charge".to_owned(),
                        error: true,
                        image_dimensions: None,
                    }
                } else {
                    let page_count = document.get_pages().len() as u32;
                    let mut item = SourceState {
                        path,
                        kind: SourceKind::Pdf,
                        page_count,
                        spec_input: String::new(),
                        spec: Ok(PageSpec::all()),
                        status: String::new(),
                        error: false,
                        image_dimensions: None,
                    };
                    validate_source(&mut item);
                    item
                }
            }
            Err(error) => SourceState {
                path,
                kind: SourceKind::Pdf,
                page_count: 0,
                spec_input: String::new(),
                spec: Err(SpecError::new(1, error.to_string())),
                status: format!("Erreur : {error}"),
                error: true,
                image_dimensions: None,
            },
        },
        Some(SourceKind::Image) => match probe_image(&path) {
            Ok(probe) => {
                let (width, height) = probe.oriented_dimensions();
                SourceState {
                    path,
                    kind: SourceKind::Image,
                    page_count: 1,
                    spec_input: String::new(),
                    spec: Ok(PageSpec::all()),
                    status: format!("Image · {width} × {height}"),
                    error: false,
                    image_dimensions: Some((width, height)),
                }
            }
            Err(error) => SourceState {
                path,
                kind: SourceKind::Image,
                page_count: 0,
                spec_input: String::new(),
                spec: Err(SpecError::new(1, error.to_string())),
                status: format!("Image illisible : {error}"),
                error: true,
                image_dimensions: None,
            },
        },
        None => SourceState {
            path,
            kind: SourceKind::Pdf,
            page_count: 0,
            spec_input: String::new(),
            spec: Err(SpecError::new(
                1,
                "type de fichier non pris en charge".to_owned(),
            )),
            status: "Type de fichier non pris en charge".to_owned(),
            error: true,
            image_dimensions: None,
        },
    }
}

fn validate_source(item: &mut SourceState) {
    if item.kind == SourceKind::Image {
        item.spec = Ok(PageSpec::all());
        if item.error {
            return;
        }
        if let Some((width, height)) = item.image_dimensions {
            item.status = format!("Image · {width} × {height}");
        }
        return;
    }

    if item.page_count == 0 {
        if !item.error {
            item.status = "Aucune page".to_owned();
        }
        return;
    }
    if item.spec_input.trim().is_empty() {
        item.spec = Ok(PageSpec::all());
        let pages = if item.page_count > 1 { "pages" } else { "page" };
        item.status = format!("Toutes ({} {pages})", item.page_count);
        item.error = false;
        return;
    }
    match PageSpec::parse(&item.spec_input) {
        Ok(spec) => match spec.resolve(item.page_count) {
            Ok(pages) => {
                item.spec = Ok(spec);
                let word = if pages.len() > 1 { "pages" } else { "page" };
                item.status = format!("{} {word}", pages.len());
                item.error = false;
            }
            Err(error) => {
                item.spec = Err(error.clone());
                if incomplete_selection(&item.spec_input) {
                    item.status = "Saisie en cours…".to_owned();
                    item.error = false;
                } else {
                    item.status = format!("Erreur pos. {} : {}", error.position, error.message);
                    item.error = true;
                }
            }
        },
        Err(error) => {
            item.spec = Err(error.clone());
            if incomplete_selection(&item.spec_input) {
                item.status = "Saisie en cours…".to_owned();
                item.error = false;
            } else {
                item.status = format!("Erreur pos. {} : {}", error.position, error.message);
                item.error = true;
            }
        }
    }
}

fn incomplete_selection(input: &str) -> bool {
    let trimmed = input.trim();
    trimmed.is_empty()
        || trimmed.ends_with('-')
        || trimmed.ends_with(',')
        || trimmed.ends_with("..")
}

fn rebuild_ui(
    app: &crate::AppWindow,
    state: &Arc<Mutex<Vec<SourceState>>>,
    output_state: &Arc<Mutex<OutputState>>,
    layout_state: &Arc<Mutex<LayoutState>>,
) {
    let model = {
        let lock = state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let model = VecModel::default();
        for item in &*lock {
            model.push(crate::SourceRow {
                name: source_name(&item.path).into(),
                folder: source_folder(&item.path).into(),
                path: item.path.to_string_lossy().to_string().into(),
                page_count: item.page_count as i32,
                pages: item.spec_input.clone().into(),
                status: item.status.clone().into(),
                status_error: item.error,
                is_image: item.kind == SourceKind::Image,
            });
        }
        std::rc::Rc::new(model)
    };
    app.set_source_model(model.into());

    app.set_has_result(false);
    app.set_result_path("".into());

    refresh_derived_ui(app, state, output_state, layout_state);
}
