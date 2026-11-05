use anyhow::{Context as _, Result, anyhow};
use ipp::prelude::*;

use super::{PrinterState, Supply};
use crate::print::cups;

#[derive(Clone, Debug, Default)]
pub struct IppInfo {
    pub state: Option<PrinterState>,
    pub reasons: Vec<String>,
    pub media: Vec<String>,
    pub sides: Vec<String>,
    pub color_modes: Vec<String>,
    pub qualities: Vec<u8>,
    pub supplies: Vec<Supply>,
    pub queued_jobs: Option<i32>,
    pub accepting_jobs: Option<bool>,
    pub raw: Vec<(String, String)>,
}

pub fn query(printer: &str) -> Result<IppInfo> {
    let server = cups::server_name();
    let host = if server.starts_with('/') {
        "localhost".to_string()
    } else {
        server
    };
    let uri: Uri = format!(
        "http://{}:631/printers/{}",
        host,
        percent_encode(printer)
    )
    .parse()
    .context("building printer IPP URI")?;
    let operation = IppOperationBuilder::get_printer_attributes(uri.clone())
        .build()
        .context("building IPP request")?;
    let client = IppClient::new(uri);
    let response = client.send(operation).context("querying printer over IPP")?;
    if !response.header().status_code().is_success() {
        return Err(anyhow!(
            "IPP request failed with {}",
            response.header().status_code()
        ));
    }
    let attributes = response
        .attributes()
        .first_of(DelimiterTag::PrinterAttributes)
        .ok_or_else(|| anyhow!("printer returned no IPP attributes"))?;

    let mut info = IppInfo::default();
    for attribute in attributes.attributes() {
        let name = attribute.name().as_str().to_string();
        let value = attribute.value();
        let strings = flatten(value);
        let joined = strings.join(", ");
        info.raw.push((name.clone(), joined));

        match name.as_str() {
            "printer-state" => {
                info.state = match value {
                    IppValue::Enum(state) => match state {
                        3 => Some(PrinterState::Idle),
                        4 => Some(PrinterState::Processing),
                        5 => Some(PrinterState::Stopped),
                        _ => Some(PrinterState::Unknown),
                    },
                    _ => None,
                };
            }
            "printer-state-reasons" => info.reasons = strings,
            "media-ready" | "media-supported" => info.media = strings,
            "sides-supported" => info.sides = strings,
            "print-color-mode-supported" => info.color_modes = strings,
            "print-quality-supported" => {
                info.qualities = strings
                    .iter()
                    .filter_map(|value| value.parse::<u8>().ok())
                    .collect();
            }
            "queued-job-count" => {
                info.queued_jobs = strings.first().and_then(|value| value.parse().ok())
            }
            "printer-is-accepting-jobs" => {
                info.accepting_jobs = strings.first().map(|value| value == "true")
            }
            _ => {}
        }
    }

    info.supplies = supplies(attributes);
    info.reasons.retain(|reason| reason != "none");
    Ok(info)
}

fn supplies(attributes: &IppAttributeGroup) -> Vec<Supply> {
    let names = attribute_strings(attributes, "marker-names");
    let levels = attribute_ints(attributes, "marker-levels");
    let colors = attribute_strings(attributes, "marker-colors");
    let types = attribute_strings(attributes, "marker-types");

    let count = names.len().max(levels.len()).max(colors.len());
    let mut supplies = Vec::with_capacity(count);
    for index in 0..count {
        let name = names
            .get(index)
            .cloned()
            .unwrap_or_else(|| format!("Supply {}", index + 1));
        let level = levels.get(index).copied().unwrap_or(-1);
        let color = colors
            .get(index)
            .and_then(|value| parse_color(value))
            .unwrap_or(0x8d9aa8);
        let kind = types.get(index).cloned().unwrap_or_default();
        supplies.push(Supply {
            name,
            level,
            color,
            kind,
        });
    }
    supplies
}

fn attribute_strings(attributes: &IppAttributeGroup, name: &str) -> Vec<String> {
    attributes
        .get(name)
        .map(|attribute| flatten(attribute.value()))
        .unwrap_or_default()
}

fn attribute_ints(attributes: &IppAttributeGroup, name: &str) -> Vec<i32> {
    attributes
        .get(name)
        .map(|attribute| match attribute.value() {
            IppValue::Array(values) => values.iter().filter_map(as_i32).collect(),
            value => as_i32(value).into_iter().collect(),
        })
        .unwrap_or_default()
}

fn flatten(value: &IppValue) -> Vec<String> {
    match value {
        IppValue::Array(values) => values.iter().flat_map(flatten).collect(),
        IppValue::NoValue => Vec::new(),
        value => vec![value.to_string()],
    }
}

fn as_i32(value: &IppValue) -> Option<i32> {
    match value {
        IppValue::Integer(value) | IppValue::Enum(value) => Some(*value),
        _ => value.to_string().parse().ok(),
    }
}

fn parse_color(value: &str) -> Option<u32> {
    let value = value.trim().trim_start_matches('#');
    if value.len() != 6 && value.len() != 8 {
        return None;
    }
    u32::from_str_radix(value, 16).ok()
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}
