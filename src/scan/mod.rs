use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    ptr,
    sync::Mutex,
};

use anyhow::{Context as _, Result, anyhow, bail};

const SANE_STATUS_GOOD: c_int = 0;
const SANE_STATUS_EOF: c_int = 5;
const SANE_TYPE_INT: c_int = 1;
const SANE_TYPE_FIXED: c_int = 2;
const SANE_TYPE_STRING: c_int = 3;
const SANE_ACTION_GET_VALUE: c_int = 0;
const SANE_ACTION_SET_VALUE: c_int = 1;
const SANE_CONSTRAINT_RANGE: c_int = 1;
const SANE_CONSTRAINT_WORD_LIST: c_int = 2;
const SANE_CONSTRAINT_STRING_LIST: c_int = 3;
const SANE_FRAME_GRAY: c_int = 0;
const SANE_FRAME_RGB: c_int = 1;
const SANE_FRAME_RED: c_int = 2;
const SANE_FRAME_GREEN: c_int = 3;
const SANE_FRAME_BLUE: c_int = 4;

static SANE_LOCK: Mutex<()> = Mutex::new(());

struct SilenceStdout {
    saved: c_int,
}

impl SilenceStdout {
    fn new() -> Option<Self> {
        let dev_null = CString::new("/dev/null").ok()?;
        unsafe {
            libc::fflush(ptr::null_mut());
            let saved = libc::dup(libc::STDOUT_FILENO);
            if saved < 0 {
                return None;
            }
            let sink = libc::open(dev_null.as_ptr(), libc::O_WRONLY);
            if sink < 0 {
                libc::close(saved);
                return None;
            }
            libc::dup2(sink, libc::STDOUT_FILENO);
            libc::close(sink);
            Some(Self { saved })
        }
    }
}

impl Drop for SilenceStdout {
    fn drop(&mut self) {
        unsafe {
            libc::fflush(ptr::null_mut());
            libc::dup2(self.saved, libc::STDOUT_FILENO);
            libc::close(self.saved);
        }
    }
}

#[repr(C)]
struct SaneDevice {
    name: *const c_char,
    vendor: *const c_char,
    model: *const c_char,
    kind: *const c_char,
}

#[repr(C)]
struct SaneRange {
    min: c_int,
    max: c_int,
    quant: c_int,
}

#[repr(C)]
struct SaneOptionDescriptor {
    name: *const c_char,
    title: *const c_char,
    desc: *const c_char,
    value_type: c_int,
    unit: c_int,
    size: c_int,
    cap: c_int,
    constraint_type: c_int,
    constraint: *const c_void,
}

#[repr(C)]
struct SaneParameters {
    format: c_int,
    last_frame: c_int,
    bytes_per_line: c_int,
    pixels_per_line: c_int,
    lines: c_int,
    depth: c_int,
}

#[link(name = "sane")]
unsafe extern "C" {
    fn sane_init(version_code: *mut c_int, authorize: *const c_void) -> c_int;
    fn sane_exit();
    fn sane_get_devices(device_list: *mut *const *const SaneDevice, local_only: c_int) -> c_int;
    fn sane_open(name: *const c_char, handle: *mut *mut c_void) -> c_int;
    fn sane_close(handle: *mut c_void);
    fn sane_get_option_descriptor(
        handle: *mut c_void,
        option: c_int,
    ) -> *const SaneOptionDescriptor;
    fn sane_control_option(
        handle: *mut c_void,
        option: c_int,
        action: c_int,
        value: *mut c_void,
        info: *mut c_int,
    ) -> c_int;
    fn sane_get_parameters(handle: *mut c_void, parameters: *mut SaneParameters) -> c_int;
    fn sane_start(handle: *mut c_void) -> c_int;
    fn sane_read(
        handle: *mut c_void,
        data: *mut u8,
        max_length: c_int,
        length: *mut c_int,
    ) -> c_int;
    fn sane_cancel(handle: *mut c_void);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScanDevice {
    pub name: String,
    pub vendor: String,
    pub model: String,
    pub kind: String,
}

impl ScanDevice {
    pub fn label(&self) -> String {
        if self.model.is_empty() {
            self.name.clone()
        } else if self.vendor.is_empty() {
            self.model.clone()
        } else {
            format!("{} {}", self.vendor, self.model)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScanMode {
    Color,
    Gray,
    Lineart,
}

impl ScanMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Gray => "Grayscale",
            Self::Lineart => "Line art",
        }
    }

    fn sane_name(self) -> &'static str {
        match self {
            Self::Color => "Color",
            Self::Gray => "Gray",
            Self::Lineart => "Lineart",
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanCapabilities {
    pub modes: Vec<ScanMode>,
    pub resolutions: Vec<u32>,
    pub sources: Vec<String>,
    pub default_mode: ScanMode,
    pub default_resolution: u32,
    pub default_source: Option<String>,
}

impl Default for ScanCapabilities {
    fn default() -> Self {
        Self {
            modes: vec![ScanMode::Color, ScanMode::Gray],
            resolutions: vec![150, 200, 300, 600],
            sources: Vec::new(),
            default_mode: ScanMode::Color,
            default_resolution: 300,
            default_source: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ScanRequest {
    pub device: String,
    pub mode: ScanMode,
    pub resolution: u32,
    pub source: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ScanResult {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

pub fn list_devices() -> Result<Vec<ScanDevice>> {
    let _guard = SANE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _stdout = SilenceStdout::new();
    let initialized = unsafe { init()? };
    let mut list: *const *const SaneDevice = ptr::null();
    let status = unsafe { sane_get_devices(&mut list, 0) };
    if status != SANE_STATUS_GOOD {
        unsafe { sane_exit() };
        bail!("SANE: {}", status_message(status));
    }

    let mut devices = Vec::new();
    if !list.is_null() {
        let mut index = 0usize;
        loop {
            let device = unsafe { *list.add(index) };
            if device.is_null() {
                break;
            }
            let device = unsafe { &*device };
            let name = unsafe { string_from(device.name) }.unwrap_or_default();
            if !name.is_empty() {
                devices.push(ScanDevice {
                    name,
                    vendor: unsafe { string_from(device.vendor) }.unwrap_or_default(),
                    model: unsafe { string_from(device.model) }.unwrap_or_default(),
                    kind: unsafe { string_from(device.kind) }.unwrap_or_default(),
                });
            }
            index += 1;
        }
    }
    unsafe { sane_exit() };
    let _ = initialized;
    Ok(devices)
}

pub fn capabilities(device: &str) -> Result<ScanCapabilities> {
    let _guard = SANE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _stdout = SilenceStdout::new();
    unsafe { init()? };
    let name = CString::new(device).context("invalid scanner name")?;
    let mut handle: *mut c_void = ptr::null_mut();
    let status = unsafe { sane_open(name.as_ptr(), &mut handle) };
    if status != SANE_STATUS_GOOD || handle.is_null() {
        unsafe { sane_exit() };
        bail!("SANE: {}", status_message(status));
    }

    let result = (|| {
        let mut capabilities = ScanCapabilities::default();
        let option_count = unsafe { option_count(handle) };
        for index in 1..option_count {
            let Some(descriptor) = (unsafe { descriptor(handle, index) }) else {
                continue;
            };
            let option_name = unsafe { string_from(descriptor.name) }.unwrap_or_default();
            match option_name.as_str() {
                "mode" => {
                    let values = unsafe { string_choices(&descriptor) };
                    capabilities.modes = values
                        .iter()
                        .filter_map(|value| match value.to_ascii_lowercase().as_str() {
                            "color" | "colour" => Some(ScanMode::Color),
                            "gray" | "grey" => Some(ScanMode::Gray),
                            "lineart" | "halftone" | "binary" => Some(ScanMode::Lineart),
                            _ => None,
                        })
                        .collect();
                    if capabilities.modes.is_empty() {
                        capabilities.modes = vec![ScanMode::Color, ScanMode::Gray];
                    }
                    if let Some(current) = unsafe { get_string(handle, index) } {
                        capabilities.default_mode = match current.to_ascii_lowercase().as_str() {
                            "gray" | "grey" => ScanMode::Gray,
                            "lineart" | "halftone" | "binary" => ScanMode::Lineart,
                            _ => ScanMode::Color,
                        };
                    }
                }
                "resolution" => {
                    capabilities.resolutions = unsafe { resolution_choices(&descriptor) };
                    if let Some(value) = unsafe { get_word(handle, index, descriptor.value_type) } {
                        capabilities.default_resolution = value;
                    }
                }
                "source" => {
                    capabilities.sources = unsafe { string_choices(&descriptor) };
                    capabilities.default_source = unsafe { get_string(handle, index) };
                }
                _ => {}
            }
        }
        if capabilities.resolutions.is_empty() {
            capabilities.resolutions = vec![150, 200, 300, 600];
        }
        if !capabilities.resolutions.contains(&capabilities.default_resolution) {
            capabilities.default_resolution = capabilities.resolutions[0];
        }
        if let Some(source) = &capabilities.default_source {
            if !capabilities.sources.contains(source) {
                capabilities.default_source = capabilities.sources.first().cloned();
            }
        } else {
            capabilities.default_source = capabilities.sources.first().cloned();
        }
        Ok(capabilities)
    })();

    unsafe {
        sane_cancel(handle);
        sane_close(handle);
        sane_exit();
    }
    result
}

pub fn scan(request: &ScanRequest) -> Result<ScanResult> {
    let _guard = SANE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let _stdout = SilenceStdout::new();
    unsafe { init()? };
    let name = CString::new(request.device.as_str()).context("invalid scanner name")?;
    let mut handle: *mut c_void = ptr::null_mut();
    let status = unsafe { sane_open(name.as_ptr(), &mut handle) };
    if status != SANE_STATUS_GOOD || handle.is_null() {
        unsafe { sane_exit() };
        bail!("SANE: {}", status_message(status));
    }

    let result = (|| {
        let option_count = unsafe { option_count(handle) };
        let mut mode_index = None;
        let mut resolution_index = None;
        let mut source_index = None;
        let mut resolution_type = SANE_TYPE_INT;
        let mut resolution_values = Vec::new();

        for index in 1..option_count {
            let Some(descriptor) = (unsafe { descriptor(handle, index) }) else {
                continue;
            };
            let option_name = unsafe { string_from(descriptor.name) }.unwrap_or_default();
            match option_name.as_str() {
                "mode" => mode_index = Some(index),
                "resolution" => {
                    resolution_index = Some(index);
                    resolution_type = descriptor.value_type;
                    resolution_values = unsafe { resolution_choices(&descriptor) };
                }
                "source" => source_index = Some(index),
                _ => {}
            }
        }

        if let (Some(index), Some(source)) = (source_index, request.source.as_ref()) {
            unsafe { set_string(handle, index, source)? };
        }
        if let Some(index) = source_index {
            if let Some(descriptor) = unsafe { descriptor(handle, index) } {
                let choices = unsafe { string_choices(&descriptor) };
                if let Some(source) = request.source.as_ref() {
                    if !choices.is_empty()
                        && !choices
                            .iter()
                            .any(|choice| choice.eq_ignore_ascii_case(source))
                    {
                        unsafe { set_string(handle, index, &choices[0])? };
                    }
                }
            }
        }

        if let Some(index) = mode_index {
            let descriptor = unsafe { descriptor(handle, index) };
            if let Some(descriptor) = descriptor {
                let choices = unsafe { string_choices(&descriptor) };
                let requested = request.mode.sane_name();
                let choice = choices
                    .iter()
                    .find(|choice| choice.eq_ignore_ascii_case(requested))
                    .or_else(|| choices.first());
                if let Some(choice) = choice {
                    unsafe { set_string(handle, index, choice)? };
                }
            }
        }

        if let Some(index) = resolution_index {
            let mut resolution = request.resolution.max(50);
            if !resolution_values.is_empty() {
                resolution = resolution_values
                    .iter()
                    .copied()
                    .min_by_key(|value| value.abs_diff(request.resolution))
                    .unwrap_or(resolution_values[0]);
            }
            unsafe { set_word(handle, index, resolution_type, resolution)? };
        }

        let mut parameters = SaneParameters {
            format: 0,
            last_frame: 0,
            bytes_per_line: 0,
            pixels_per_line: 0,
            lines: 0,
            depth: 0,
        };
        let status = unsafe { sane_get_parameters(handle, &mut parameters) };
        if status != SANE_STATUS_GOOD {
            bail!("SANE: {}", status_message(status));
        }
        if parameters.pixels_per_line <= 0 || parameters.lines <= 0 {
            bail!("The scanner returned an empty page");
        }

        let status = unsafe { sane_start(handle) };
        if status != SANE_STATUS_GOOD {
            bail!("SANE: {}", status_message(status));
        }

        let mut data = Vec::new();
        let mut buffer = vec![0u8; 65_536];
        loop {
            let mut length = 0;
            let status = unsafe {
                sane_read(
                    handle,
                    buffer.as_mut_ptr(),
                    buffer.len() as c_int,
                    &mut length,
                )
            };
            if status == SANE_STATUS_EOF {
                break;
            }
            if status != SANE_STATUS_GOOD {
                bail!("SANE: {}", status_message(status));
            }
            if length <= 0 {
                break;
            }
            data.extend_from_slice(&buffer[..length as usize]);
        }

        convert(&parameters, &data)
    })();

    unsafe {
        sane_cancel(handle);
        sane_close(handle);
        sane_exit();
    }
    result
}

fn convert(parameters: &SaneParameters, data: &[u8]) -> Result<ScanResult> {
    let width = parameters.pixels_per_line as u32;
    let height = parameters.lines as u32;
    let stride = parameters.bytes_per_line.max(0) as usize;
    let depth = parameters.depth.max(1) as u32;
    if stride == 0 {
        bail!("The scanner returned an invalid row size");
    }
    let required = stride
        .checked_mul(height as usize)
        .ok_or_else(|| anyhow!("The scan is too large"))?;
    if data.len() < required {
        bail!("The scanner returned incomplete pixel data");
    }

    let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
    match parameters.format {
        SANE_FRAME_GRAY => {
            for row in 0..height as usize {
                let line = &data[row * stride..row * stride + stride];
                for column in 0..width as usize {
                    let value = if depth == 1 {
                        let byte = line[column / 8];
                        if byte & (0x80 >> (column % 8)) != 0 {
                            255
                        } else {
                            0
                        }
                    } else if depth > 8 {
                        line[column * (depth as usize / 8)]
                    } else {
                        line[column]
                    };
                    pixels.extend_from_slice(&[value, value, value, 255]);
                }
            }
        }
        SANE_FRAME_RGB => {
            let samples = (depth as usize / 8).max(1);
            for row in 0..height as usize {
                let line = &data[row * stride..row * stride + stride];
                for column in 0..width as usize {
                    let offset = column * 3 * samples;
                    if offset + 2 * samples >= line.len() {
                        bail!("The scanner returned a malformed RGB row");
                    }
                    let red = line[offset];
                    let green = line[offset + samples];
                    let blue = line[offset + 2 * samples];
                    pixels.extend_from_slice(&[blue, green, red, 255]);
                }
            }
        }
        SANE_FRAME_RED | SANE_FRAME_GREEN | SANE_FRAME_BLUE => {
            bail!("This scanner sends separate color channels, which Suri does not support yet");
        }
        other => bail!("Unsupported scanner frame type {other}"),
    }

    Ok(ScanResult {
        width,
        height,
        pixels,
    })
}

unsafe fn init() -> Result<()> {
    let mut version = 0;
    let status = unsafe { sane_init(&mut version, ptr::null()) };
    if status != SANE_STATUS_GOOD {
        bail!("SANE: {}", status_message(status));
    }
    Ok(())
}

unsafe fn option_count(handle: *mut c_void) -> c_int {
    let mut count = 0;
    let status = unsafe {
        sane_control_option(
            handle,
            0,
            SANE_ACTION_GET_VALUE,
            (&mut count as *mut c_int).cast(),
            ptr::null_mut(),
        )
    };
    if status == SANE_STATUS_GOOD {
        count.max(0)
    } else {
        0
    }
}

unsafe fn descriptor(
    handle: *mut c_void,
    index: c_int,
) -> Option<SaneOptionDescriptor> {
    let pointer = unsafe { sane_get_option_descriptor(handle, index) };
    if pointer.is_null() {
        return None;
    }
    let descriptor = unsafe { &*pointer };
    Some(SaneOptionDescriptor {
        name: descriptor.name,
        title: descriptor.title,
        desc: descriptor.desc,
        value_type: descriptor.value_type,
        unit: descriptor.unit,
        size: descriptor.size,
        cap: descriptor.cap,
        constraint_type: descriptor.constraint_type,
        constraint: descriptor.constraint,
    })
}

unsafe fn string_choices(descriptor: &SaneOptionDescriptor) -> Vec<String> {
    if descriptor.constraint_type != SANE_CONSTRAINT_STRING_LIST
        || descriptor.constraint.is_null()
    {
        return Vec::new();
    }
    let list = descriptor.constraint.cast::<*const c_char>();
    let mut values = Vec::new();
    let mut index = 0usize;
    loop {
        let pointer = unsafe { *list.add(index) };
        if pointer.is_null() {
            break;
        }
        if let Some(value) = unsafe { string_from(pointer) } {
            values.push(value);
        }
        index += 1;
    }
    values
}

unsafe fn resolution_choices(descriptor: &SaneOptionDescriptor) -> Vec<u32> {
    let mut values = Vec::new();
    match descriptor.constraint_type {
        SANE_CONSTRAINT_WORD_LIST if !descriptor.constraint.is_null() => {
            let list = descriptor.constraint.cast::<c_int>();
            let count = unsafe { *list }.max(0) as usize;
            for index in 1..=count {
                let raw = unsafe { *list.add(index) };
                let value = if descriptor.value_type == SANE_TYPE_FIXED {
                    raw >> 16
                } else {
                    raw
                };
                if (50..=4800).contains(&value) {
                    values.push(value as u32);
                }
            }
        }
        SANE_CONSTRAINT_RANGE if !descriptor.constraint.is_null() => {
            let range = unsafe { &*descriptor.constraint.cast::<SaneRange>() };
            let min = if descriptor.value_type == SANE_TYPE_FIXED {
                range.min >> 16
            } else {
                range.min
            }
            .max(50);
            let max = if descriptor.value_type == SANE_TYPE_FIXED {
                range.max >> 16
            } else {
                range.max
            };
            for value in [75, 100, 150, 200, 300, 400, 600, 800, 1200, 2400, 4800] {
                if value >= min && value <= max {
                    values.push(value as u32);
                }
            }
            if values.is_empty() && min <= max {
                values.push(min as u32);
            }
        }
        _ => {}
    }
    values.sort_unstable();
    values.dedup();
    values
}

unsafe fn get_string(handle: *mut c_void, index: c_int) -> Option<String> {
    let descriptor = unsafe { descriptor(handle, index) }?;
    if descriptor.value_type != SANE_TYPE_STRING {
        return None;
    }
    let size = descriptor.size.max(1) as usize;
    let mut buffer = vec![0u8; size];
    let status = unsafe {
        sane_control_option(
            handle,
            index,
            SANE_ACTION_GET_VALUE,
            buffer.as_mut_ptr().cast(),
            ptr::null_mut(),
        )
    };
    if status != SANE_STATUS_GOOD {
        return None;
    }
    let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(buffer.len());
    Some(String::from_utf8_lossy(&buffer[..end]).into_owned())
}

unsafe fn get_word(handle: *mut c_void, index: c_int, value_type: c_int) -> Option<u32> {
    let mut word: c_int = 0;
    let status = unsafe {
        sane_control_option(
            handle,
            index,
            SANE_ACTION_GET_VALUE,
            (&mut word as *mut c_int).cast(),
            ptr::null_mut(),
        )
    };
    if status != SANE_STATUS_GOOD {
        return None;
    }
    let value = if value_type == SANE_TYPE_FIXED {
        word >> 16
    } else {
        word
    };
    (value > 0).then_some(value as u32)
}

unsafe fn set_string(handle: *mut c_void, index: c_int, value: &str) -> Result<()> {
    let descriptor = unsafe { descriptor(handle, index) }
        .ok_or_else(|| anyhow!("Scanner option {index} is unavailable"))?;
    let size = descriptor.size.max(1) as usize;
    let mut buffer = vec![0u8; size];
    let bytes = value.as_bytes();
    let length = bytes.len().min(size.saturating_sub(1));
    buffer[..length].copy_from_slice(&bytes[..length]);
    let status = unsafe {
        sane_control_option(
            handle,
            index,
            SANE_ACTION_SET_VALUE,
            buffer.as_mut_ptr().cast(),
            ptr::null_mut(),
        )
    };
    if status != SANE_STATUS_GOOD {
        bail!("SANE: {}", status_message(status));
    }
    Ok(())
}

unsafe fn set_word(
    handle: *mut c_void,
    index: c_int,
    value_type: c_int,
    value: u32,
) -> Result<()> {
    let mut word = value as c_int;
    if value_type == SANE_TYPE_FIXED {
        word = (value as c_int) << 16;
    }
    let status = unsafe {
        sane_control_option(
            handle,
            index,
            SANE_ACTION_SET_VALUE,
            (&mut word as *mut c_int).cast(),
            ptr::null_mut(),
        )
    };
    if status != SANE_STATUS_GOOD {
        bail!("SANE: {}", status_message(status));
    }
    Ok(())
}

unsafe fn string_from(pointer: *const c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    Some(
        unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned(),
    )
}

fn status_message(status: c_int) -> String {
    match status {
        0 => "success".to_string(),
        1 => "operation is not supported".to_string(),
        2 => "operation was cancelled".to_string(),
        3 => "the scanner is busy".to_string(),
        4 => "invalid argument or device".to_string(),
        5 => "end of scan data".to_string(),
        6 => "the document feeder is jammed".to_string(),
        7 => "the document feeder is empty".to_string(),
        8 => "the scanner cover is open".to_string(),
        9 => "device I/O error".to_string(),
        10 => "out of memory".to_string(),
        11 => "access denied".to_string(),
        other => format!("unknown scanner error {other}"),
    }
}
