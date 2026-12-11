mod error;
mod geometry;
mod image_pdf;
mod image_source;
mod layout;
mod merge;
mod page_spec;
mod report;

pub use crate::error::{MergeError, SourceError, SpecError};
pub use crate::geometry::{
    LayoutError, LayoutOptions, PRINT_DPI, PaperSize, PrintableArea, mm_to_pt, pt_to_mm, pt_to_px,
    px_to_pt,
};
pub use crate::image_source::{ExifOrientation, ImageError, ImageProbe, probe as probe_image};
pub use crate::layout::{ImagePlan, plan_image};
pub use crate::merge::{merge, merge_with_layout};
pub use crate::page_spec::PageSpec;
pub use crate::report::render_report;
pub use crate::sources::SourceKind;

pub mod output;
pub mod sources;

/// Entrée source d'une fusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceEntry {
    pub path: std::path::PathBuf,
    pub spec: PageSpec,
}

/// Requête de fusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeRequest {
    pub sources: Vec<SourceEntry>,
    pub output: std::path::PathBuf,
    pub overwrite: bool,
}

/// Détail d'une image dans le rapport.
#[derive(Debug, Clone, PartialEq)]
pub struct ImageReport {
    /// Dimensions brutes du fichier, avant orientation EXIF.
    pub source_pixel_width: u32,
    pub source_pixel_height: u32,
    /// Dimensions après orientation EXIF, avant rotation optionnelle.
    pub oriented_pixel_width: u32,
    pub oriented_pixel_height: u32,
    /// Dimensions après orientation EXIF et rotation optionnelle.
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// Valeur EXIF 1 à 8.
    pub orientation_value: u8,
    pub rotation_degrees: u16,
    pub natural_width_pt: f64,
    pub natural_height_pt: f64,
    pub display_width_pt: f64,
    pub display_height_pt: f64,
    pub scale: f64,
    pub effective_dpi: f64,
    pub encoding: String,
    pub has_alpha: bool,
    pub downscaled: bool,
}

/// Détail d'une source dans le rapport.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportItem {
    pub path: std::path::PathBuf,
    pub kind: SourceKind,
    /// Nombre de pages du document PDF, ou 1 pour une image.
    pub source_pages: u32,
    pub selected_pages: Vec<u32>,
    pub image: Option<ImageReport>,
    pub warnings: Vec<String>,
}

/// Avertissement global du rapport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportWarning {
    pub path: Option<std::path::PathBuf>,
    pub message: String,
}

/// Résultat d'une fusion.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeReport {
    pub output: std::path::PathBuf,
    pub page_count: usize,
    pub pdf_page_count: usize,
    pub image_page_count: usize,
    pub output_bytes: u64,
    pub started_at: String,
    pub duration_ms: u64,
    pub items: Vec<ReportItem>,
    pub warnings: Vec<ReportWarning>,
}

/// Progression d'une fusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Progress {
    pub processed: usize,
    pub total: usize,
}
