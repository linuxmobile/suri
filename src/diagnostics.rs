use std::fmt::Write as _;
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::print::{cups, ipp, ppd};
use crate::{scan, theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
    Info,
}

impl CheckStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Ok => "OK",
            Self::Warn => "WARN",
            Self::Fail => "FAIL",
            Self::Info => "INFO",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Check {
    pub title: String,
    pub detail: String,
    pub status: CheckStatus,
}

#[derive(Clone, Debug)]
pub struct Report {
    pub checks: Vec<Check>,
    pub text: String,
}

impl Report {
    pub fn ok_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| check.status == CheckStatus::Ok)
            .count()
    }

    pub fn problem_count(&self) -> usize {
        self.checks
            .iter()
            .filter(|check| matches!(check.status, CheckStatus::Warn | CheckStatus::Fail))
            .count()
    }
}

pub fn run(printer: Option<&str>) -> Report {
    let mut checks = Vec::new();

    let server = cups::server_name();
    checks.push(Check {
        title: "CUPS server".to_string(),
        detail: format!("Connected through {server}"),
        status: CheckStatus::Info,
    });

    let printers = match cups::list_printers() {
        Ok(printers) => {
            if printers.is_empty() {
                checks.push(Check {
                    title: "Printer queues".to_string(),
                    detail: "CUPS is running, but no printer queues are configured".to_string(),
                    status: CheckStatus::Warn,
                });
            } else {
                let names = printers
                    .iter()
                    .map(|printer| printer.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                checks.push(Check {
                    title: "Printer queues".to_string(),
                    detail: format!("{} available: {names}", printers.len()),
                    status: CheckStatus::Ok,
                });
                for printer in &printers {
                    let detail = format!(
                        "{} · {} · {}{}",
                        printer.state.label(),
                        printer.connection(),
                        printer.status_detail(),
                        if printer.is_default {
                            " · default"
                        } else {
                            ""
                        }
                    );
                    let status = if printer.state == crate::print::PrinterState::Stopped
                        || !printer.accepting
                    {
                        CheckStatus::Warn
                    } else {
                        CheckStatus::Ok
                    };
                    checks.push(Check {
                        title: printer.display_name().to_string(),
                        detail,
                        status,
                    });
                }
            }
            printers
        }
        Err(error) => {
            checks.push(Check {
                title: "Printer queues".to_string(),
                detail: format!("Could not enumerate printers: {error}"),
                status: CheckStatus::Fail,
            });
            Vec::new()
        }
    };

    let selected = printer
        .map(ToOwned::to_owned)
        .or_else(|| printers.first().map(|printer| printer.name.clone()));

    if let Some(printer) = selected.as_deref() {
        match cups::read_ppd(printer) {
            Ok(source) => {
                let profile = ppd::parse(&source);
                let option_count = profile
                    .options
                    .iter()
                    .filter(|option| !option.choices.is_empty())
                    .count();
                checks.push(Check {
                    title: "Driver description".to_string(),
                    detail: format!(
                        "{} · {option_count} configurable options · {} paper sizes",
                        if profile.nickname.is_empty() {
                            "PPD loaded"
                        } else {
                            &profile.nickname
                        },
                        profile.page_sizes.len()
                    ),
                    status: CheckStatus::Ok,
                });
            }
            Err(error) => checks.push(Check {
                title: "Driver description".to_string(),
                detail: format!("PPD could not be read for {printer}: {error}"),
                status: CheckStatus::Warn,
            }),
        }

        match ipp::query(printer) {
            Ok(info) => {
                let detail = format!(
                    "{} supplies · {} media sizes · {} sides modes",
                    info.supplies.len(),
                    info.media.len(),
                    info.sides.len()
                );
                checks.push(Check {
                    title: "IPP capabilities".to_string(),
                    detail,
                    status: CheckStatus::Ok,
                });
                if !info.reasons.is_empty() {
                    checks.push(Check {
                        title: "Printer reasons".to_string(),
                        detail: info
                            .reasons
                            .iter()
                            .map(|reason| crate::print::humanize_reason(reason))
                            .collect::<Vec<_>>()
                            .join(" · "),
                        status: CheckStatus::Warn,
                    });
                }
            }
            Err(error) => checks.push(Check {
                title: "IPP capabilities".to_string(),
                detail: format!("{error}. CUPS can still print, but supplies and capabilities may be incomplete."),
                status: CheckStatus::Warn,
            }),
        }
    } else {
        checks.push(Check {
            title: "Selected printer".to_string(),
            detail: "No printer is selected, so driver checks were skipped".to_string(),
            status: CheckStatus::Info,
        });
    }

    match scan::list_devices() {
        Ok(devices) if devices.is_empty() => checks.push(Check {
            title: "Scanners".to_string(),
            detail: "SANE is available, but no scanner was detected".to_string(),
            status: CheckStatus::Info,
        }),
        Ok(devices) => checks.push(Check {
            title: "Scanners".to_string(),
            detail: devices
                .iter()
                .map(|device| device.label())
                .collect::<Vec<_>>()
                .join(", "),
            status: CheckStatus::Ok,
        }),
        Err(error) => checks.push(Check {
            title: "Scanners".to_string(),
            detail: format!("SANE could not list devices: {error}"),
            status: CheckStatus::Info,
        }),
    }

    let config = theme::config_root();
    checks.push(directory_check("Configuration folder", &config));
    checks.push(directory_check("Theme folder", &theme::theme_dir()));
    checks.push(directory_check("Cache folder", &theme::cache_root()));

    for check in &mut checks {
        check.title = sanitize(&check.title);
        check.detail = sanitize(&check.detail);
    }

    let generated = timestamp();
    let text = render_text(&generated, &checks);
    Report { checks, text }
}

fn sanitize(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_control() && !matches!(character, '\n' | '\t') {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn directory_check(title: &str, path: &std::path::Path) -> Check {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => Check {
            title: title.to_string(),
            detail: path.display().to_string(),
            status: CheckStatus::Ok,
        },
        Ok(_) => Check {
            title: title.to_string(),
            detail: format!("{} exists but is not a directory", path.display()),
            status: CheckStatus::Fail,
        },
        Err(_) => {
            if fs::create_dir_all(path).is_ok() {
                Check {
                    title: title.to_string(),
                    detail: format!("{} created", path.display()),
                    status: CheckStatus::Ok,
                }
            } else {
                Check {
                    title: title.to_string(),
                    detail: format!("{} is not writable", path.display()),
                    status: CheckStatus::Fail,
                }
            }
        }
    }
}

fn render_text(generated: &str, checks: &[Check]) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "Suri diagnostics · {generated}");
    let _ = writeln!(text, "Rust native printing atelier");
    let _ = writeln!(text);
    for check in checks {
        let _ = writeln!(
            text,
            "[{}] {}: {}",
            check.status.label(),
            check.title,
            check.detail
        );
    }
    text
}

fn timestamp() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default();
    format!("{seconds}")
}
