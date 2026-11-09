use std::{
    ffi::{CStr, CString, c_char, c_int, c_long},
    fs,
    path::Path,
    ptr,
    sync::Mutex,
};

use anyhow::{Context as _, Result, bail};

use super::{Job, Printer, PrinterState};

const CUPS_WHICHJOBS_ACTIVE: c_int = 0;
const IPP_OK: c_int = 0;

static CUPS_LOCK: Mutex<()> = Mutex::new(());

#[repr(C)]
struct CupsOption {
    name: *mut c_char,
    value: *mut c_char,
}

#[repr(C)]
struct CupsDest {
    name: *mut c_char,
    instance: *mut c_char,
    is_default: c_int,
    num_options: c_int,
    options: *mut CupsOption,
}

#[repr(C)]
struct CupsJob {
    id: c_int,
    dest: *mut c_char,
    title: *mut c_char,
    user: *mut c_char,
    format: *mut c_char,
    state: c_int,
    size: c_int,
    priority: c_int,
    completed_time: c_long,
    creation_time: c_long,
    processing_time: c_long,
}

#[link(name = "cups")]
unsafe extern "C" {
    fn cupsGetDests(dests: *mut *mut CupsDest) -> c_int;
    fn cupsFreeDests(num_dests: c_int, dests: *mut CupsDest);
    fn cupsGetOption(
        name: *const c_char,
        num_options: c_int,
        options: *mut CupsOption,
    ) -> *const c_char;
    fn cupsPrintFile(
        name: *const c_char,
        filename: *const c_char,
        title: *const c_char,
        num_options: c_int,
        options: *mut CupsOption,
    ) -> c_int;
    fn cupsLastError() -> c_int;
    fn cupsLastErrorString() -> *const c_char;
    fn cupsGetPPD(name: *const c_char) -> *const c_char;
    fn cupsGetJobs(
        jobs: *mut *mut CupsJob,
        name: *const c_char,
        myjobs: c_int,
        whichjobs: c_int,
    ) -> c_int;
    fn cupsFreeJobs(num_jobs: c_int, jobs: *mut CupsJob);
    fn cupsServer() -> *const c_char;
    fn unlink(path: *const c_char) -> c_int;
}

pub fn server_name() -> String {
    let _guard = CUPS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let pointer = unsafe { cupsServer() };
    if pointer.is_null() {
        return "localhost".to_string();
    }
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

pub fn list_printers() -> Result<Vec<Printer>> {
    let _guard = CUPS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut destinations: *mut CupsDest = ptr::null_mut();
    let count = unsafe { cupsGetDests(&mut destinations) };
    if count < 0 {
        bail!("{}", last_error());
    }
    if count == 0 && unsafe { cupsLastError() } != IPP_OK {
        bail!("{}", last_error());
    }

    let mut printers = Vec::with_capacity(count as usize);
    for index in 0..count {
        let destination = unsafe { &*destinations.add(index as usize) };
        let name = unsafe { string_from(destination.name) }.unwrap_or_default();
        if name.is_empty() {
            continue;
        }
        let info = option(destination, "printer-info").unwrap_or_default();
        let location = option(destination, "printer-location").unwrap_or_default();
        let make_model = option(destination, "printer-make-and-model").unwrap_or_default();
        let device_uri = option(destination, "device-uri").unwrap_or_default();
        let accepting = option(destination, "printer-is-accepting-jobs")
            .map(|value| value == "true")
            .unwrap_or(true);
        let state = match option(destination, "printer-state").as_deref() {
            Some("3") => PrinterState::Idle,
            Some("4") => PrinterState::Processing,
            Some("5") => PrinterState::Stopped,
            _ => PrinterState::Unknown,
        };
        let reasons = option(destination, "printer-state-reasons")
            .map(|value| {
                value
                    .split(',')
                    .map(str::trim)
                    .filter(|reason| !reason.is_empty() && *reason != "none")
                    .map(ToOwned::to_owned)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        printers.push(Printer {
            name,
            info,
            location,
            make_model,
            device_uri,
            is_default: destination.is_default != 0,
            accepting,
            state,
            reasons,
        });
    }
    unsafe { cupsFreeDests(count, destinations) };
    printers.sort_by(|left, right| {
        right
            .is_default
            .cmp(&left.is_default)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(printers)
}

pub fn read_ppd(printer: &str) -> Result<String> {
    let _guard = CUPS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let printer = CString::new(printer).context("invalid printer name")?;
    let pointer = unsafe { cupsGetPPD(printer.as_ptr()) };
    if pointer.is_null() {
        bail!("{}", last_error());
    }
    let path = unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned();
    let raw_bytes = fs::read(&path).context("reading printer PPD")?;
    let path_for_unlink = CString::new(path).context("invalid PPD path")?;
    unsafe {
        unlink(path_for_unlink.as_ptr());
    }
    let source = decode_ppd(raw_bytes)?;
    if !source.contains("*PPD-Adobe") {
        bail!("the printer returned a PPD with an unexpected format");
    }
    Ok(source)
}

fn decode_ppd(raw: Vec<u8>) -> Result<String> {
    if raw.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read as _;
        let mut decoder = flate2::read::GzDecoder::new(&raw[..]);
        let mut source = String::new();
        decoder
            .read_to_string(&mut source)
            .context("decompressing gzip PPD")?;
        return Ok(source);
    }
    if raw.len() > 2 && raw[0] == 0x78 && matches!(raw[1], 0x01 | 0x5e | 0x9c | 0xda) {
        use std::io::Read as _;
        let mut decoder = flate2::read::ZlibDecoder::new(&raw[..]);
        let mut source = String::new();
        decoder
            .read_to_string(&mut source)
            .context("decompressing zlib PPD")?;
        return Ok(source);
    }
    String::from_utf8(raw).context("printer PPD is not valid UTF-8 text")
}

pub fn submit(
    printer: &str,
    path: &Path,
    title: &str,
    options: &[(String, String)],
) -> Result<i32> {
    let _guard = CUPS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let printer_name = CString::new(printer).context("invalid printer name")?;
    let file_name = CString::new(path.as_os_str().as_encoded_bytes())
        .context("invalid print file path")?;
    let job_title = CString::new(title).context("invalid job title")?;

    let owned: Vec<(CString, CString)> = options
        .iter()
        .map(|(name, value)| {
            Ok((
                CString::new(name.as_str()).context("invalid print option name")?,
                CString::new(value.as_str()).context("invalid print option value")?,
            ))
        })
        .collect::<Result<_>>()?;

    let mut raw: Vec<CupsOption> = owned
        .iter()
        .map(|(name, value)| CupsOption {
            name: name.as_ptr().cast_mut(),
            value: value.as_ptr().cast_mut(),
        })
        .collect();

    let job_id = unsafe {
        cupsPrintFile(
            printer_name.as_ptr(),
            file_name.as_ptr(),
            job_title.as_ptr(),
            raw.len() as c_int,
            raw.as_mut_ptr(),
        )
    };
    if job_id == 0 {
        bail!("{}", last_error());
    }
    Ok(job_id)
}

pub fn active_jobs(printer: Option<&str>) -> Result<Vec<Job>> {
    let _guard = CUPS_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let name = printer
        .map(CString::new)
        .transpose()
        .context("invalid printer name")?;
    let name_pointer = name.as_ref().map_or(ptr::null(), |name| name.as_ptr());

    let mut jobs: *mut CupsJob = ptr::null_mut();
    let count = unsafe { cupsGetJobs(&mut jobs, name_pointer, 0, CUPS_WHICHJOBS_ACTIVE) };
    if count < 0 {
        bail!("{}", last_error());
    }

    let mut result = Vec::with_capacity(count as usize);
    for index in 0..count {
        let job = unsafe { &*jobs.add(index as usize) };
        result.push(Job {
            id: job.id,
            printer: unsafe { string_from(job.dest) }.unwrap_or_default(),
            title: unsafe { string_from(job.title) }.unwrap_or_default(),
            state: match job.state {
                3 => "Pending",
                4 => "Processing",
                5 => "Stopped",
                6 => "Canceled",
                7 => "Aborted",
                8 => "Completed",
                _ => "Unknown",
            }
            .to_string(),
            size_kb: job.size.max(0) as u32,
        });
    }
    unsafe { cupsFreeJobs(count, jobs) };
    Ok(result)
}

fn option(destination: &CupsDest, name: &str) -> Option<String> {
    let name = CString::new(name).ok()?;
    let pointer = unsafe {
        cupsGetOption(
            name.as_ptr(),
            destination.num_options,
            destination.options,
        )
    };
    unsafe { string_from(pointer) }
}

fn last_error() -> String {
    let pointer = unsafe { cupsLastErrorString() };
    if pointer.is_null() {
        format!("CUPS error {}", unsafe { cupsLastError() })
    } else {
        let message = unsafe { CStr::from_ptr(pointer) }
            .to_string_lossy()
            .into_owned();
        if message.is_empty() {
            format!("CUPS error {}", unsafe { cupsLastError() })
        } else {
            message
        }
    }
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

