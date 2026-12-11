use std::fmt;
use std::str::FromStr;

/// Résolution d'impression de référence, en points par pouce.
pub const PRINT_DPI: f64 = 300.0;

/// Conversion millimètres vers points PostScript.
pub fn mm_to_pt(millimetres: f64) -> f64 {
    millimetres * 72.0 / 25.4
}

/// Conversion points PostScript vers millimètres.
pub fn pt_to_mm(points: f64) -> f64 {
    points * 25.4 / 72.0
}

/// Conversion pixels vers points à la résolution d'impression de référence.
pub fn px_to_pt(pixels: u32) -> f64 {
    f64::from(pixels) * 72.0 / PRINT_DPI
}

/// Conversion points vers pixels à la résolution d'impression de référence.
pub fn pt_to_px(points: f64) -> u32 {
    if !points.is_finite() || points <= 0.0 {
        return 1;
    }
    let pixels = (points / 72.0 * PRINT_DPI).round();
    if pixels < 1.0 {
        1
    } else if pixels > f64::from(u32::MAX) {
        u32::MAX
    } else {
        pixels as u32
    }
}

/// Formats de feuille supportés pour les images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaperSize {
    #[default]
    A4,
    A3,
    Sra3,
}

impl PaperSize {
    /// Dimensions de la feuille en millimètres, en portrait.
    pub const fn dimensions_mm(self) -> (f64, f64) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::A3 => (297.0, 420.0),
            Self::Sra3 => (320.0, 450.0),
        }
    }

    /// Dimensions de la feuille en points, en portrait.
    pub fn dimensions_pt(self) -> (f64, f64) {
        let (width, height) = self.dimensions_mm();
        (mm_to_pt(width), mm_to_pt(height))
    }

    /// Libellé utilisateur.
    pub const fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::Sra3 => "SRA3",
        }
    }

    /// Analyse une valeur utilisateur, insensible à la casse.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "a4" => Some(Self::A4),
            "a3" => Some(Self::A3),
            "sra3" => Some(Self::Sra3),
            _ => None,
        }
    }
}

impl fmt::Display for PaperSize {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.label())
    }
}

impl FromStr for PaperSize {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value).ok_or_else(|| {
            format!("format de feuille inconnu : {value:?} (valeurs acceptées : A4, A3, SRA3)")
        })
    }
}

/// Erreur de validation de la mise en page.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct LayoutError {
    pub message: String,
}

impl LayoutError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

/// Options de mise en page des images.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutOptions {
    pub paper_size: PaperSize,
    pub margin_mm: f64,
    pub scale_images: bool,
    pub rotate_landscape_images: bool,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            paper_size: PaperSize::A4,
            margin_mm: 5.0,
            scale_images: false,
            rotate_landscape_images: false,
        }
    }
}

impl LayoutOptions {
    pub fn new(
        paper_size: PaperSize,
        margin_mm: f64,
        scale_images: bool,
        rotate_landscape_images: bool,
    ) -> Self {
        Self {
            paper_size,
            margin_mm,
            scale_images,
            rotate_landscape_images,
        }
    }

    /// Valide la marge et retourne la zone imprimable.
    pub fn printable_area(self) -> Result<PrintableArea, LayoutError> {
        if !self.margin_mm.is_finite() {
            return Err(LayoutError::new("la marge doit être un nombre fini"));
        }
        if self.margin_mm < 0.0 {
            return Err(LayoutError::new("la marge ne peut pas être négative"));
        }

        let (paper_width_mm, paper_height_mm) = self.paper_size.dimensions_mm();
        let half_min = paper_width_mm.min(paper_height_mm) / 2.0;
        if self.margin_mm >= half_min {
            return Err(LayoutError::new(format!(
                "la marge de {:.1} mm est trop grande pour une feuille {} (maximum strict : {:.1} mm)",
                self.margin_mm,
                self.paper_size.label(),
                half_min
            )));
        }

        let (paper_width_pt, paper_height_pt) = self.paper_size.dimensions_pt();
        let margin_pt = mm_to_pt(self.margin_mm);
        Ok(PrintableArea {
            paper_width_pt,
            paper_height_pt,
            width_pt: paper_width_pt - 2.0 * margin_pt,
            height_pt: paper_height_pt - 2.0 * margin_pt,
            margin_pt,
        })
    }
}

/// Zone imprimable calculée pour une feuille et une marge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrintableArea {
    pub paper_width_pt: f64,
    pub paper_height_pt: f64,
    pub width_pt: f64,
    pub height_pt: f64,
    pub margin_pt: f64,
}

impl PrintableArea {
    /// Position centrée d'un rectangle de taille donnée dans la zone.
    pub fn centered_origin(self, width_pt: f64, height_pt: f64) -> (f64, f64) {
        let x = self.margin_pt + (self.width_pt - width_pt) / 2.0;
        let y = self.margin_pt + (self.height_pt - height_pt) / 2.0;
        (x, y)
    }
}

/// Facteur `contain` : la source est réduite ou agrandie pour tenir dans la zone.
pub fn contain(
    src_width: f64,
    src_height: f64,
    max_width: f64,
    max_height: f64,
) -> (f64, f64, f64) {
    if src_width <= 0.0 || src_height <= 0.0 || max_width <= 0.0 || max_height <= 0.0 {
        return (0.0, 0.0, 0.0);
    }
    let scale = (max_width / src_width).min(max_height / src_height);
    (src_width * scale, src_height * scale, scale)
}

/// Facteur de réduction uniquement : la source n'est jamais agrandie.
pub fn shrink_to_fit(
    src_width: f64,
    src_height: f64,
    max_width: f64,
    max_height: f64,
) -> (f64, f64, f64) {
    let (width, height, scale) = contain(src_width, src_height, max_width, max_height);
    if scale > 1.0 {
        (src_width, src_height, 1.0)
    } else {
        (width, height, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 0.01,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn paper_dimensions_are_expected() {
        assert_eq!(PaperSize::A4.dimensions_mm(), (210.0, 297.0));
        assert_eq!(PaperSize::A3.dimensions_mm(), (297.0, 420.0));
        assert_eq!(PaperSize::Sra3.dimensions_mm(), (320.0, 450.0));

        let (width, height) = PaperSize::A4.dimensions_pt();
        assert_close(width, 595.28);
        assert_close(height, 841.89);
    }

    #[test]
    fn printable_area_with_default_margin() {
        let area = LayoutOptions::default().printable_area().expect("valid");
        assert_close(area.width_pt, 566.93);
        assert_close(area.height_pt, 813.54);
        assert_close(area.margin_pt, 14.17);
    }

    #[test]
    fn margin_is_validated() {
        assert!(
            LayoutOptions::new(PaperSize::A4, -1.0, false, false)
                .printable_area()
                .is_err()
        );
        assert!(
            LayoutOptions::new(PaperSize::A4, 0.0, false, false)
                .printable_area()
                .is_ok()
        );
        assert!(
            LayoutOptions::new(PaperSize::A4, 105.0, false, false)
                .printable_area()
                .is_err()
        );
        assert!(
            LayoutOptions::new(PaperSize::A4, 50.0, false, false)
                .printable_area()
                .is_ok()
        );
    }

    #[test]
    fn contain_preserves_aspect_ratio() {
        let (width, height, scale) = contain(400.0, 300.0, 200.0, 500.0);
        assert_close(width, 200.0);
        assert_close(height, 150.0);
        assert_close(scale, 0.5);
    }

    #[test]
    fn shrink_does_not_enlarge() {
        let (width, height, scale) = shrink_to_fit(50.0, 40.0, 200.0, 200.0);
        assert_close(width, 50.0);
        assert_close(height, 40.0);
        assert_close(scale, 1.0);
    }

    #[test]
    fn pixels_and_points_round_trip_at_300_dpi() {
        assert_close(px_to_pt(300), 72.0);
        assert_eq!(pt_to_px(72.0), 300);
        assert_close(mm_to_pt(25.4), 72.0);
        assert_close(pt_to_mm(72.0), 25.4);
    }

    #[test]
    fn paper_size_parsing_is_case_insensitive() {
        assert_eq!(PaperSize::parse("a4"), Some(PaperSize::A4));
        assert_eq!(PaperSize::parse("A3"), Some(PaperSize::A3));
        assert_eq!(PaperSize::parse(" sra3 "), Some(PaperSize::Sra3));
        assert_eq!(PaperSize::parse("letter"), None);
    }
}
