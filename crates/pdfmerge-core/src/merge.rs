use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use lopdf::{Dictionary, Document, Object, ObjectId};

use crate::image_pdf;
use crate::image_source;
use crate::layout;
use crate::output;
use crate::sources::SourceKind;
use crate::{
    ImageReport, LayoutOptions, MergeError, MergeReport, MergeRequest, Progress, ReportItem,
    ReportWarning, SourceEntry,
};

enum LoadedSource {
    Pdf {
        entry: SourceEntry,
        document: Box<Document>,
        selected: Vec<u32>,
    },
    Image {
        entry: SourceEntry,
        probe: image_source::ImageProbe,
    },
}

fn inherited_attribute(document: &Document, page_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = page_id;
    for _ in 0..1_024 {
        let page = document.get_dictionary(current).ok()?;
        if let Ok(value) = page.get(key) {
            return Some(value.clone());
        }
        match page.get(b"Parent").and_then(Object::as_reference) {
            Ok(parent) => current = parent,
            Err(_) => return None,
        }
    }
    None
}

#[allow(clippy::expect_used)]
fn materialise_page(
    source: &Document,
    source_page_id: ObjectId,
    pages_root: ObjectId,
) -> Dictionary {
    let mut page = source
        .get_dictionary(source_page_id)
        .expect("selected page exists")
        .clone();

    for key in [b"MediaBox".as_slice(), b"CropBox", b"Resources", b"Rotate"] {
        if !page.has(key) {
            if let Some(value) = inherited_attribute(source, source_page_id, key) {
                page.set(key, value);
            }
        }
    }

    page.set(b"Parent", Object::Reference(pages_root));
    page
}

/// Assemble plusieurs PDF et images en conservant l'ordre des sources.
pub fn merge(
    request: &MergeRequest,
    progress: impl FnMut(Progress),
) -> Result<MergeReport, MergeError> {
    merge_with_layout(request, &LayoutOptions::default(), progress)
}

/// Assemble plusieurs PDF et images avec les options de mise en page données.
pub fn merge_with_layout(
    request: &MergeRequest,
    options: &LayoutOptions,
    mut progress: impl FnMut(Progress),
) -> Result<MergeReport, MergeError> {
    let started = chrono::Local::now();
    let started_at = started.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
    let timer = Instant::now();

    if request.sources.is_empty() {
        return Err(MergeError::NoSources);
    }

    // Valide la marge avant toute lecture de source.
    options.printable_area()?;

    let output = output::ensure_pdf_extension(request.output.clone());
    let source_paths: Vec<PathBuf> = request
        .sources
        .iter()
        .map(|source| source.path.clone())
        .collect();
    output::validate_output(&output, &source_paths, request.overwrite)?;

    let mut loaded = Vec::with_capacity(request.sources.len());
    for entry in &request.sources {
        match SourceKind::from_path(&entry.path) {
            Some(SourceKind::Pdf) => {
                let source = Document::load(&entry.path)?;
                if source.is_encrypted() {
                    return Err(MergeError::Encrypted(entry.path.clone()));
                }
                let page_count = source.get_pages().len() as u32;
                let selected =
                    entry
                        .spec
                        .resolve(page_count)
                        .map_err(|error| MergeError::Selection {
                            path: entry.path.clone(),
                            position: error.position,
                            message: error.message,
                        })?;
                loaded.push(LoadedSource::Pdf {
                    entry: entry.clone(),
                    document: Box::new(source),
                    selected,
                });
            }
            Some(SourceKind::Image) => {
                if !entry.spec.is_all() {
                    return Err(MergeError::ImageSelection(entry.path.clone()));
                }
                let probe =
                    image_source::probe(&entry.path).map_err(|error| MergeError::ImageDecode {
                        path: entry.path.clone(),
                        message: error.to_string(),
                    })?;
                loaded.push(LoadedSource::Image {
                    entry: entry.clone(),
                    probe,
                });
            }
            None => return Err(MergeError::UnsupportedSource(entry.path.clone())),
        }
    }

    let pdf_page_count: usize = loaded
        .iter()
        .map(|source| match source {
            LoadedSource::Pdf { selected, .. } => selected.len(),
            LoadedSource::Image { .. } => 0,
        })
        .sum();
    let image_page_count = loaded
        .iter()
        .filter(|source| matches!(source, LoadedSource::Image { .. }))
        .count();
    let total_pages = pdf_page_count + image_page_count;
    progress(Progress {
        processed: 0,
        total: total_pages,
    });

    let mut target = Document::with_version("1.5");
    let pages_root = target.add_object(Dictionary::new());
    let catalog = target.add_object(Dictionary::new());
    let mut selected_refs = Vec::with_capacity(total_pages);
    let mut items = Vec::with_capacity(loaded.len());
    let mut warnings = Vec::new();
    let mut processed = 0;

    for source in loaded {
        match source {
            LoadedSource::Pdf {
                entry,
                document,
                selected,
            } => {
                let mut document = *document;
                let source_page_count = document.get_pages().len() as u32;
                let renumber_from = target.max_id + 1;
                document.renumber_objects_with(renumber_from);
                target.max_id = target.max_id.max(document.max_id);

                let page_ids = document.get_pages();
                for page_number in &selected {
                    let source_page_id = *page_ids.get(page_number).ok_or(MergeError::Pdf(
                        lopdf::Error::PageNumberNotFound(*page_number),
                    ))?;
                    let page = materialise_page(&document, source_page_id, pages_root);
                    let page_id = target.add_object(Object::Dictionary(page));
                    selected_refs.push(Object::Reference(page_id));
                    processed += 1;
                    progress(Progress {
                        processed,
                        total: total_pages,
                    });
                }

                for (id, object) in document.objects {
                    target.objects.insert(id, object);
                }
                target.max_id = target.max_id.max(document.max_id);

                items.push(ReportItem {
                    path: entry.path,
                    kind: SourceKind::Pdf,
                    source_pages: source_page_count,
                    selected_pages: selected,
                    image: None,
                    warnings: Vec::new(),
                });
            }
            LoadedSource::Image { entry, probe } => {
                let plan = layout::plan_image(&probe, options)?;
                let page_result =
                    image_pdf::add_image_page(&mut target, pages_root, &entry.path, &plan)?;
                selected_refs.push(Object::Reference(page_result.page_id));
                processed += 1;
                progress(Progress {
                    processed,
                    total: total_pages,
                });

                let image_report = ImageReport {
                    source_pixel_width: probe.width,
                    source_pixel_height: probe.height,
                    oriented_pixel_width: plan.oriented_pixel_width,
                    oriented_pixel_height: plan.oriented_pixel_height,
                    pixel_width: plan.pixel_width,
                    pixel_height: plan.pixel_height,
                    orientation_value: probe.orientation.value(),
                    rotation_degrees: plan.rotation_degrees,
                    natural_width_pt: plan.natural_width_pt,
                    natural_height_pt: plan.natural_height_pt,
                    display_width_pt: plan.display_width_pt,
                    display_height_pt: plan.display_height_pt,
                    scale: plan.scale,
                    effective_dpi: plan.effective_dpi,
                    encoding: page_result.encoding,
                    has_alpha: page_result.has_alpha,
                    downscaled: plan.downscaled,
                };

                if plan.effective_dpi < 200.0 {
                    warnings.push(ReportWarning {
                        path: Some(entry.path.clone()),
                        message: format!(
                            "résolution effective faible ({:.0} dpi)",
                            plan.effective_dpi
                        ),
                    });
                }

                items.push(ReportItem {
                    path: entry.path,
                    kind: SourceKind::Image,
                    source_pages: 1,
                    selected_pages: vec![1],
                    image: Some(image_report),
                    warnings: page_result.warnings,
                });
            }
        }
    }

    let mut pages_dict = Dictionary::new();
    pages_dict.set("Type", Object::Name(b"Pages".to_vec()));
    pages_dict.set("Kids", Object::Array(selected_refs.clone()));
    pages_dict.set("Count", Object::Integer(selected_refs.len() as i64));
    target.set_object(pages_root, Object::Dictionary(pages_dict));

    let mut catalog_dict = Dictionary::new();
    catalog_dict.set("Type", Object::Name(b"Catalog".to_vec()));
    catalog_dict.set("Pages", Object::Reference(pages_root));
    target.set_object(catalog, Object::Dictionary(catalog_dict));
    target.trailer.set("Root", Object::Reference(catalog));

    target.prune_objects();
    target.renumber_objects();

    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(MergeError::from)?;
    }
    let temporary = output::temp_output_path(&output);
    let save_result = target.save(&temporary);
    if let Err(error) = save_result {
        let _ = fs::remove_file(&temporary);
        return Err(MergeError::Pdf(lopdf::Error::IO(error)));
    }
    if let Err(error) = output::commit_output(&temporary, &output) {
        let _ = fs::remove_file(&temporary);
        return Err(error);
    }

    let output_bytes = fs::metadata(&output)
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let duration_ms = timer.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;

    Ok(MergeReport {
        output,
        page_count: total_pages,
        pdf_page_count,
        image_page_count,
        output_bytes,
        started_at,
        duration_ms,
        items,
        warnings,
    })
}
