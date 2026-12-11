use std::path::Path;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageReader};

/// Taille maximale d'un fichier image accepté (200 Mo).
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// Dimension maximale par côté.
pub const MAX_DIMENSION: u32 = 20_000;
/// Nombre de pixels maximal (200 mégapixels).
pub const MAX_PIXELS: u64 = 200_000_000;

/// Erreur de sonde ou de décodage d'image.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("image error: {0}")]
    Decode(#[from] image::ImageError),
    #[error("image file is too large: {bytes} bytes (maximum {max} bytes)")]
    FileTooLarge { bytes: u64, max: u64 },
    #[error(
        "image dimensions are too large: {width}x{height} (maximum {max_dimension} per side and {max_pixels} pixels)"
    )]
    DimensionsTooLarge {
        width: u32,
        height: u32,
        max_dimension: u32,
        max_pixels: u64,
    },
}

/// Orientation EXIF normalisée (valeur 1 à 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExifOrientation(u8);

impl Default for ExifOrientation {
    fn default() -> Self {
        Self(1)
    }
}

impl ExifOrientation {
    pub const fn from_exif(value: u8) -> Self {
        if value >= 1 && value <= 8 {
            Self(value)
        } else {
            Self(1)
        }
    }

    pub fn from_image(orientation: Orientation) -> Self {
        Self::from_exif(orientation.to_exif())
    }

    pub fn to_image(self) -> Orientation {
        Orientation::from_exif(self.0).unwrap_or(Orientation::NoTransforms)
    }

    pub const fn value(self) -> u8 {
        self.0
    }

    /// Les orientations 5 à 8 échangent largeur et hauteur.
    pub const fn swaps_dimensions(self) -> bool {
        matches!(self.0, 5..=8)
    }
}

/// Informations minimales lues sans décoder les pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageProbe {
    /// Largeur brute stockée dans le fichier.
    pub width: u32,
    /// Hauteur brute stockée dans le fichier.
    pub height: u32,
    pub orientation: ExifOrientation,
}

impl ImageProbe {
    /// Dimensions après application de l'orientation EXIF.
    pub fn oriented_dimensions(self) -> (u32, u32) {
        if self.orientation.swaps_dimensions() {
            (self.height, self.width)
        } else {
            (self.width, self.height)
        }
    }
}

/// Lit les dimensions et l'orientation sans décoder les pixels.
pub fn probe(path: &Path) -> Result<ImageProbe, ImageError> {
    let metadata = std::fs::metadata(path)?;
    if metadata.len() > MAX_FILE_BYTES {
        return Err(ImageError::FileTooLarge {
            bytes: metadata.len(),
            max: MAX_FILE_BYTES,
        });
    }

    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    let orientation = decoder
        .orientation()
        .map(ExifOrientation::from_image)
        .unwrap_or_default();

    validate_dimensions(width, height)?;

    Ok(ImageProbe {
        width,
        height,
        orientation,
    })
}

/// Décode l'image et applique l'orientation EXIF aux pixels.
pub fn decode(path: &Path) -> Result<DynamicImage, ImageError> {
    let reader = ImageReader::open(path)?.with_guessed_format()?;
    let mut decoder = reader.into_decoder()?;
    let (width, height) = decoder.dimensions();
    validate_dimensions(width, height)?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

fn validate_dimensions(width: u32, height: u32) -> Result<(), ImageError> {
    let pixels = u64::from(width) * u64::from(height);
    if width == 0
        || height == 0
        || width > MAX_DIMENSION
        || height > MAX_DIMENSION
        || pixels > MAX_PIXELS
    {
        return Err(ImageError::DimensionsTooLarge {
            width,
            height,
            max_dimension: MAX_DIMENSION,
            max_pixels: MAX_PIXELS,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};
    use tempfile::TempDir;

    #[test]
    fn orientation_swaps_dimensions_for_rotations() {
        assert!(!ExifOrientation::from_exif(1).swaps_dimensions());
        assert!(ExifOrientation::from_exif(5).swaps_dimensions());
        assert!(ExifOrientation::from_exif(6).swaps_dimensions());
        assert!(ExifOrientation::from_exif(7).swaps_dimensions());
        assert!(ExifOrientation::from_exif(8).swaps_dimensions());
        assert!(!ExifOrientation::from_exif(2).swaps_dimensions());
    }

    #[test]
    fn probes_png_dimensions() {
        let temp = TempDir::new().expect("temp dir");
        let path = temp.path().join("image.png");
        let image = RgbImage::from_pixel(12, 7, Rgb([10, 20, 30]));
        image.save(&path).expect("save png");

        let probe = probe(&path).expect("probe");
        assert_eq!(probe.width, 12);
        assert_eq!(probe.height, 7);
        assert_eq!(probe.oriented_dimensions(), (12, 7));
    }

    #[test]
    fn probes_webp_dimensions() {
        let temp = TempDir::new().expect("temp dir");
        let path = temp.path().join("image.webp");
        let image = RgbImage::from_pixel(9, 5, Rgb([10, 20, 30]));
        image.save(&path).expect("save webp");

        let probe = probe(&path).expect("probe");
        assert_eq!(probe.oriented_dimensions(), (9, 5));
    }

    #[test]
    fn decodes_png() {
        let temp = TempDir::new().expect("temp dir");
        let path = temp.path().join("image.png");
        let image = RgbImage::from_pixel(4, 3, Rgb([1, 2, 3]));
        image.save(&path).expect("save png");

        let decoded = decode(&path).expect("decode");
        assert_eq!((decoded.width(), decoded.height()), (4, 3));
    }

    #[test]
    fn rejects_oversized_dimensions() {
        assert!(validate_dimensions(MAX_DIMENSION + 1, 1).is_err());
        assert!(validate_dimensions(1, MAX_DIMENSION + 1).is_err());
        assert!(validate_dimensions(0, 1).is_err());
        assert!(validate_dimensions(1, 1).is_ok());
    }
}
