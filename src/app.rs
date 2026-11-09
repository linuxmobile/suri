use std::{
    collections::HashMap,
    fs,
    io::Read,
    path::PathBuf,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use gpui::{
    App, ClipboardEntry, ClipboardItem, Context, DevicePixels, FocusHandle, Focusable, Image,
    Pixels, Point, RenderImage, ScrollHandle, Size, Window, prelude::*, px,
};
use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};

use crate::{
    config::Config,
    diagnostics,
    document::{
        Document,
        printable::{PrintQuality, PrintableOptions, prepare_printable},
        render::{self, BgraImage},
    },
    print::{
        self, ColorMode, Duplex, NUp, Orientation, PageSelection, PrintSettings, Printer,
        PrinterCapabilities, Scale, Supply,
    },
    scan::{self, ScanCapabilities, ScanDevice, ScanMode, ScanRequest, ScanResult},
    theme::{self, Theme},
};



#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusTone {
    Info,
    Success,
    Warning,
    Error,
}

pub struct Status {
    pub tone: StatusTone,
    pub message: String,
}

pub struct OpenDocument {
    pub document: Document,
}

pub struct Preview {
    pub page: usize,
    pub image: Option<Arc<RenderImage>>,
    pub loading: bool,
    pub error: Option<String>,
    pub generation: u64,
    pub zoom: f32,
    pub canvas: Size<Pixels>,
    pub scroll: ScrollHandle,
    pub pan_last: Option<Point<Pixels>>,
}

impl Preview {
    /// Display size for a rendered page, fitted to the preview canvas and scaled by zoom.
    pub fn image_size(
        &self,
        scale: Scale,
        inset: f32,
        natural: Size<DevicePixels>,
    ) -> Option<Size<Pixels>> {
        let canvas_width = f32::from(self.canvas.width);
        let canvas_height = f32::from(self.canvas.height);
        let natural_width = u32::from(natural.width) as f32;
        let natural_height = u32::from(natural.height) as f32;
        if canvas_width <= 0.0
            || canvas_height <= 0.0
            || natural_width <= 0.0
            || natural_height <= 0.0
        {
            return None;
        }
        let border = 2.0; // 1px on each side
        let available_width = (canvas_width - border - inset * 2.0).max(0.0);
        let available_height = (canvas_height - border - inset * 2.0).max(0.0);
        if available_width <= 0.0 || available_height <= 0.0 {
            return None;
        }
        let ratio = natural_width / natural_height;
        let available_ratio = available_width / available_height;
        let (width, height) = match scale {
            Scale::Fit if available_ratio > ratio => (available_height * ratio, available_height),
            Scale::Fit => (available_width, available_width / ratio),
            Scale::Fill if available_ratio > ratio => (available_width, available_width / ratio),
            Scale::Fill => (available_height * ratio, available_height),
            Scale::Actual => (natural_width, natural_height),
        };
        Some(Size::new(px(width * self.zoom), px(height * self.zoom)))
    }

    pub fn reset_pan(&mut self) {
        self.scroll.set_offset(Point::default());
        self.pan_last = None;
    }
}

/// A cached rendered image with its pixel footprint and LRU timestamp.
pub struct CachedImage {
    pub image: Arc<RenderImage>,
    bytes: u64,
    last_used: u64,
}

/// Pixel budget for full-page previews (1200 px wide).
const PREVIEW_CACHE_LIMIT_BYTES: u64 = 128 * 1024 * 1024;
/// Pixel budget for 132 px thumbnails.
const THUMBNAIL_CACHE_LIMIT_BYTES: u64 = 64 * 1024 * 1024;

pub enum Overlay {
    None,
    Diagnostics,
    Scan,
    Themes,
    Picker(Picker),
}

pub struct Picker {
    pub title: String,
    pub options: Vec<PickerOption>,
    pub target: PickerTarget,
}

pub struct PickerOption {
    pub value: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone)]
pub enum PickerTarget {
    Media,
    MediaType,
    InputSlot,
    Resolution,
    ColorModel,
    Driver(String),
}

pub struct ScanState {
    pub devices: Vec<ScanDevice>,
    pub selected: usize,
    pub capabilities: ScanCapabilities,
    pub mode: ScanMode,
    pub resolution: u32,
    pub source: Option<String>,
    pub loading_devices: bool,
    pub loading_capabilities: bool,
    pub busy: bool,
    pub result: Option<ScanResult>,
    pub preview: Option<Arc<RenderImage>>,
    pub error: Option<String>,
    pub generation: u64,
}

impl Default for ScanState {
    fn default() -> Self {
        let capabilities = ScanCapabilities::default();
        Self {
            devices: Vec::new(),
            selected: 0,
            mode: capabilities.default_mode,
            resolution: capabilities.default_resolution,
            source: capabilities.default_source.clone(),
            capabilities,
            loading_devices: false,
            loading_capabilities: false,
            busy: false,
            result: None,
            preview: None,
            error: None,
            generation: 0,
        }
    }
}

pub struct Suri {
    pub focus_handle: FocusHandle,
    pub themes: Vec<Theme>,
    pub theme_index: usize,
    pub config: Config,
    pub printers: Vec<Printer>,
    pub selected_printer: usize,
    pub capabilities: PrinterCapabilities,
    pub jobs: Vec<print::Job>,
    pub documents: Vec<OpenDocument>,
    pub active: Option<usize>,
    pub settings: Option<PrintSettings>,
    pub preview: Preview,
    pub thumbnails: HashMap<(u64, usize), CachedImage>,
    pub preview_cache: HashMap<(u64, usize), CachedImage>,
    /// Last viewed page and zoom per document id.
    positions: HashMap<u64, (usize, f32)>,
    /// Monotonic clock for cache eviction order.
    cache_clock: u64,
    pub status: Status,
    pub overlay: Overlay,
    pub scan: ScanState,
    pub diagnostics: Option<diagnostics::Report>,
    pub diagnostics_loading: bool,
    pub loading_printers: bool,
    pub loading_capabilities: bool,
    pub printing: bool,
    pub thumbnail_generation: u64,
}

impl Suri {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let config = Config::load();
        let themes = theme::load_themes();
        let theme_index = config
            .theme
            .as_ref()
            .and_then(|name| {
                themes
                    .iter()
                    .position(|theme| theme.name.eq_ignore_ascii_case(name))
            })
            .or_else(|| {
                themes
                    .iter()
                    .position(|theme| theme.name.eq_ignore_ascii_case("Suri Dark"))
            })
            .unwrap_or(0);
        let capabilities = PrinterCapabilities::default();
        let mut app = Self {
            focus_handle: cx.focus_handle(),
            themes,
            theme_index,
            config,
            printers: Vec::new(),
            selected_printer: 0,
            capabilities,
            jobs: Vec::new(),
            documents: Vec::new(),
            active: None,
            settings: None,
            preview: Preview {
                page: 0,
                image: None,
                loading: false,
                error: None,
                generation: 0,
                zoom: 1.0,
                canvas: Size::default(),
                scroll: ScrollHandle::new(),
                pan_last: None,
            },
            thumbnails: HashMap::new(),
            preview_cache: HashMap::new(),
            positions: HashMap::new(),
            cache_clock: 0,
            status: Status {
                tone: StatusTone::Info,
                message: "Drop a PDF, image, or comic archive, or press Ctrl+V to paste."
                    .to_string(),
            },
            overlay: Overlay::None,
            scan: ScanState {
                mode: ScanMode::Color,
                resolution: 300,
                ..ScanState::default()
            },
            diagnostics: None,
            diagnostics_loading: false,
            loading_printers: false,
            loading_capabilities: false,
            printing: false,
            thumbnail_generation: 0,
        };
        app.refresh_printers(cx);
        app
    }

    pub fn theme(&self) -> &Theme {
        &self.themes[self.theme_index.min(self.themes.len().saturating_sub(1))]
    }

    pub fn active_document(&self) -> Option<&Document> {
        self.active
            .and_then(|index| self.documents.get(index))
            .map(|open| &open.document)
    }

    pub fn active_document_id(&self) -> Option<u64> {
        self.active_document().map(|document| document.id)
    }

    pub fn selected_printer(&self) -> Option<&Printer> {
        self.printers.get(self.selected_printer)
    }

    pub fn preview_grayscale(&self) -> bool {
        self.settings
            .as_ref()
            .map(|settings| {
                settings.color.grayscale()
                    || settings
                        .color_model
                        .as_ref()
                        .map(|model| {
                            self.capabilities
                                .color_models
                                .iter()
                                .find(|choice| choice.keyword == *model)
                                .map(|choice| {
                                    let keyword = choice.keyword.to_ascii_lowercase();
                                    let label = choice.label.to_ascii_lowercase();
                                    keyword.contains("gray")
                                        || keyword.contains("grey")
                                        || label.contains("gray")
                                        || label.contains("grey")
                                })
                                .unwrap_or_else(|| model.to_ascii_lowercase().contains("gray"))
                        })
                        .unwrap_or(false)
            })
            .unwrap_or(false)
    }

    pub fn supplies(&self) -> &[Supply] {
        self.capabilities
            .ipp
            .as_ref()
            .map(|info| info.supplies.as_slice())
            .unwrap_or(&[])
    }

    fn set_status(&mut self, tone: StatusTone, message: impl Into<String>) {
        self.status = Status {
            tone,
            message: message.into(),
        };
    }

    fn refresh_printers(&mut self, cx: &mut Context<Self>) {
        self.loading_printers = true;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async { print::cups::list_printers() }).await;
            this.update(cx, |this, cx| {
                this.loading_printers = false;
                match result {
                    Ok(printers) => {
                        this.apply_printers(printers, cx);
                        if this.printers.is_empty() {
                            this.set_status(
                                StatusTone::Warning,
                                "No printers are configured in CUPS. Open diagnostics for details.",
                            );
                        }
                    }
                    Err(error) => {
                        this.set_status(
                            StatusTone::Error,
                            format!("Could not reach CUPS: {error}"),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn apply_printers(&mut self, printers: Vec<Printer>, cx: &mut Context<Self>) {
        let current = self.selected_printer().map(|printer| printer.name.clone());
        let preferred = current.or_else(|| self.config.printer.clone());
        self.printers = printers;
        self.selected_printer = preferred
            .as_ref()
            .and_then(|name| {
                self.printers
                    .iter()
                    .position(|printer| printer.name == *name)
            })
            .or_else(|| {
                self.printers
                    .iter()
                    .position(|printer| printer.is_default)
            })
            .unwrap_or(0);

        if let Some(printer) = self.printers.get(self.selected_printer) {
            let name = printer.name.clone();
            self.config.printer = Some(name.clone());
            self.save_config();
            self.load_capabilities(name, cx);
            self.refresh_jobs(cx);
        } else {
            self.capabilities = PrinterCapabilities::default();
            self.jobs.clear();
        }
    }

    fn save_config(&self) {
        if let Err(error) = self.config.save() {
            log::warn!("could not save config: {error}");
        }
    }

    fn load_capabilities(&mut self, printer: String, cx: &mut Context<Self>) {
        self.loading_capabilities = true;
        self.capabilities = PrinterCapabilities::default();
        let wanted = printer.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { PrinterCapabilities::load(&printer) })
                .await;
            this.update(cx, |this, cx| {
                if this.selected_printer().map(|printer| printer.name.as_str())
                    != Some(wanted.as_str())
                {
                    return;
                }
                this.loading_capabilities = false;
                match result {
                    Ok(capabilities) => {
                        this.capabilities = capabilities;
                        this.rebuild_settings();
                        this.request_preview(cx);
                    }
                    Err(error) => {
                        this.set_status(
                            StatusTone::Warning,
                            format!("Capabilities are limited: {error}"),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn refresh_jobs(&mut self, cx: &mut Context<Self>) {
        let printer = self.selected_printer().map(|printer| printer.name.clone());
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { print::cups::active_jobs(printer.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                if let Ok(jobs) = result {
                    this.jobs = jobs;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn rebuild_settings(&mut self) {
        let Some(document) = self.active_document() else {
            self.settings = None;
            return;
        };
        let Some(printer) = self.selected_printer() else {
            self.settings = None;
            return;
        };
        self.settings = Some(PrintSettings::default_for(
            &printer.name,
            document,
            &self.capabilities,
        ));
    }

    fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let mut accepted = Vec::new();
        let mut rejected = Vec::new();
        let mut existing = Vec::new();
        for path in paths {
            if !crate::document::is_supported(&path) {
                rejected.push(path);
                continue;
            }
            if let Some(index) = self
                .documents
                .iter()
                .position(|open| open.document.path == path)
            {
                existing.push(index);
                continue;
            }
            accepted.push(path);
        }

        if !rejected.is_empty() {
            let names = rejected
                .iter()
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy())
                .collect::<Vec<_>>()
                .join(", ");
            self.set_status(
                StatusTone::Warning,
                format!("Suri cannot open {names}. PDF, images, and CBZ are supported."),
            );
        }

        if accepted.is_empty() {
            if let Some(index) = existing.first().copied() {
                self.select_document(index, cx);
            }
            return;
        }

        let count = accepted.len();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    accepted
                        .into_iter()
                        .map(|path| {
                            let display = path.display().to_string();
                            Document::open(&path)
                                .map_err(|error| format!("{display}: {error}"))
                        })
                        .collect::<Vec<_>>()
                })
                .await;
            this.update(cx, |this, cx| {
                let mut failures = Vec::new();
                let mut added = Vec::new();
                for entry in result {
                    match entry {
                        Ok(document) => {
                            added.push(this.documents.len());
                            this.documents.push(OpenDocument { document });
                        }
                        Err(error) => failures.push(error),
                    }
                }
                if let Some(index) = added.first().copied().or_else(|| existing.first().copied()) {
                    this.select_document(index, cx);
                }
                if !added.is_empty() {
                    let message = if count == 1 {
                        "Document ready".to_string()
                    } else {
                        format!("{count} documents ready")
                    };
                    this.set_status(StatusTone::Success, message);
                }
                if let Some(error) = failures.first() {
                    this.set_status(StatusTone::Error, error.clone());
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_document(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.documents.len() {
            return;
        }
        let already_active = self.active == Some(index);
        if !already_active {
            self.remember_position();
        }
        self.active = Some(index);
        if already_active {
            self.preview.page = 0;
            self.preview.zoom = 1.0;
        } else {
            self.restore_position();
        }
        self.preview.image = None;
        self.preview.error = None;
        self.preview.reset_pan();
        self.rebuild_settings();
        self.request_preview(cx);
        self.request_thumbnails(cx);
        cx.notify();
    }

    /// Remembers the outgoing document's page and zoom.
    fn remember_position(&mut self) {
        if let Some(id) = self.active_document_id() {
            self.positions
                .insert(id, (self.preview.page, self.preview.zoom));
        }
    }

    /// Restores the incoming document's last page and zoom.
    fn restore_position(&mut self) {
        let (page, zoom) = self
            .active_document_id()
            .and_then(|id| self.positions.get(&id).copied())
            .unwrap_or((0, 1.0));
        self.preview.page = page;
        self.preview.zoom = zoom;
    }

    fn preview_cache_hit(&mut self, key: (u64, usize)) -> Option<Arc<RenderImage>> {
        let entry = self.preview_cache.get_mut(&key)?;
        self.cache_clock += 1;
        entry.last_used = self.cache_clock;
        Some(entry.image.clone())
    }

    fn preview_cache_store(&mut self, key: (u64, usize), image: Arc<RenderImage>) {
        self.cache_clock += 1;
        let entry = CachedImage::new(image, self.cache_clock);
        self.preview_cache.insert(key, entry);
        evict_lru(
            &mut self.preview_cache,
            PREVIEW_CACHE_LIMIT_BYTES,
            key,
        );
    }

    fn thumbnail_cache_hit(&mut self, key: (u64, usize)) -> bool {
        let Some(entry) = self.thumbnails.get_mut(&key) else {
            return false;
        };
        self.cache_clock += 1;
        entry.last_used = self.cache_clock;
        true
    }

    fn thumbnail_cache_store(&mut self, key: (u64, usize), image: Arc<RenderImage>) {
        self.cache_clock += 1;
        let entry = CachedImage::new(image, self.cache_clock);
        self.thumbnails.insert(key, entry);
        evict_lru(
            &mut self.thumbnails,
            THUMBNAIL_CACHE_LIMIT_BYTES,
            key,
        );
    }

    fn remove_document(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.documents.len() {
            return;
        }
        let removed_id = self.documents[index].document.id;
        let active_id = self.active_document_id();
        if let Some(active_id) = active_id {
            if active_id != removed_id {
                self.positions
                    .insert(active_id, (self.preview.page, self.preview.zoom));
            }
        }
        self.documents.remove(index);
        self.positions.remove(&removed_id);
        self.thumbnails
            .retain(|(document_id, _), _| *document_id != removed_id);
        self.preview_cache
            .retain(|(document_id, _), _| *document_id != removed_id);

        if self.documents.is_empty() {
            self.active = None;
            self.settings = None;
            self.preview.image = None;
            self.preview.error = None;
            self.set_status(StatusTone::Info, "The print queue is empty.");
        } else {
            let next = active_id
                .and_then(|id| {
                    self.documents
                        .iter()
                        .position(|open| open.document.id == id)
                })
                .unwrap_or_else(|| index.min(self.documents.len() - 1));
            // select_document would remember the removed document's page under a shifted index.
            self.active = None;
            self.select_document(next, cx);
        }
        cx.notify();
    }

    fn set_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let Some(document) = self.active_document() else {
            return;
        };
        if page >= document.page_count() {
            return;
        }
        if self.preview.page == page && self.preview.image.is_some() {
            return;
        }
        self.preview.page = page;
        self.preview.reset_pan();
        self.request_preview(cx);
        self.request_thumbnails(cx);
        cx.notify();
    }

    fn request_preview(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.active_document().cloned() else {
            self.preview.image = None;
            return;
        };
        let page = self.preview.page.min(document.page_count().saturating_sub(1));
        let key = (document.id, page);
        self.preview.generation += 1;
        let generation = self.preview.generation;
        self.preview.error = None;

        if let Some(image) = self.preview_cache_hit(key) {
            self.preview.image = Some(image);
            self.preview.loading = false;
            return;
        }

        self.preview.loading = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { render::render_page(&document, page, 1200) })
                .await;
            this.update(cx, |this, cx| {
                if this.preview.generation != generation {
                    return;
                }
                match result {
                    Ok(image) => {
                        let image = render_image(image);
                        this.preview.image = Some(image.clone());
                        this.preview.loading = false;
                        this.preview_cache_store(key, image);
                    }
                    Err(error) => {
                        this.preview.loading = false;
                        this.preview.error = Some(format!("{error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn request_thumbnails(&mut self, cx: &mut Context<Self>) {
        let Some(document) = self.active_document().cloned() else {
            return;
        };
        let count = document.page_count();
        let current = self.preview.page.min(count.saturating_sub(1));
        let start = current.saturating_sub(8);
        let end = (current + 12).min(count);
        let pages = (start..end)
            .filter(|page| !self.thumbnail_cache_hit((document.id, *page)))
            .collect::<Vec<_>>();
        if pages.is_empty() {
            return;
        }
        self.thumbnail_generation += 1;
        let generation = self.thumbnail_generation;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    render::render_pages(&document, &pages, 132)
                })
                .await;
            this.update(cx, |this, cx| {
                if this.thumbnail_generation != generation {
                    return;
                }
                if let Ok(rendered) = result {
                    let document_id = this.active_document_id();
                    if let Some(document_id) = document_id {
                        for (page, image) in rendered {
                            let image = render_image(image);
                            this.thumbnail_cache_store((document_id, page), image);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let image = item.as_ref().and_then(|item| {
            item.entries().iter().find_map(|entry| match entry {
                ClipboardEntry::Image(image) => Some(image.clone()),
                ClipboardEntry::String(_) => None,
            })
        });
        let mut paths = item
            .as_ref()
            .and_then(ClipboardItem::text)
            .map(|text| paths_from_text(&text))
            .unwrap_or_default();

        if let Some(image) = image {
            match save_clipboard_image(&image) {
                Ok(path) => self.add_paths(vec![path], cx),
                Err(error) => {
                    self.set_status(
                        StatusTone::Error,
                        format!("Could not paste the image: {error}"),
                    );
                    cx.notify();
                }
            }
            return;
        }

        if paths.is_empty() {
            paths = clipboard_paths();
        }

        if paths.is_empty() {
            let message = if item.is_some() {
                "The clipboard has no image or supported file path."
            } else {
                "The clipboard is empty."
            };
            self.set_status(StatusTone::Warning, message);
            cx.notify();
            return;
        }
        self.add_paths(paths, cx);
    }

    fn print(&mut self, cx: &mut Context<Self>) {
        if self.printing {
            return;
        }
        let Some(document) = self.active_document().cloned() else {
            self.set_status(StatusTone::Warning, "Open a document before printing.");
            cx.notify();
            return;
        };
        let Some(settings) = self.settings.clone() else {
            self.set_status(StatusTone::Warning, "Choose a printer before printing.");
            cx.notify();
            return;
        };
        if settings.printer.is_empty() {
            self.set_status(StatusTone::Warning, "Choose a printer before printing.");
            cx.notify();
            return;
        }

        self.printing = true;
        self.set_status(
            StatusTone::Info,
            if document.is_raster() {
                "Preparing pages for print…".to_string()
            } else {
                "Sending document to CUPS…".to_string()
            },
        );
        let capabilities = self.capabilities.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    let printable = prepare_printable(
                        &document,
                        &PrintableOptions {
                            media: settings.media.clone(),
                            grayscale: settings.color.grayscale(),
                            quality: settings.quality,
                        },
                    )?;
                    let job = print::submit_job(
                        &settings,
                        &capabilities,
                        &document,
                        &printable,
                    );
                    if printable != document.path {
                        let _ = fs::remove_file(&printable);
                    }
                    job
                })
                .await;
            this.update(cx, |this, cx| {
                this.printing = false;
                match result {
                    Ok(job) => {
                        this.set_status(
                            StatusTone::Success,
                            format!(
                                "Sent “{}” to {} · job #{job}",
                                this.active_document()
                                    .map(|document| document.title.as_str())
                                    .unwrap_or("document"),
                                this.selected_printer()
                                    .map(|printer| printer.display_name())
                                    .unwrap_or("printer")
                            ),
                        );
                        this.refresh_jobs(cx);
                        this.refresh_printers(cx);
                    }
                    Err(error) => {
                        this.set_status(
                            StatusTone::Error,
                            format!("Printing failed: {error}"),
                        );
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn run_diagnostics(&mut self, cx: &mut Context<Self>) {
        self.diagnostics_loading = true;
        let printer = self.selected_printer().map(|printer| printer.name.clone());
        cx.spawn(async move |this, cx| {
            let report = cx
                .background_spawn(async move { diagnostics::run(printer.as_deref()) })
                .await;
            this.update(cx, |this, cx| {
                this.diagnostics = Some(report);
                this.diagnostics_loading = false;
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn load_scan_devices(&mut self, cx: &mut Context<Self>) {
        if self.scan.loading_devices {
            return;
        }
        self.scan.loading_devices = true;
        self.scan.error = None;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async { scan::list_devices() }).await;
            this.update(cx, |this, cx| {
                this.scan.loading_devices = false;
                match result {
                    Ok(devices) => {
                        this.scan.devices = devices;
                        let preferred = this
                            .config
                            .scan_device
                            .as_ref()
                            .and_then(|name| {
                                this.scan
                                    .devices
                                    .iter()
                                    .position(|device| device.name == *name)
                            })
                            .unwrap_or(0);
                        this.scan.selected = preferred;
                        if let Some(device) = this.scan.devices.get(preferred) {
                            let name = device.name.clone();
                            this.load_scan_capabilities(name, cx);
                        } else {
                            this.scan.error =
                                Some("No scanner was detected by SANE.".to_string());
                        }
                    }
                    Err(error) => {
                        this.scan.error = Some(format!("SANE: {error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn load_scan_capabilities(&mut self, device: String, cx: &mut Context<Self>) {
        self.scan.loading_capabilities = true;
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { scan::capabilities(&device) })
                .await;
            this.update(cx, |this, cx| {
                this.scan.loading_capabilities = false;
                match result {
                    Ok(capabilities) => {
                        this.scan.mode = capabilities.default_mode;
                        this.scan.resolution = capabilities.default_resolution;
                        this.scan.source = capabilities.default_source.clone();
                        this.scan.capabilities = capabilities;
                    }
                    Err(error) => {
                        this.scan.error = Some(format!("{error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn select_scan_device(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.scan.devices.len() {
            return;
        }
        self.scan.selected = index;
        self.scan.result = None;
        self.scan.preview = None;
        if let Some(device) = self.scan.devices.get(index) {
            let name = device.name.clone();
            self.config.scan_device = Some(name.clone());
            self.save_config();
            self.load_scan_capabilities(name, cx);
        }
        cx.notify();
    }

    fn start_scan(&mut self, cx: &mut Context<Self>) {
        if self.scan.busy {
            return;
        }
        let Some(device) = self.scan.devices.get(self.scan.selected) else {
            self.scan.error = Some("Choose a scanner first.".to_string());
            cx.notify();
            return;
        };
        let request = ScanRequest {
            device: device.name.clone(),
            mode: self.scan.mode,
            resolution: self.scan.resolution,
            source: self.scan.source.clone(),
        };
        self.scan.busy = true;
        self.scan.error = None;
        self.scan.result = None;
        self.scan.preview = None;
        self.scan.generation += 1;
        let generation = self.scan.generation;
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { scan::scan(&request) }).await;
            this.update(cx, |this, cx| {
                if this.scan.generation != generation {
                    return;
                }
                this.scan.busy = false;
                match result {
                    Ok(scan) => {
                        this.scan.preview = Some(render_image(BgraImage {
                            width: scan.width,
                            height: scan.height,
                            pixels: rgba_to_bgra(&scan.pixels),
                        }));
                        this.scan.result = Some(scan);
                    }
                    Err(error) => {
                        this.scan.error = Some(format!("{error}"));
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn add_scan_to_queue(&mut self, cx: &mut Context<Self>) {
        let Some(result) = self.scan.result.clone() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let saved = cx
                .background_spawn(async move { save_scan(&result) })
                .await;
            this.update(cx, |this, cx| match saved {
                Ok(path) => {
                    this.overlay = Overlay::None;
                    this.add_paths(vec![path], cx);
                }
                Err(error) => {
                    this.scan.error = Some(format!("Could not save the scan: {error}"));
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn select_theme(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.themes.len() {
            return;
        }
        self.theme_index = index;
        self.config.theme = Some(self.themes[index].name.clone());
        self.save_config();
        self.overlay = Overlay::None;
        self.set_status(
            StatusTone::Success,
            format!("Theme set to {}", self.themes[index].name),
        );
        cx.notify();
    }

    fn close_overlay(&mut self, cx: &mut Context<Self>) {
        self.overlay = Overlay::None;
        cx.notify();
    }

    fn refresh_printer_status(&mut self, cx: &mut Context<Self>) {
        self.refresh_printers(cx);
        self.refresh_jobs(cx);
        cx.notify();
    }

    fn select_printer(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.printers.len() || index == self.selected_printer {
            return;
        }
        self.selected_printer = index;
        let name = self.printers[index].name.clone();
        self.config.printer = Some(name.clone());
        self.save_config();
        self.rebuild_settings();
        self.load_capabilities(name, cx);
        self.refresh_jobs(cx);
        cx.notify();
    }

    fn nudge_copies(&mut self, delta: i32) {
        if let Some(settings) = self.settings.as_mut() {
            settings.copies = (settings.copies as i32 + delta).clamp(1, 999) as u32;
        }
    }

    fn nudge_page_from(&mut self, delta: i32) {
        let max = self
            .settings
            .as_ref()
            .map(|settings| settings.page_to.max(1))
            .unwrap_or(1);
        if let Some(settings) = self.settings.as_mut() {
            settings.page_from = (settings.page_from as i32 + delta).clamp(1, max as i32) as usize;
        }
    }

    fn nudge_page_to(&mut self, delta: i32) {
        let max = self
            .settings
            .as_ref()
            .map(|settings| settings.page_to.max(1))
            .unwrap_or(1);
        if let Some(settings) = self.settings.as_mut() {
            settings.page_to = (settings.page_to as i32 + delta).clamp(1, max as i32) as usize;
        }
    }

    fn set_page_selection(&mut self, pages: PageSelection, cx: &mut Context<Self>) {
        let count = self
            .active_document()
            .map(|document| document.page_count())
            .unwrap_or(1);
        if let Some(settings) = self.settings.as_mut() {
            settings.pages = pages;
            if pages == PageSelection::Range {
                settings.page_from = 1;
                settings.page_to = count;
            }
        }
        cx.notify();
    }

    fn set_color_mode(&mut self, color: ColorMode, cx: &mut Context<Self>) {
        if let Some(settings) = self.settings.as_mut() {
            settings.color = color;
        }
        cx.notify();
    }

    fn open_picker(&mut self, target: PickerTarget, cx: &mut Context<Self>) {
        let Some(settings) = self.settings.as_ref() else {
            return;
        };
        let (title, options) = match &target {
            PickerTarget::Media => (
                "Paper size".to_string(),
                self.capabilities
                    .media
                    .iter()
                    .map(|media| PickerOption {
                        value: media.id.clone(),
                        label: media.label_with_size(),
                        selected: media.id == settings.media.id,
                    })
                    .collect(),
            ),
            PickerTarget::MediaType => (
                "Media type".to_string(),
                picker_options(
                    &self.capabilities.media_types,
                    settings.media_type.as_deref(),
                ),
            ),
            PickerTarget::InputSlot => (
                "Paper source".to_string(),
                picker_options(
                    &self.capabilities.input_slots,
                    settings.input_slot.as_deref(),
                ),
            ),
            PickerTarget::Resolution => (
                "Print resolution".to_string(),
                picker_options(&self.capabilities.resolutions, settings.resolution.as_deref()),
            ),
            PickerTarget::ColorModel => (
                "Color model".to_string(),
                picker_options(&self.capabilities.color_models, settings.color_model.as_deref()),
            ),
            PickerTarget::Driver(keyword) => {
                let option = self
                    .capabilities
                    .driver_options
                    .iter()
                    .find(|option| option.keyword == *keyword)
                    .or_else(|| self.capabilities.ppd.option(keyword));
                let selected = settings
                    .driver
                    .get(keyword)
                    .filter(|value| !value.is_empty())
                    .map(String::as_str)
                    .or_else(|| option.map(|option| option.default.as_str()));
                let options = option
                    .map(|option| {
                        option
                            .choices
                            .iter()
                            .map(|choice| PickerOption {
                                value: choice.keyword.clone(),
                                label: choice.label.clone(),
                                selected: selected == Some(choice.keyword.as_str()),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    option
                        .map(|option| option.label.clone())
                        .unwrap_or_else(|| keyword.clone()),
                    options,
                )
            }
        };
        self.overlay = Overlay::Picker(Picker {
            title,
            options,
            target,
        });
        cx.notify();
    }

    fn choose_picker(&mut self, value: String, cx: &mut Context<Self>) {
        let target = match std::mem::replace(&mut self.overlay, Overlay::None) {
            Overlay::Picker(picker) => picker.target,
            other => {
                self.overlay = other;
                return;
            }
        };
        let Some(settings) = self.settings.as_mut() else {
            return;
        };
        match target {
            PickerTarget::Media => {
                if let Some(media) = self
                    .capabilities
                    .media
                    .iter()
                    .find(|media| media.id == value)
                    .cloned()
                {
                    settings.media = media;
                }
            }
            PickerTarget::MediaType => {
                settings.media_type = (!value.is_empty()).then_some(value);
            }
            PickerTarget::InputSlot => {
                settings.input_slot = (!value.is_empty()).then_some(value);
            }
            PickerTarget::Resolution => {
                settings.resolution = (!value.is_empty()).then_some(value);
            }
            PickerTarget::ColorModel => {
                settings.color_model = (!value.is_empty()).then_some(value);
            }
            PickerTarget::Driver(keyword) => {
                settings.driver.insert(keyword, value);
            }
        }
        cx.notify();
    }

    fn handle_action(
        &mut self,
        action: Action,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match action {
            Action::SelectPrinter(index) => self.select_printer(index, cx),
            Action::RefreshPrinter => self.refresh_printer_status(cx),
            Action::SelectDocument(index) => self.select_document(index, cx),
            Action::RemoveDocument(index) => self.remove_document(index, cx),
            Action::SelectPage(page) => self.set_page(page, cx),
            Action::SetPages(selection) => self.set_page_selection(selection, cx),
            Action::NudgeCopies(delta) => {
                self.nudge_copies(delta);
                cx.notify();
            }
            Action::SetCopies(copies) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.copies = copies.clamp(1, 999);
                }
                cx.notify();
            }
            Action::NudgePageFrom(delta) => {
                self.nudge_page_from(delta);
                cx.notify();
            }
            Action::NudgePageTo(delta) => {
                self.nudge_page_to(delta);
                cx.notify();
            }
            Action::SetOrientation(orientation) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.orientation = orientation;
                }
                cx.notify();
            }
            Action::SetDuplex(duplex) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.duplex = duplex;
                }
                cx.notify();
            }
            Action::SetNUp(nup) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.nup = nup;
                }
                cx.notify();
            }
            Action::SetColor(color) => self.set_color_mode(color, cx),
            Action::SetQuality(quality) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.quality = quality;
                }
                cx.notify();
            }
            Action::SetScale(scale) => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.scale = scale;
                }
                cx.notify();
            }
            Action::ToggleReverse => {
                if let Some(settings) = self.settings.as_mut() {
                    settings.reverse = !settings.reverse;
                }
                cx.notify();
            }
            Action::OpenPicker(target) => self.open_picker(target, cx),
            Action::ChoosePicker(value) => self.choose_picker(value, cx),
            Action::SelectTheme(index) => self.select_theme(index, cx),
            Action::ShowThemes => {
                self.overlay = Overlay::Themes;
                cx.notify();
            }
            Action::ShowDiagnostics => {
                self.overlay = Overlay::Diagnostics;
                self.run_diagnostics(cx);
            }
            Action::ShowScan => {
                self.overlay = Overlay::Scan;
                if self.scan.devices.is_empty() {
                    self.load_scan_devices(cx);
                }
                cx.notify();
            }
            Action::SelectScanDevice(index) => self.select_scan_device(index, cx),
            Action::RefreshScanners => self.load_scan_devices(cx),
            Action::SetScanMode(mode) => {
                self.scan.mode = mode;
                cx.notify();
            }
            Action::SetScanResolution(resolution) => {
                self.scan.resolution = resolution;
                cx.notify();
            }
            Action::SetScanSource(source) => {
                self.scan.source = source;
                cx.notify();
            }
            Action::StartScan => self.start_scan(cx),
            Action::AddScan => self.add_scan_to_queue(cx),
            Action::RefreshDiagnostics => self.run_diagnostics(cx),
            Action::CopyDiagnostics => {
                if let Some(report) = &self.diagnostics {
                    cx.write_to_clipboard(ClipboardItem::new_string(report.text.clone()));
                    self.set_status(StatusTone::Success, "Diagnostics copied to the clipboard.");
                    cx.notify();
                }
            }
            Action::ZoomIn => {
                self.preview.zoom = (self.preview.zoom * 1.25).min(5.0);
                cx.notify();
            }
            Action::ZoomOut => {
                self.preview.zoom = (self.preview.zoom / 1.25).max(0.2);
                cx.notify();
            }
            Action::ZoomReset => {
                self.preview.zoom = 1.0;
                cx.notify();
            }
            Action::CloseOverlay => self.close_overlay(cx),
            Action::Paste => self.paste(cx),
            Action::OpenFiles => {
                let receiver = cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: true,
                    prompt: Some("Open documents".into()),
                });
                cx.spawn(async move |this, cx| {
                    if let Ok(Ok(Some(paths))) = receiver.await {
                        this.update(cx, |this, cx| this.add_paths(paths, cx)).ok();
                    }
                })
                .detach();
            }
            Action::Print => self.print(cx),
            Action::Quit => cx.quit(),
        }
    }
}

#[derive(Clone)]
pub enum Action {
    SelectPrinter(usize),
    RefreshPrinter,
    SelectDocument(usize),
    RemoveDocument(usize),
    SelectPage(usize),
    SetPages(PageSelection),
    NudgeCopies(i32),
    SetCopies(u32),
    NudgePageFrom(i32),
    NudgePageTo(i32),
    SetOrientation(Orientation),
    SetDuplex(Duplex),
    SetNUp(NUp),
    SetColor(ColorMode),
    SetQuality(PrintQuality),
    SetScale(Scale),
    ToggleReverse,
    OpenPicker(PickerTarget),
    ChoosePicker(String),
    SelectTheme(usize),
    ShowThemes,
    ShowDiagnostics,
    ShowScan,
    SelectScanDevice(usize),
    RefreshScanners,
    SetScanMode(ScanMode),
    SetScanResolution(u32),
    SetScanSource(Option<String>),
    StartScan,
    AddScan,
    RefreshDiagnostics,
    CopyDiagnostics,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    CloseOverlay,
    Paste,
    OpenFiles,
    Print,
    Quit,
}

fn picker_options(
    choices: &[crate::print::ppd::PpdChoice],
    selected: Option<&str>,
) -> Vec<PickerOption> {
    let mut options = vec![PickerOption {
        value: String::new(),
        label: "Printer default".to_string(),
        selected: selected.is_none() || selected == Some(""),
    }];
    options.extend(choices.iter().map(|choice| PickerOption {
        value: choice.keyword.clone(),
        label: choice.label.clone(),
        selected: selected == Some(choice.keyword.as_str()),
    }));
    options
}

impl Suri {
    pub fn drop_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        self.add_paths(paths, cx);
    }
}

impl Focusable for Suri {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Suri {
    pub fn action(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.handle_action(action, window, cx);
    }
}

fn render_image(image: BgraImage) -> Arc<RenderImage> {
    let buffer = image::RgbaImage::from_raw(image.width, image.height, image.pixels)
        .unwrap_or_else(|| image::RgbaImage::new(1, 1));
    let frame = image::Frame::new(buffer);
    Arc::new(RenderImage::new(vec![frame]))
}

impl CachedImage {
    fn new(image: Arc<RenderImage>, last_used: u64) -> Self {
        let size = image.size(0);
        let bytes = i64::from(size.width.0).max(0) as u64
            * i64::from(size.height.0).max(0) as u64
            * 4;
        Self {
            image,
            bytes,
            last_used,
        }
    }
}

/// Evicts least-recently-used entries until the cache fits in `limit` bytes, never evicting `keep`.
fn evict_lru<K>(entries: &mut HashMap<K, CachedImage>, limit: u64, keep: K)
where
    K: Copy + Eq + std::hash::Hash,
{
    let mut total: u64 = entries.values().map(|entry| entry.bytes).sum();
    while total > limit {
        let Some(oldest) = entries
            .iter()
            .filter(|(key, _)| **key != keep)
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| *key)
        else {
            break;
        };
        let Some(entry) = entries.remove(&oldest) else {
            break;
        };
        total = total.saturating_sub(entry.bytes);
    }
}

fn rgba_to_bgra(pixels: &[u8]) -> Vec<u8> {
    let mut pixels = pixels.to_vec();
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    pixels
}

fn paths_from_text(text: &str) -> Vec<PathBuf> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .filter_map(|line| {
            let path = if line.starts_with("file://") {
                glib::filename_from_uri(line)
                    .ok()
                    .map(|(path, _)| path)
            } else {
                Some(PathBuf::from(line))
            }?;
            path.exists().then_some(path)
        })
        .collect()
}

fn clipboard_paths() -> Vec<PathBuf> {
    const REQUESTS: [MimeType<'static>; 3] = [
        MimeType::Specific("text/uri-list"),
        MimeType::Text,
        MimeType::Specific("UTF8_STRING"),
    ];
    for request in REQUESTS {
        let Ok((mut pipe, _)) =
            get_contents(ClipboardType::Regular, Seat::Unspecified, request)
        else {
            continue;
        };
        let mut bytes = Vec::new();
        if pipe.read_to_end(&mut bytes).is_err() {
            continue;
        }
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        let paths = paths_from_text(&text);
        if !paths.is_empty() {
            return paths;
        }
    }
    Vec::new()
}

fn save_clipboard_image(image: &Image) -> anyhow::Result<PathBuf> {
    let decoded = image::load_from_memory(image.bytes())?;
    let directory = theme::cache_root().join("clipboard");
    fs::create_dir_all(&directory)?;
    let path = directory.join(format!("clipboard-{}-{}.png", std::process::id(), timestamp()));
    decoded.save(&path)?;
    Ok(path)
}

fn save_scan(scan: &ScanResult) -> anyhow::Result<PathBuf> {
    let buffer = image::RgbaImage::from_raw(scan.width, scan.height, scan.pixels.clone())
        .ok_or_else(|| anyhow::anyhow!("The scan has invalid dimensions"))?;
    let directory = theme::cache_root().join("scans");
    fs::create_dir_all(&directory)?;
    let path = directory.join(format!("scan-{}-{}.png", std::process::id(), timestamp()));
    buffer.save(&path)?;
    Ok(path)
}

fn timestamp() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default()
}
