use std::collections::HashMap;

use crate::media::MediaChoice;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PpdChoice {
    pub keyword: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct PpdOption {
    pub keyword: String,
    pub label: String,
    pub default: String,
    pub group: String,
    pub choices: Vec<PpdChoice>,
}

#[derive(Clone, Debug, Default)]
pub struct PpdProfile {
    pub nickname: String,
    pub make_model: String,
    pub options: Vec<PpdOption>,
    pub page_sizes: Vec<MediaChoice>,
}

impl PpdProfile {
    pub fn option(&self, keyword: &str) -> Option<&PpdOption> {
        self.options
            .iter()
            .find(|option| option.keyword.eq_ignore_ascii_case(keyword))
    }

    pub fn options_named(&self, keyword: &str) -> Vec<PpdChoice> {
        self.option(keyword)
            .map(|option| option.choices.clone())
            .unwrap_or_default()
    }

    pub fn default_value(&self, keyword: &str) -> Option<String> {
        self.option(keyword)
            .map(|option| option.default.clone())
            .filter(|value| !value.is_empty())
    }

    pub fn quality_option(&self) -> Option<&PpdOption> {
        self.options.iter().find(|option| {
            !option.choices.is_empty()
                && (option.keyword.eq_ignore_ascii_case("OutputMode")
                    || option.keyword.eq_ignore_ascii_case("PrintQuality")
                    || option.label.eq_ignore_ascii_case("Print quality"))
        })
    }

    pub fn driver_options(&self) -> Vec<&PpdOption> {
        const MANAGED: &[&str] = &[
            "PageSize",
            "PageRegion",
            "MediaType",
            "InputSlot",
            "Resolution",
            "Duplex",
            "ColorModel",
            "OutputMode",
            "PrintQuality",
            "cupsManualCopies",
            "cupsFilter",
        ];
        self.options
            .iter()
            .filter(|option| {
                !option.choices.is_empty()
                    && !MANAGED
                        .iter()
                        .any(|managed| managed.eq_ignore_ascii_case(&option.keyword))
            })
            .collect()
    }
}

pub fn parse(source: &str) -> PpdProfile {
    let mut profile = PpdProfile::default();
    let mut current: Option<PpdOption> = None;
    let mut group = String::new();
    let mut dimensions: HashMap<String, (f32, f32)> = HashMap::new();

    for raw_line in source.lines() {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() || line.starts_with('*') && !line.starts_with("*Open") {
            if let Some(value) = line.strip_prefix("*NickName:") {
                profile.nickname = clean(value);
                continue;
            }
            if let Some(value) = line.strip_prefix("*ModelName:") {
                profile.make_model = clean(value);
                continue;
            }
            if let Some(value) = line.strip_prefix("*PaperDimension ") {
                if let Some((keyword, size)) = parse_dimension(value) {
                    dimensions.insert(keyword, size);
                }
                continue;
            }
        }

        if let Some(value) = line
            .strip_prefix("*OpenUI ")
            .or_else(|| line.strip_prefix("*JCLOpenUI "))
        {
            if let Some(option) = parse_option_header(value, &group) {
                current = Some(option);
            }
            continue;
        }
        if line.starts_with("*CloseUI:") || line.starts_with("*JCLCloseUI:") {
            if let Some(option) = current.take() {
                if !option.choices.is_empty() {
                    profile.options.push(option);
                }
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("*OpenGroup:") {
            group = parse_label(value);
            continue;
        }
        if line.starts_with("*CloseGroup:") {
            group.clear();
            continue;
        }

        let Some(option) = current.as_mut() else {
            continue;
        };
        let Some(body) = line.strip_prefix('*') else {
            continue;
        };

        if let Some(value) = body.strip_prefix("Default") {
            if let Some((keyword, default)) = value.split_once(':') {
                if keyword.eq_ignore_ascii_case(&option.keyword) {
                    option.default = clean(default);
                }
            }
            continue;
        }

        let Some((keyword, remainder)) = body.split_once(' ') else {
            continue;
        };
        if !keyword.eq_ignore_ascii_case(&option.keyword) {
            continue;
        }
        let Some((choice, _)) = remainder.split_once(':') else {
            continue;
        };
        let (value, label) = choice.split_once('/').unwrap_or((choice, ""));
        let value = value.trim();
        let label = parse_label(label);
        if value.is_empty() {
            continue;
        }
        let label = if label.is_empty() {
            value.to_string()
        } else {
            label
        };
        option.choices.push(PpdChoice {
            keyword: value.to_string(),
            label,
        });
    }

    let page_size_choices = profile
        .option("PageSize")
        .map(|option| option.choices.clone())
        .unwrap_or_default();
    for choice in page_size_choices {
        let (width_pt, height_pt) = dimensions
            .get(&choice.keyword)
            .copied()
            .unwrap_or((595.0, 842.0));
        profile.page_sizes.push(MediaChoice {
            id: choice.keyword.clone(),
            label: choice.label.clone(),
            width_pt,
            height_pt,
        });
    }

    profile
}

fn parse_option_header(value: &str, group: &str) -> Option<PpdOption> {
    let value = value.trim();
    let value = value.strip_prefix('*').unwrap_or(value);
    let (keyword, remainder) = value.split_once(':')?;
    let (keyword, label) = keyword.split_once('/').unwrap_or((keyword, ""));
    let keyword = keyword.trim();
    if keyword.is_empty() {
        return None;
    }
    let default = if remainder
        .trim()
        .to_ascii_lowercase()
        .starts_with("boolean")
    {
        "False".to_string()
    } else {
        String::new()
    };
    Some(PpdOption {
        keyword: keyword.to_string(),
        label: if label.trim().is_empty() {
            keyword.to_string()
        } else {
            parse_label(label)
        },
        default,
        group: group.to_string(),
        choices: Vec::new(),
    })
}

fn parse_dimension(value: &str) -> Option<(String, (f32, f32))> {
    let (keyword, remainder) = value.split_once(':')?;
    let keyword = keyword.split('/').next()?.trim().to_string();
    let numbers = remainder.trim().trim_matches('"');
    let mut parts = numbers.split_whitespace();
    let width = parts.next()?.parse::<f32>().ok()?;
    let height = parts.next()?.parse::<f32>().ok()?;
    Some((keyword, (width, height)))
}

fn parse_label(value: &str) -> String {
    clean(value.split(':').next().unwrap_or(value))
}

fn clean(value: &str) -> String {
    value
        .trim()
        .trim_matches('"')
        .replace("\\\"", "\"")
        .trim()
        .to_string()
}
