use crate::geometry::{
    LayoutError, LayoutOptions, PrintableArea, contain, pt_to_px, px_to_pt, shrink_to_fit,
};
use crate::image_source::ImageProbe;

/// Placement calculé d'une image sur sa page.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ImagePlan {
    /// Rotation appliquée aux pixels : 0 ou 90 degrés.
    pub rotation_degrees: u16,
    /// Dimensions après orientation EXIF, avant rotation optionnelle.
    pub oriented_pixel_width: u32,
    pub oriented_pixel_height: u32,
    /// Dimensions après orientation EXIF et rotation optionnelle.
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// Taille physique native à 300 dpi, après rotation.
    pub natural_width_pt: f64,
    pub natural_height_pt: f64,
    /// Taille affichée sur la page.
    pub display_width_pt: f64,
    pub display_height_pt: f64,
    /// Origine du coin inférieur gauche dans la page.
    pub x_pt: f64,
    pub y_pt: f64,
    /// Facteur appliqué à la taille naturelle.
    pub scale: f64,
    /// Taille cible des pixels embarqués.
    pub target_pixel_width: u32,
    pub target_pixel_height: u32,
    pub downscaled: bool,
    /// Résolution effective après mise à l'échelle.
    pub effective_dpi: f64,
    pub printable_area: PrintableArea,
}

/// Calcule le placement d'une image selon les options de mise en page.
pub fn plan_image(probe: &ImageProbe, options: &LayoutOptions) -> Result<ImagePlan, LayoutError> {
    let area = options.printable_area()?;
    let (oriented_width, oriented_height) = probe.oriented_dimensions();

    let (pixel_width, pixel_height, rotation_degrees) =
        if options.rotate_landscape_images && oriented_width > oriented_height {
            (oriented_height, oriented_width, 90)
        } else {
            (oriented_width, oriented_height, 0)
        };

    let natural_width_pt = px_to_pt(pixel_width);
    let natural_height_pt = px_to_pt(pixel_height);

    let (display_width_pt, display_height_pt, scale) = if options.scale_images {
        contain(
            natural_width_pt,
            natural_height_pt,
            area.width_pt,
            area.height_pt,
        )
    } else {
        shrink_to_fit(
            natural_width_pt,
            natural_height_pt,
            area.width_pt,
            area.height_pt,
        )
    };

    let (x_pt, y_pt) = area.centered_origin(display_width_pt, display_height_pt);

    let target_pixel_width = pixel_width.min(pt_to_px(display_width_pt).max(1));
    let target_pixel_height = pixel_height.min(pt_to_px(display_height_pt).max(1));
    let downscaled = target_pixel_width < pixel_width || target_pixel_height < pixel_height;

    let effective_dpi = if display_width_pt > 0.0 {
        f64::from(target_pixel_width) / (display_width_pt / 72.0)
    } else {
        0.0
    };

    Ok(ImagePlan {
        rotation_degrees,
        oriented_pixel_width: oriented_width,
        oriented_pixel_height: oriented_height,
        pixel_width,
        pixel_height,
        natural_width_pt,
        natural_height_pt,
        display_width_pt,
        display_height_pt,
        x_pt,
        y_pt,
        scale,
        target_pixel_width,
        target_pixel_height,
        downscaled,
        effective_dpi,
        printable_area: area,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::PaperSize;
    use crate::image_source::ExifOrientation;

    fn probe(width: u32, height: u32) -> ImageProbe {
        ImageProbe {
            width,
            height,
            orientation: ExifOrientation::default(),
        }
    }

    fn assert_close(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 0.1,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn landscape_is_reduced_to_printable_area() {
        let plan = plan_image(&probe(4032, 3024), &LayoutOptions::default()).expect("plan");
        assert_eq!(plan.rotation_degrees, 0);
        assert_close(plan.display_width_pt, 566.93);
        assert_close(plan.display_height_pt, 425.20);
        assert!((plan.scale - 0.5859).abs() < 0.001);
        assert_close(plan.effective_dpi, 300.0);
    }

    #[test]
    fn small_image_keeps_native_size_without_scale() {
        let plan = plan_image(&probe(1000, 1000), &LayoutOptions::default()).expect("plan");
        assert!((plan.scale - 1.0).abs() < f64::EPSILON);
        assert_close(plan.display_width_pt, 240.0);
        assert_close(plan.display_height_pt, 240.0);
    }

    #[test]
    fn small_image_fills_area_with_scale() {
        let options = LayoutOptions::new(PaperSize::A4, 5.0, true, false);
        let plan = plan_image(&probe(1000, 1000), &options).expect("plan");
        assert!((plan.scale - 2.3622).abs() < 0.001);
        assert_close(plan.display_width_pt, 566.93);
        assert_close(plan.display_height_pt, 566.93);
        assert!(plan.effective_dpi < 200.0);
    }

    #[test]
    fn landscape_rotation_swaps_dimensions() {
        let options = LayoutOptions::new(PaperSize::A4, 5.0, false, true);
        let plan = plan_image(&probe(4032, 3024), &options).expect("plan");
        assert_eq!(plan.rotation_degrees, 90);
        assert_eq!(plan.pixel_width, 3024);
        assert_eq!(plan.pixel_height, 4032);
        assert_close(plan.display_width_pt, 566.93);
        assert_close(plan.display_height_pt, 755.91);
    }

    #[test]
    fn square_image_is_not_rotated() {
        let options = LayoutOptions::new(PaperSize::A4, 5.0, false, true);
        let plan = plan_image(&probe(1000, 1000), &options).expect("plan");
        assert_eq!(plan.rotation_degrees, 0);
    }

    #[test]
    fn portrait_image_is_not_rotated() {
        let options = LayoutOptions::new(PaperSize::A4, 5.0, false, true);
        let plan = plan_image(&probe(3024, 4032), &options).expect("plan");
        assert_eq!(plan.rotation_degrees, 0);
    }

    #[test]
    fn exif_orientation_is_applied_before_rotation() {
        let mut probe = probe(4032, 3024);
        probe.orientation = ExifOrientation::from_exif(6);
        let options = LayoutOptions::new(PaperSize::A4, 5.0, false, true);
        let plan = plan_image(&probe, &options).expect("plan");
        assert_eq!(plan.oriented_pixel_width, 3024);
        assert_eq!(plan.oriented_pixel_height, 4032);
        assert_eq!(plan.rotation_degrees, 0);
    }
}
