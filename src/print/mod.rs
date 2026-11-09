pub mod cups;
pub mod ipp;
pub mod ppd;

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, anyhow, bail};

use crate::document::Document;
use crate::document::printable::PrintQuality;
use crate::media::{MediaChoice, builtin_media};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrinterState {
    Idle,
    Processing,
    Stopped,
    Unknown,
}

impl PrinterState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "Ready",
            Self::Processing => "Printing",
            Self::Stopped => "Stopped",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Printer {
    pub name: String,
    pub info: String,
    pub location: String,
    pub make_model: String,
    pub device_uri: String,
    pub is_default: bool,
    pub accepting: bool,
    pub state: PrinterState,
    pub reasons: Vec<String>,
}

impl Printer {
    pub fn display_name(&self) -> &str {
        if self.info.is_empty() {
            &self.name
        } else {
            &self.info
        }
    }

    pub fn connection(&self) -> &str {
        if self.device_uri.is_empty() {
            "CUPS queue"
        } else {
            &self.device_uri
        }
    }

    pub fn status_detail(&self) -> String {
        if !self.accepting {
            return "The queue is not accepting new jobs.".to_string();
        }
        if self.reasons.is_empty() {
            return self.state.label().to_string();
        }
        self.reasons
            .iter()
            .take(3)
            .map(|reason| humanize_reason(reason))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

#[derive(Clone, Debug)]
pub struct Job {
    pub id: i32,
    pub printer: String,
    pub title: String,
    pub state: String,
    pub size_kb: u32,
}

#[derive(Clone, Debug)]
pub struct Supply {
    pub name: String,
    pub level: i32,
    pub color: u32,
    pub kind: String,
}

impl Supply {
    pub fn percent(&self) -> Option<u8> {
        if self.level < 0 {
            None
        } else {
            Some(self.level.clamp(0, 100) as u8)
        }
    }
}

#[derive(Clone, Debug)]
pub struct PrinterCapabilities {
    pub ppd: ppd::PpdProfile,
    pub ipp: Option<ipp::IppInfo>,
    pub media: Vec<MediaChoice>,
    pub media_types: Vec<ppd::PpdChoice>,
    pub input_slots: Vec<ppd::PpdChoice>,
    pub resolutions: Vec<ppd::PpdChoice>,
    pub color_models: Vec<ppd::PpdChoice>,
    pub duplex_choices: Vec<ppd::PpdChoice>,
    pub driver_options: Vec<ppd::PpdOption>,
    pub supports_color: bool,
    pub supports_duplex: bool,
}

impl Default for PrinterCapabilities {
    fn default() -> Self {
        Self {
            ppd: ppd::PpdProfile::default(),
            ipp: None,
            media: builtin_media(),
            media_types: Vec::new(),
            input_slots: Vec::new(),
            resolutions: Vec::new(),
            color_models: Vec::new(),
            duplex_choices: Vec::new(),
            driver_options: Vec::new(),
            supports_color: true,
            supports_duplex: true,
        }
    }
}

impl PrinterCapabilities {
    pub fn load(printer: &str) -> Result<Self> {
        let mut capabilities = Self::default();
        let mut problems = Vec::new();

        match cups::read_ppd(printer) {
            Ok(source) => {
                capabilities.ppd = ppd::parse(&source);
                if !capabilities.ppd.page_sizes.is_empty() {
                    capabilities.media = capabilities.ppd.page_sizes.clone();
                }
                capabilities.media_types = capabilities.ppd.options_named("MediaType");
                capabilities.input_slots = capabilities.ppd.options_named("InputSlot");
                capabilities.resolutions = capabilities.ppd.options_named("Resolution");
                capabilities.color_models = capabilities.ppd.options_named("ColorModel");
                capabilities.duplex_choices = capabilities.ppd.options_named("Duplex");
                capabilities.driver_options = capabilities
                    .ppd
                    .driver_options()
                    .into_iter()
                    .cloned()
                    .collect();
            }
            Err(error) => problems.push(format!("PPD unavailable: {error}")),
        }

        match ipp::query(printer) {
            Ok(info) => {
                if !info.sides.is_empty() {
                    capabilities.supports_duplex =
                        info.sides.iter().any(|side| side.starts_with("two-sided"));
                }
                if !info.color_modes.is_empty() {
                    capabilities.supports_color =
                        info.color_modes.iter().any(|mode| mode == "color");
                }
                if capabilities.media.is_empty() && !info.media.is_empty() {
                    capabilities.media = info
                        .media
                        .iter()
                        .map(|id| {
                            crate::media::media_for_id(id).unwrap_or_else(|| MediaChoice {
                                id: id.clone(),
                                label: id.clone(),
                                width_pt: 595.0,
                                height_pt: 842.0,
                            })
                        })
                        .collect();
                }
                capabilities.ipp = Some(info);
            }
            Err(error) => problems.push(format!("IPP query unavailable: {error}")),
        }

        if !capabilities.color_models.is_empty() {
            capabilities.supports_color = capabilities.color_models.iter().any(|choice| {
                let keyword = choice.keyword.to_ascii_lowercase();
                keyword.contains("rgb")
                    || keyword.contains("color")
                    || keyword.contains("cmyk")
                    || (!keyword.contains("gray") && !keyword.contains("grey"))
            });
        }
        if !capabilities.duplex_choices.is_empty() {
            capabilities.supports_duplex = capabilities.duplex_choices.iter().any(|choice| {
                let keyword = choice.keyword.to_ascii_lowercase();
                keyword != "none" && keyword != "off" && !keyword.is_empty()
            });
        }
        if !problems.is_empty() {
            log::debug!("capability probe for {printer}: {}", problems.join("; "));
        }

        Ok(capabilities)
    }

    pub fn default_media(&self) -> MediaChoice {
        let default = self.ppd.default_value("PageSize");
        if let Some(default) = default {
            if let Some(media) = self.media.iter().find(|media| media.id == default) {
                return media.clone();
            }
        }
        self.media
            .iter()
            .find(|media| media.id == "iso_a4")
            .or_else(|| self.media.first())
            .cloned()
            .unwrap_or_else(|| builtin_media()[0].clone())
    }

    pub fn default_choice(&self, keyword: &str) -> Option<String> {
        self.ppd.default_value(keyword)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageSelection {
    All,
    Range,
    Odd,
    Even,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duplex {
    Off,
    LongEdge,
    ShortEdge,
}

impl Duplex {
    pub fn sides(self) -> &'static str {
        match self {
            Self::Off => "one-sided",
            Self::LongEdge => "two-sided-long-edge",
            Self::ShortEdge => "two-sided-short-edge",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NUp {
    One,
    Two,
    Four,
    Six,
    Nine,
    Sixteen,
}

impl NUp {
    pub const ALL: [Self; 6] = [
        Self::One,
        Self::Two,
        Self::Four,
        Self::Six,
        Self::Nine,
        Self::Sixteen,
    ];

    pub fn value(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Four => 4,
            Self::Six => 6,
            Self::Nine => 9,
            Self::Sixteen => 16,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::One => "1",
            Self::Two => "2",
            Self::Four => "4",
            Self::Six => "6",
            Self::Nine => "9",
            Self::Sixteen => "16",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    Fit,
    Fill,
    Actual,
}

impl Scale {
    pub fn cups_value(self) -> &'static str {
        match self {
            Self::Fit => "fit",
            Self::Fill => "fill",
            Self::Actual => "none",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMode {
    Auto,
    Color,
    Grayscale,
}

impl ColorMode {
    pub fn grayscale(self) -> bool {
        self == Self::Grayscale
    }
}

#[derive(Clone, Debug)]
pub struct PrintSettings {
    pub printer: String,
    pub copies: u32,
    pub pages: PageSelection,
    pub page_from: usize,
    pub page_to: usize,
    pub media: MediaChoice,
    pub orientation: Orientation,
    pub duplex: Duplex,
    pub nup: NUp,
    pub reverse: bool,
    pub scale: Scale,
    pub quality: PrintQuality,
    pub color: ColorMode,
    pub color_model: Option<String>,
    pub media_type: Option<String>,
    pub input_slot: Option<String>,
    pub resolution: Option<String>,
    pub driver: BTreeMap<String, String>,
}

impl PrintSettings {
    pub fn default_for(
        printer: &str,
        document: &Document,
        capabilities: &PrinterCapabilities,
    ) -> Self {
        let mut driver = BTreeMap::new();
        for option in &capabilities.driver_options {
            if !option.default.is_empty() {
                driver.insert(option.keyword.clone(), option.default.clone());
            }
        }

        Self {
            printer: printer.to_string(),
            copies: 1,
            pages: PageSelection::All,
            page_from: 1,
            page_to: document.page_count(),
            media: capabilities.default_media(),
            orientation: Orientation::Portrait,
            duplex: Duplex::Off,
            nup: NUp::One,
            reverse: false,
            scale: Scale::Fit,
            quality: PrintQuality::Normal,
            color: ColorMode::Auto,
            color_model: None,
            media_type: capabilities.default_choice("MediaType"),
            input_slot: capabilities.default_choice("InputSlot"),
            resolution: capabilities.default_choice("Resolution"),
            driver,
        }
    }

    pub fn orientation_value(&self) -> &'static str {
        match self.orientation {
            Orientation::Portrait => "3",
            Orientation::Landscape => "4",
        }
    }
}

pub fn build_options(
    settings: &PrintSettings,
    capabilities: &PrinterCapabilities,
    raster: bool,
) -> Vec<(String, String)> {
    let mut options: Vec<(String, String)> = Vec::new();

    push_option(&mut options, "copies", settings.copies.max(1));
    push_option(&mut options, "media", &settings.media.id);
    push_option(&mut options, "sides", settings.duplex.sides());
    if capabilities.ppd.quality_option().is_none() {
        push_option(&mut options, "print-quality", quality_value(settings.quality));
    }
    push_option(&mut options, "job-sheets", "none");

    match settings.pages {
        PageSelection::All => {}
        PageSelection::Odd => push_option(&mut options, "page-set", "odd"),
        PageSelection::Even => push_option(&mut options, "page-set", "even"),
        PageSelection::Range => {
            let from = settings.page_from.min(settings.page_to).max(1);
            let to = settings.page_to.max(settings.page_from).max(1);
            if from == to {
                push_option(&mut options, "page-ranges", from);
            } else {
                push_option(&mut options, "page-ranges", format!("{from}-{to}"));
            }
        }
    }

    if settings.nup.value() > 1 {
        push_option(&mut options, "number-up", settings.nup.value());
        push_option(&mut options, "number-up-layout", "lrtb");
    }
    if settings.reverse {
        push_option(&mut options, "outputorder", "reverse");
    }
    if !raster {
        push_option(&mut options, "orientation-requested", settings.orientation_value());
        push_option(&mut options, "print-scaling", settings.scale.cups_value());
    }
    match settings.color {
        ColorMode::Auto => {}
        ColorMode::Color => push_option(&mut options, "print-color-mode", "color"),
        ColorMode::Grayscale => push_option(&mut options, "print-color-mode", "monochrome"),
    }

    if let Some(media_type) = &settings.media_type {
        if !media_type.is_empty() {
            push_option(&mut options, "media-type", media_type);
            push_option(&mut options, "MediaType", media_type);
        }
    }
    if let Some(input_slot) = &settings.input_slot {
        if !input_slot.is_empty() {
            push_option(&mut options, "InputSlot", input_slot);
            push_option(&mut options, "media-source", input_slot);
        }
    }
    if let Some(resolution) = &settings.resolution {
        if !resolution.is_empty() {
            push_option(&mut options, "Resolution", resolution);
        }
    }

    if settings.duplex != Duplex::Off {
        let keyword = match settings.duplex {
            Duplex::LongEdge => "DuplexNoTumble",
            Duplex::ShortEdge => "DuplexTumble",
            Duplex::Off => "None",
        };
        if capabilities
            .duplex_choices
            .iter()
            .any(|choice| choice.keyword.eq_ignore_ascii_case(keyword))
        {
            push_option(&mut options, "Duplex", keyword);
        }
    } else if capabilities
        .duplex_choices
        .iter()
        .any(|choice| choice.keyword.eq_ignore_ascii_case("None"))
    {
        push_option(&mut options, "Duplex", "None");
    }

    if let Some(color_model) = settings.color_model.as_ref().filter(|value| !value.is_empty()) {
        push_option(&mut options, "ColorModel", color_model);
    } else if settings.color == ColorMode::Grayscale {
        if let Some(choice) = capabilities.color_models.iter().find(|choice| {
            let keyword = choice.keyword.to_ascii_lowercase();
            keyword.contains("gray") || keyword.contains("grey")
        }) {
            push_option(&mut options, "ColorModel", &choice.keyword);
        }
    } else if settings.color == ColorMode::Color {
        if let Some(choice) = capabilities.color_models.iter().find(|choice| {
            let keyword = choice.keyword.to_ascii_lowercase();
            keyword.contains("rgb") || keyword.contains("color") || keyword.contains("cmyk")
        }) {
            push_option(&mut options, "ColorModel", &choice.keyword);
        }
    }

    if settings.media.is_borderless() {
        if let Some(option) = capabilities.ppd.option("Borderless") {
            if let Some(choice) = option
                .choices
                .iter()
                .find(|choice| {
                    matches!(
                        choice.keyword.to_ascii_lowercase().as_str(),
                        "true" | "on" | "yes"
                    )
                })
                .or_else(|| option.choices.first())
            {
                push_option(&mut options, "Borderless", &choice.keyword);
            }
        }
    }

    for (name, value) in &settings.driver {
        if !value.is_empty() {
            push_option(&mut options, name, value);
        }
    }

    options
}

fn push_option(options: &mut Vec<(String, String)>, name: &str, value: impl ToString) {
    options.push((name.to_string(), value.to_string()));
}

fn quality_value(quality: PrintQuality) -> &'static str {
    match quality {
        PrintQuality::Draft => "3",
        PrintQuality::Normal => "4",
        PrintQuality::High => "5",
    }
}

pub fn submit_job(
    settings: &PrintSettings,
    capabilities: &PrinterCapabilities,
    document: &Document,
    printable_path: &Path,
) -> Result<i32> {
    if settings.printer.is_empty() {
        bail!("Choose a printer first");
    }
    if !printable_path.exists() {
        return Err(anyhow!("The prepared print file is missing"));
    }
    let options = build_options(settings, capabilities, document.is_raster());
    cups::submit(
        &settings.printer,
        printable_path,
        &document.title,
        &options,
    )
}

pub fn humanize_reason(reason: &str) -> String {
    let base = reason
        .strip_suffix("-report")
        .or_else(|| reason.strip_suffix("-warning"))
        .or_else(|| reason.strip_suffix("-error"))
        .unwrap_or(reason);
    match base {
        "media-empty" => "Paper tray is empty".to_string(),
        "media-low" => "Paper is running low".to_string(),
        "media-jam" => "Paper jam".to_string(),
        "media-needed" => "Load paper to continue".to_string(),
        "toner-empty" => "Toner is empty".to_string(),
        "toner-low" => "Toner is running low".to_string(),
        "marker-supply-empty" => "Ink or toner is empty".to_string(),
        "marker-supply-low" => "Ink or toner is running low".to_string(),
        "marker-waste-full" => "Waste container is full".to_string(),
        "cover-open" => "Cover is open".to_string(),
        "door-open" => "A door is open".to_string(),
        "input-tray-missing" => "Input tray is missing".to_string(),
        "output-area-full" => "Output tray is full".to_string(),
        "offline" => "Printer is offline".to_string(),
        "paused" => "Queue is paused".to_string(),
        "shutdown" => "Printer is shutting down".to_string(),
        "connecting-to-device" => "Connecting to printer".to_string(),
        "cups-waiting-for-job-completed" => "Waiting for the job to finish".to_string(),
        "none" => "Ready".to_string(),
        other => other.replace('-', " "),
    }
}
