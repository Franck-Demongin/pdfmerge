use std::path::Path;

use image::{Rgb, RgbImage, Rgba, RgbaImage};
use lopdf::{Document, Object, dictionary};
use pdfmerge_core::{
    LayoutOptions, MergeRequest, PageSpec, PaperSize, SourceEntry, merge, merge_with_layout,
};
use tempfile::TempDir;

fn make_png(path: &Path, width: u32, height: u32) {
    let image = RgbImage::from_pixel(width, height, Rgb([20, 40, 60]));
    image.save(path).expect("save png");
}

fn make_rgba_png(path: &Path, width: u32, height: u32) {
    let image = RgbaImage::from_pixel(width, height, Rgba([20, 40, 60, 128]));
    image.save(path).expect("save rgba png");
}

fn make_jpeg(path: &Path, width: u32, height: u32) {
    let image = RgbImage::from_pixel(width, height, Rgb([200, 100, 50]));
    image.save(path).expect("save jpeg");
}

fn request(sources: Vec<SourceEntry>, output: &Path) -> MergeRequest {
    MergeRequest {
        sources,
        output: output.to_path_buf(),
        overwrite: true,
    }
}

fn source(path: &Path) -> SourceEntry {
    SourceEntry {
        path: path.to_path_buf(),
        spec: PageSpec::all(),
    }
}

fn page_media_box(document: &Document, page_id: lopdf::ObjectId) -> (f64, f64) {
    let page = document.get_dictionary(page_id).expect("page");
    let media_box = page
        .get(b"MediaBox")
        .and_then(Object::as_array)
        .expect("media box");
    let width = media_box[2].as_float().expect("width") as f64;
    let height = media_box[3].as_float().expect("height") as f64;
    (width, height)
}

fn image_stream<'a>(document: &'a Document, page_id: lopdf::ObjectId) -> &'a lopdf::Stream {
    let page = document.get_dictionary(page_id).expect("page");
    let resources = page
        .get(b"Resources")
        .and_then(Object::as_dict)
        .expect("resources");
    let xobjects = resources
        .get(b"XObject")
        .and_then(Object::as_dict)
        .expect("xobjects");
    let (_, reference) = xobjects.iter().next().expect("image xobject");
    document
        .get_object(reference.as_reference().expect("reference"))
        .and_then(Object::as_stream)
        .expect("image stream")
}

fn image_dimensions(stream: &lopdf::Stream) -> (i64, i64) {
    let width = stream
        .dict
        .get(b"Width")
        .and_then(Object::as_i64)
        .expect("width");
    let height = stream
        .dict
        .get(b"Height")
        .and_then(Object::as_i64)
        .expect("height");
    (width, height)
}

#[test]
fn merges_single_png_on_a4() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("photo.png");
    make_png(&image, 600, 400);
    let output = temp.path().join("out.pdf");

    let report = merge(&request(vec![source(&image)], &output), |_| {}).expect("merge");
    assert_eq!(report.page_count, 1);
    assert_eq!(report.image_page_count, 1);
    assert_eq!(report.pdf_page_count, 0);
    assert_eq!(report.items.len(), 1);

    let document = Document::load(&output).expect("load output");
    let pages = document.get_pages();
    assert_eq!(pages.len(), 1);
    let page_id = *pages.get(&1).expect("page 1");
    let (width, height) = page_media_box(&document, page_id);
    assert!((width - 595.28).abs() < 0.1, "width {width}");
    assert!((height - 841.89).abs() < 0.1, "height {height}");

    let stream = image_stream(&document, page_id);
    assert_eq!(image_dimensions(stream), (600, 400));
}

#[test]
fn scales_oversized_image_and_records_report() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("large.jpg");
    make_jpeg(&image, 4032, 3024);
    let output = temp.path().join("out.pdf");

    let report = merge(&request(vec![source(&image)], &output), |_| {}).expect("merge");
    let image_report = report.items[0].image.as_ref().expect("image report");
    assert!((image_report.display_width_pt - 566.93).abs() < 0.2);
    assert!((image_report.display_height_pt - 425.20).abs() < 0.2);
    assert!((image_report.effective_dpi - 300.0).abs() < 1.0);
    assert!(image_report.downscaled);
}

#[test]
fn rotates_landscape_image_when_requested() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("landscape.png");
    make_png(&image, 600, 400);
    let output = temp.path().join("out.pdf");
    let layout = LayoutOptions::new(PaperSize::A4, 5.0, false, true);

    let report =
        merge_with_layout(&request(vec![source(&image)], &output), &layout, |_| {}).expect("merge");
    let image_report = report.items[0].image.as_ref().expect("image report");
    assert_eq!(image_report.rotation_degrees, 90);
    assert_eq!(
        (image_report.pixel_width, image_report.pixel_height),
        (400, 600)
    );
    assert!((image_report.display_width_pt - 96.0).abs() < 0.2);
    assert!((image_report.display_height_pt - 144.0).abs() < 0.2);
}

#[test]
fn preserves_alpha_with_smask() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("alpha.png");
    make_rgba_png(&image, 100, 100);
    let output = temp.path().join("out.pdf");

    let report = merge(&request(vec![source(&image)], &output), |_| {}).expect("merge");
    assert!(report.items[0].image.as_ref().expect("image").has_alpha);

    let document = Document::load(&output).expect("load output");
    let page_id = *document.get_pages().get(&1).expect("page");
    let stream = image_stream(&document, page_id);
    assert!(stream.dict.get(b"SMask").is_ok());
    assert_eq!(
        stream
            .dict
            .get(b"Filter")
            .and_then(Object::as_name)
            .expect("filter"),
        b"FlateDecode"
    );
}

#[test]
fn keeps_mixed_source_order() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("photo.png");
    make_png(&image, 100, 100);
    let pdf_path = temp.path().join("doc.pdf");
    {
        let mut document = Document::with_version("1.5");
        let pages_id = document.new_object_id();
        let page_id = document.new_object_id();
        let page = dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => Object::Array(vec![
                Object::Integer(0),
                Object::Integer(0),
                Object::Integer(100),
                Object::Integer(100),
            ]),
        };
        document.set_object(page_id, Object::Dictionary(page));
        let pages = dictionary! {
            "Type" => "Pages",
            "Kids" => Object::Array(vec![Object::Reference(page_id)]),
            "Count" => Object::Integer(1),
        };
        document.set_object(pages_id, Object::Dictionary(pages));
        let catalog_id = document.new_object_id();
        document.set_object(
            catalog_id,
            Object::Dictionary(dictionary! {
                "Type" => "Catalog",
                "Pages" => Object::Reference(pages_id),
            }),
        );
        document.trailer.set("Root", Object::Reference(catalog_id));
        document.save(&pdf_path).expect("save pdf");
    }
    let output = temp.path().join("out.pdf");

    let report = merge(
        &request(
            vec![source(&pdf_path), source(&image), source(&pdf_path)],
            &output,
        ),
        |_| {},
    )
    .expect("merge");
    assert_eq!(report.page_count, 3);
    assert_eq!(report.pdf_page_count, 2);
    assert_eq!(report.image_page_count, 1);
    assert_eq!(report.items[1].kind, pdfmerge_core::SourceKind::Image);
}

#[test]
fn rejects_page_selection_on_image() {
    let temp = TempDir::new().expect("temp dir");
    let image = temp.path().join("photo.png");
    make_png(&image, 100, 100);
    let output = temp.path().join("out.pdf");
    let request = request(
        vec![SourceEntry {
            path: image,
            spec: PageSpec::parse("1").expect("parse"),
        }],
        &output,
    );

    let error = merge(&request, |_| {}).unwrap_err();
    assert!(matches!(
        error,
        pdfmerge_core::MergeError::ImageSelection(_)
    ));
    assert!(!output.exists());
}
