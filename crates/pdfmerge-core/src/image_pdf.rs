use std::path::Path;

use image::DynamicImage;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use crate::MergeError;
use crate::image_source;
use crate::layout::ImagePlan;

/// Résultat de l'ajout d'une page image.
pub struct ImagePageResult {
    pub page_id: ObjectId,
    pub encoding: String,
    pub has_alpha: bool,
    pub warnings: Vec<String>,
}

/// Décode, encode et ajoute une page image au document cible.
pub fn add_image_page(
    target: &mut Document,
    pages_root: ObjectId,
    path: &Path,
    plan: &ImagePlan,
) -> Result<ImagePageResult, MergeError> {
    let image = image_source::decode(path).map_err(|error| MergeError::ImageDecode {
        path: path.to_path_buf(),
        message: error.to_string(),
    })?;

    let mut image = if plan.rotation_degrees == 90 {
        image.rotate90()
    } else {
        image
    };

    if plan.downscaled {
        image = image.resize_exact(
            plan.target_pixel_width,
            plan.target_pixel_height,
            FilterType::CatmullRom,
        );
    }

    let mut warnings = Vec::new();
    if is_16_bit(image.color()) {
        warnings.push("image 16 bits convertie en 8 bits".to_owned());
    }

    let has_alpha = image.color().has_alpha();
    let (image_id, encoding) = if has_alpha {
        let image_id = add_rgba_flate_image(target, image)?;
        (image_id, "Flate RGBA")
    } else if is_png(path) {
        let image_id = add_rgb_flate_image(target, image)?;
        (image_id, "Flate RGB")
    } else {
        let image_id = add_jpeg_image(target, image)?;
        (image_id, "JPEG q90")
    };

    let content = format!(
        "q {:.4} 0 0 {:.4} {:.4} {:.4} cm /Im0 Do Q\n",
        plan.display_width_pt, plan.display_height_pt, plan.x_pt, plan.y_pt
    );
    let content_id = target.add_object(Object::Stream(compressed_stream(
        Dictionary::new(),
        content.into_bytes(),
    )?));

    let mut xobjects = Dictionary::new();
    xobjects.set(b"Im0", Object::Reference(image_id));
    let mut resources = Dictionary::new();
    resources.set(b"XObject", Object::Dictionary(xobjects));

    let (paper_width, paper_height) = (
        plan.printable_area.paper_width_pt,
        plan.printable_area.paper_height_pt,
    );
    let media_box = Object::Array(vec![
        Object::Real(0.0),
        Object::Real(0.0),
        Object::Real(paper_width as f32),
        Object::Real(paper_height as f32),
    ]);

    let mut page = Dictionary::new();
    page.set("Type", Object::Name(b"Page".to_vec()));
    page.set("Parent", Object::Reference(pages_root));
    page.set("MediaBox", media_box.clone());
    page.set("CropBox", media_box);
    page.set("Resources", Object::Dictionary(resources));
    page.set("Contents", Object::Reference(content_id));
    let page_id = target.add_object(Object::Dictionary(page));

    Ok(ImagePageResult {
        page_id,
        encoding: encoding.to_owned(),
        has_alpha,
        warnings,
    })
}

fn add_jpeg_image(target: &mut Document, image: DynamicImage) -> Result<ObjectId, MergeError> {
    let rgb = image.into_rgb8();
    let (width, height) = rgb.dimensions();
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 90);
    encoder
        .encode_image(&rgb)
        .map_err(|error| MergeError::ImageEncode(error.to_string()))?;

    let mut dict = base_image_dict(width, height);
    dict.set("Filter", Object::Name(b"DCTDecode".to_vec()));
    Ok(target.add_object(Object::Stream(Stream::new(dict, bytes))))
}

fn add_rgb_flate_image(target: &mut Document, image: DynamicImage) -> Result<ObjectId, MergeError> {
    let rgb = image.into_rgb8();
    let (width, height) = rgb.dimensions();
    let stream = compressed_stream(base_image_dict(width, height), rgb.into_raw())?;
    Ok(target.add_object(Object::Stream(stream)))
}

fn add_rgba_flate_image(
    target: &mut Document,
    image: DynamicImage,
) -> Result<ObjectId, MergeError> {
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    let pixel_count = (width as usize).saturating_mul(height as usize);
    let mut rgb = Vec::with_capacity(pixel_count.saturating_mul(3));
    let mut alpha = Vec::with_capacity(pixel_count);
    for pixel in rgba.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
        alpha.push(pixel.0[3]);
    }

    let mut smask_dict = Dictionary::new();
    smask_dict.set("Type", Object::Name(b"XObject".to_vec()));
    smask_dict.set("Subtype", Object::Name(b"Image".to_vec()));
    smask_dict.set("Width", Object::Integer(i64::from(width)));
    smask_dict.set("Height", Object::Integer(i64::from(height)));
    smask_dict.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
    smask_dict.set("BitsPerComponent", Object::Integer(8));
    let smask_stream = compressed_stream(smask_dict, alpha)?;
    let smask_id = target.add_object(Object::Stream(smask_stream));

    let mut dict = base_image_dict(width, height);
    dict.set("SMask", Object::Reference(smask_id));
    let stream = compressed_stream(dict, rgb)?;

    Ok(target.add_object(Object::Stream(stream)))
}

fn base_image_dict(width: u32, height: u32) -> Dictionary {
    let mut dict = Dictionary::new();
    dict.set("Type", Object::Name(b"XObject".to_vec()));
    dict.set("Subtype", Object::Name(b"Image".to_vec()));
    dict.set("Width", Object::Integer(i64::from(width)));
    dict.set("Height", Object::Integer(i64::from(height)));
    dict.set("ColorSpace", Object::Name(b"DeviceRGB".to_vec()));
    dict.set("BitsPerComponent", Object::Integer(8));
    dict.set("Interpolate", Object::Boolean(true));
    dict
}

fn compressed_stream(dict: Dictionary, content: Vec<u8>) -> Result<Stream, MergeError> {
    let mut stream = Stream::new(dict, content);
    stream.compress().map_err(MergeError::Pdf)?;
    Ok(stream)
}

fn is_png(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.eq_ignore_ascii_case("png"))
        .unwrap_or(false)
}

fn is_16_bit(color: image::ColorType) -> bool {
    matches!(
        color,
        image::ColorType::L16
            | image::ColorType::La16
            | image::ColorType::Rgb16
            | image::ColorType::Rgba16
            | image::ColorType::Rgb32F
            | image::ColorType::Rgba32F
    )
}
