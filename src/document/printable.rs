use std::{
    fs::{self, File},
    io::Cursor,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use anyhow::{Context as _, Result, anyhow};
use image::{DynamicImage, ImageReader, codecs::jpeg::JpegEncoder};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref};

use crate::{media::MediaChoice, theme};

use super::{Document, DocumentKind};

const IMAGE_NAME: Name<'static> = Name(b"Im");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintQuality {
    Draft,
    Normal,
    High,
}

impl PrintQuality {
    pub fn jpeg_quality(self) -> u8 {
        match self {
            Self::Draft => 82,
            Self::Normal => 92,
            Self::High => 96,
        }
    }
}

pub struct PrintableOptions {
    pub media: MediaChoice,
    pub grayscale: bool,
    pub quality: PrintQuality,
}

pub fn prepare_printable(
    document: &Document,
    options: &PrintableOptions,
) -> Result<PathBuf> {
    if document.kind == DocumentKind::Pdf {
        return Ok(document.path.clone());
    }

    let path = temporary_pdf_path(document.id);
    let bytes = build_raster_pdf(document, options)?;
    fs::write(&path, bytes).context("writing temporary print file")?;
    Ok(path)
}

fn temporary_pdf_path(document_id: u64) -> PathBuf {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    theme::cache_root().join(format!(
        "suri-{}-{document_id}-{timestamp}.pdf",
        std::process::id()
    ))
}

fn build_raster_pdf(document: &Document, options: &PrintableOptions) -> Result<Vec<u8>> {
    let mut pdf = Pdf::new();
    let catalog_id = Ref::new(1);
    let page_tree_id = Ref::new(2);
    let mut next_ref = 3i32;
    let mut page_ids = Vec::new();

    let page_width = options.media.width_pt;
    let page_height = options.media.height_pt;
    if page_width <= 0.0 || page_height <= 0.0 {
        return Err(anyhow!("The selected paper size is invalid"));
    }
    let margin = if options.media.is_borderless() {
        0.0
    } else {
        18.0
    };

    let mut add_page = |image: DynamicImage| -> Result<()> {
        let encoded = encode_image(image, options.grayscale, options.quality)?;
        let image_id = Ref::new(next_ref);
        let content_id = Ref::new(next_ref + 1);
        let page_id = Ref::new(next_ref + 2);
        next_ref += 3;

        let (image_width, image_height) = (encoded.width as f32, encoded.height as f32);
        let available_width = (page_width - margin * 2.0).max(1.0);
        let available_height = (page_height - margin * 2.0).max(1.0);
        let scale = (available_width / image_width).min(available_height / image_height);
        let draw_width = image_width * scale;
        let draw_height = image_height * scale;
        let offset_x = (page_width - draw_width) / 2.0;
        let offset_y = (page_height - draw_height) / 2.0;

        {
            let mut image_object = pdf.image_xobject(image_id, &encoded.bytes);
            image_object.filter(Filter::DctDecode);
            image_object.width(encoded.width);
            image_object.height(encoded.height);
            if encoded.grayscale {
                image_object.color_space().device_gray();
            } else {
                image_object.color_space().device_rgb();
            }
            image_object.bits_per_component(8);
            image_object.finish();
        }

        let mut content = Content::new();
        content.save_state();
        content.transform([draw_width, 0.0, 0.0, draw_height, offset_x, offset_y]);
        content.x_object(IMAGE_NAME);
        content.restore_state();
        pdf.stream(content_id, &content.finish());

        let mut page = pdf.page(page_id);
        page.media_box(Rect::new(0.0, 0.0, page_width, page_height));
        page.parent(page_tree_id);
        page.contents(content_id);
        page.resources().x_objects().pair(IMAGE_NAME, image_id);
        page.finish();

        page_ids.push(page_id);
        Ok(())
    };

    match document.kind {
        DocumentKind::Image => {
            let image = load_image(&document.path)?;
            add_page(image)?;
        }
        DocumentKind::Comic => {
            let entries = super::comic_entries(&document.path)?;
            let file = File::open(&document.path).context("opening comic archive")?;
            let mut archive = zip::ZipArchive::new(file).context("reading comic archive")?;
            for (archive_index, name) in entries {
                let mut entry = archive
                    .by_index(archive_index)
                    .with_context(|| format!("reading {name}"))?;
                let mut bytes = Vec::with_capacity(entry.size() as usize);
                std::io::Read::read_to_end(&mut entry, &mut bytes)
                    .with_context(|| format!("extracting {name}"))?;
                let image = decode_image(&bytes).with_context(|| format!("decoding {name}"))?;
                add_page(image)?;
            }
        }
        DocumentKind::Pdf => unreachable!("PDF documents are printed without conversion"),
    }

    if page_ids.is_empty() {
        return Err(anyhow!("There are no printable pages"));
    }

    let page_count = page_ids.len() as i32;
    pdf.catalog(catalog_id).pages(page_tree_id);
    pdf.pages(page_tree_id).kids(page_ids).count(page_count);
    Ok(pdf.finish())
}

struct EncodedImage {
    bytes: Vec<u8>,
    width: i32,
    height: i32,
    grayscale: bool,
}

fn encode_image(
    image: DynamicImage,
    grayscale: bool,
    quality: PrintQuality,
) -> Result<EncodedImage> {
    let (width, height) = (image.width(), image.height());
    if width == 0 || height == 0 {
        return Err(anyhow!("The image has no pixels"));
    }
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, quality.jpeg_quality());

    let composited = composite_on_white(image);
    if grayscale {
        encoder
            .encode_image(&composited.to_luma8())
            .context("encoding grayscale JPEG")?;
    } else {
        encoder
            .encode_image(&composited.to_rgb8())
            .context("encoding JPEG")?;
    }

    Ok(EncodedImage {
        bytes,
        width: width as i32,
        height: height as i32,
        grayscale,
    })
}

fn composite_on_white(image: DynamicImage) -> DynamicImage {
    if !image.color().has_alpha() {
        return image;
    }
    let mut rgba = image.to_rgba8();
    for pixel in rgba.chunks_exact_mut(4) {
        let alpha = u16::from(pixel[3]);
        if alpha == 255 {
            continue;
        }
        let inverse = 255 - alpha;
        for channel in 0..3 {
            pixel[channel] = ((u16::from(pixel[channel]) * alpha + 255 * inverse) / 255) as u8;
        }
        pixel[3] = 255;
    }
    DynamicImage::ImageRgba8(rgba)
}

fn load_image(path: &Path) -> Result<DynamicImage> {
    let bytes = fs::read(path).context("reading image")?;
    decode_image(&bytes)
}

fn decode_image(bytes: &[u8]) -> Result<DynamicImage> {
    ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("detecting image format")?
        .decode()
        .context("decoding image")
}
