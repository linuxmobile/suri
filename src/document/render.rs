use std::fs;

use anyhow::{Context as _, Result, anyhow};
use image::{DynamicImage, ImageReader, imageops::FilterType};

use super::{Document, DocumentKind};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviewTone {
    pub grayscale: bool,
}

#[derive(Clone)]
pub struct BgraImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn render_page(
    document: &Document,
    page: usize,
    target_width: u32,
    tone: PreviewTone,
) -> Result<BgraImage> {
    render_pages(document, &[page], target_width, tone)?
        .into_iter()
        .next()
        .map(|(_, image)| image)
        .ok_or_else(|| anyhow!("Page {} could not be rendered", page + 1))
}

pub fn render_pages(
    document: &Document,
    pages: &[usize],
    target_width: u32,
    tone: PreviewTone,
) -> Result<Vec<(usize, BgraImage)>> {
    let target_width = target_width.max(32);
    match document.kind {
        DocumentKind::Pdf => render_pdf(document, pages, target_width, tone),
        DocumentKind::Image => render_image(document, pages, target_width, tone),
        DocumentKind::Comic => render_comic(document, pages, target_width, tone),
    }
}

fn render_pdf(
    document: &Document,
    pages: &[usize],
    target_width: u32,
    tone: PreviewTone,
) -> Result<Vec<(usize, BgraImage)>> {
    let uri = glib::filename_to_uri(&document.path, None).context("building PDF file URI")?;
    let source = poppler::Document::from_file(uri.as_str(), None)
        .map_err(|error| anyhow!("{error}"))
        .context("opening PDF for preview")?;

    let mut rendered = Vec::with_capacity(pages.len());
    for &index in pages {
        let page = source
            .page(index as i32)
            .ok_or_else(|| anyhow!("PDF page {} is unreadable", index + 1))?;
        let (width_pt, height_pt) = page.size();
        if width_pt <= 0.0 || height_pt <= 0.0 {
            continue;
        }
        let scale = f64::from(target_width) / width_pt;
        let pixel_width = target_width;
        let pixel_height = (height_pt * scale).round().max(1.0) as i32;

        let mut surface =
            cairo::ImageSurface::create(cairo::Format::ARgb32, pixel_width as i32, pixel_height)
                .context("creating preview surface")?;
        {
            let context = cairo::Context::new(&surface).context("creating preview context")?;
            context.set_source_rgb(1.0, 1.0, 1.0);
            context.paint().context("painting preview background")?;
            context.scale(scale, scale);
            page.render(&context);
        }
        surface.flush();

        let stride = surface.stride() as usize;
        let row_bytes = pixel_width as usize * 4;
        let source_data = surface.data().context("reading preview pixels")?;
        let mut pixels = Vec::with_capacity(row_bytes * pixel_height as usize);
        for row in 0..pixel_height as usize {
            let start = row * stride;
            pixels.extend_from_slice(&source_data[start..start + row_bytes]);
        }
        drop(source_data);

        if tone.grayscale {
            apply_grayscale(&mut pixels);
        }
        rendered.push((
            index,
            BgraImage {
                width: pixel_width,
                height: pixel_height as u32,
                pixels,
            },
        ));
    }

    Ok(rendered)
}

fn render_image(
    document: &Document,
    pages: &[usize],
    target_width: u32,
    tone: PreviewTone,
) -> Result<Vec<(usize, BgraImage)>> {
    let mut rendered = Vec::with_capacity(pages.len());
    for &index in pages {
        if index != 0 {
            continue;
        }
        let bytes = fs::read(&document.path).context("reading image")?;
        let image = decode(&bytes)?;
        rendered.push((index, fit_image(image, target_width, tone)?));
    }
    Ok(rendered)
}

fn render_comic(
    document: &Document,
    pages: &[usize],
    target_width: u32,
    tone: PreviewTone,
) -> Result<Vec<(usize, BgraImage)>> {
    let entries = super::comic_entries(&document.path)?;
    let file = fs::File::open(&document.path).context("opening comic archive")?;
    let mut archive = zip::ZipArchive::new(file).context("reading comic archive")?;
    let mut rendered = Vec::with_capacity(pages.len());

    for &index in pages {
        let Some((archive_index, _)) = entries.get(index) else {
            continue;
        };
        let mut entry = archive
            .by_index(*archive_index)
            .context("reading comic page")?;
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        std::io::Read::read_to_end(&mut entry, &mut bytes)
            .context("extracting comic page")?;
        let image = decode(&bytes)?;
        rendered.push((index, fit_image(image, target_width, tone)?));
    }

    Ok(rendered)
}

fn decode(bytes: &[u8]) -> Result<DynamicImage> {
    ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .context("detecting image format")?
        .decode()
        .context("decoding image")
}

fn fit_image(
    image: DynamicImage,
    target_width: u32,
    tone: PreviewTone,
) -> Result<BgraImage> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Err(anyhow!("The image has no pixels"));
    }

    let filter = if target_width <= 240 {
        FilterType::Triangle
    } else {
        FilterType::Lanczos3
    };
    let image = if width > target_width {
        let target_height =
            ((u64::from(height) * u64::from(target_width)) / u64::from(width)).max(1) as u32;
        image.resize_exact(target_width, target_height, filter)
    } else {
        image
    };
    let mut rgba = image.to_rgba8();
    if tone.grayscale {
        for pixel in rgba.chunks_exact_mut(4) {
            let value = luminance(pixel[0], pixel[1], pixel[2]);
            pixel[0] = value;
            pixel[1] = value;
            pixel[2] = value;
        }
    }
    for pixel in rgba.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }

    Ok(BgraImage {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.into_raw(),
    })
}

fn apply_grayscale(pixels: &mut [u8]) {
    for pixel in pixels.chunks_exact_mut(4) {
        let value = luminance(pixel[2], pixel[1], pixel[0]);
        pixel[0] = value;
        pixel[1] = value;
        pixel[2] = value;
    }
}

fn luminance(red: u8, green: u8, blue: u8) -> u8 {
    let value = 0.2126 * f32::from(red) + 0.7152 * f32::from(green) + 0.0722 * f32::from(blue);
    value.round().clamp(0.0, 255.0) as u8
}
