pub mod printable;
pub mod render;

use std::{
    cmp::Ordering,
    fs::File,
    io::Cursor,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering as AtomicOrdering},
};

use anyhow::{Context as _, Result, anyhow, bail};
use image::ImageReader;
use zip::ZipArchive;

pub const IMAGE_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "avif",
];

static NEXT_DOCUMENT_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentKind {
    Pdf,
    Image,
    Comic,
}

impl DocumentKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF document",
            Self::Image => "Image",
            Self::Comic => "Comic archive",
        }
    }
}

#[derive(Clone, Debug)]
pub struct PageMeta {
    pub width_pt: f32,
    pub height_pt: f32,
}

#[derive(Clone, Debug)]
pub struct Document {
    pub id: u64,
    pub path: PathBuf,
    pub title: String,
    pub kind: DocumentKind,
    pub pages: Vec<PageMeta>,
}

impl Document {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let title = path
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let id = NEXT_DOCUMENT_ID.fetch_add(1, AtomicOrdering::Relaxed);

        let (kind, pages) = match extension.as_str() {
            "pdf" => (DocumentKind::Pdf, pdf_pages(&path)?),
            "cbz" => (DocumentKind::Comic, comic_pages(&path)?),
            extension if IMAGE_EXTENSIONS.contains(&extension) => {
                (DocumentKind::Image, image_page(&path)?)
            }
            _ => bail!("Suri cannot open .{extension} files yet"),
        };

        if pages.is_empty() {
            bail!("The document contains no printable pages");
        }

        Ok(Self {
            id,
            path,
            title,
            kind,
            pages,
        })
    }

    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn page_meta(&self, index: usize) -> Option<&PageMeta> {
        self.pages.get(index)
    }

    pub fn is_raster(&self) -> bool {
        matches!(self.kind, DocumentKind::Image | DocumentKind::Comic)
    }
}

pub fn is_supported(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    extension == "pdf" || extension == "cbz" || IMAGE_EXTENSIONS.contains(&extension.as_str())
}

fn pdf_pages(path: &Path) -> Result<Vec<PageMeta>> {
    let uri = glib::filename_to_uri(path, None).context("building PDF file URI")?;
    let document = poppler::Document::from_file(uri.as_str(), None)
        .map_err(|error| anyhow!("{error}"))
        .context("opening PDF")?;
    let count = document.n_pages().max(0) as usize;
    let mut pages = Vec::with_capacity(count);
    for index in 0..count {
        let page = document
            .page(index as i32)
            .ok_or_else(|| anyhow!("PDF page {} is unreadable", index + 1))?;
        let (width, height) = page.size();
        pages.push(PageMeta {
            width_pt: width as f32,
            height_pt: height as f32,
        });
    }
    Ok(pages)
}

fn image_page(path: &Path) -> Result<Vec<PageMeta>> {
    let (width, height) = ImageReader::open(path)
        .context("opening image")?
        .into_dimensions()
        .context("reading image dimensions")?;
    Ok(vec![page_from_pixels(width, height)])
}

fn comic_pages(path: &Path) -> Result<Vec<PageMeta>> {
    let entries = comic_entries(path)?;
    if entries.is_empty() {
        bail!("The comic archive contains no supported images");
    }

    let first = read_comic_page(path, entries[0].0)?;
    let (width, height) = ImageReader::new(Cursor::new(first))
        .with_guessed_format()
        .context("detecting comic page format")?
        .into_dimensions()
        .context("reading comic page dimensions")?;
    let page = page_from_pixels(width, height);
    Ok(vec![page; entries.len()])
}

fn page_from_pixels(width: u32, height: u32) -> PageMeta {
    const PRINT_DPI: f32 = 300.0;
    PageMeta {
        width_pt: width as f32 * 72.0 / PRINT_DPI,
        height_pt: height as f32 * 72.0 / PRINT_DPI,
    }
}

pub fn comic_entries(path: &Path) -> Result<Vec<(usize, String)>> {
    let file = File::open(path).context("opening comic archive")?;
    let archive = ZipArchive::new(file).context("reading comic archive")?;
    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let Some(name) = archive.name_for_index(index).and_then(Result::ok) else {
            continue;
        };
        if name.ends_with('/') {
            continue;
        }
        let extension = Path::new(name.as_ref())
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if IMAGE_EXTENSIONS.contains(&extension.as_str()) {
            entries.push((index, name.into_owned()));
        }
    }
    entries.sort_by(|left, right| natural_cmp(&left.1, &right.1));
    Ok(entries)
}

pub fn read_comic_page(path: &Path, archive_index: usize) -> Result<Vec<u8>> {
    let file = File::open(path).context("opening comic archive")?;
    let mut archive = ZipArchive::new(file).context("reading comic archive")?;
    let mut entry = archive
        .by_index(archive_index)
        .context("reading comic page")?;
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    std::io::Read::read_to_end(&mut entry, &mut bytes).context("extracting comic page")?;
    Ok(bytes)
}

fn natural_cmp(left: &str, right: &str) -> Ordering {
    let mut left_chars = left.chars().peekable();
    let mut right_chars = right.chars().peekable();

    loop {
        match (left_chars.peek(), right_chars.peek()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(left_char), Some(right_char)) => {
                if left_char.is_ascii_digit() && right_char.is_ascii_digit() {
                    let left_number = take_number(&mut left_chars);
                    let right_number = take_number(&mut right_chars);
                    match left_number.cmp(&right_number) {
                        Ordering::Equal => continue,
                        ordering => return ordering,
                    }
                }

                let left_lower = left_char.to_ascii_lowercase();
                let right_lower = right_char.to_ascii_lowercase();
                match left_lower.cmp(&right_lower) {
                    Ordering::Equal => {
                        left_chars.next();
                        right_chars.next();
                    }
                    ordering => return ordering,
                }
            }
        }
    }
}

fn take_number(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> u64 {
    let mut value = 0u64;
    while let Some(character) = chars.peek() {
        let Some(digit) = character.to_digit(10) else {
            break;
        };
        value = value.saturating_mul(10).saturating_add(digit as u64);
        chars.next();
    }
    value
}
