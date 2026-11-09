use std::{
    fs,
    path::PathBuf,
};

use anyhow::{Context as _, Result};
use gpui::{Rgba, rgb};
use serde::{Deserialize, Deserializer, Serialize, de};

const BUILTIN_THEMES: [(&str, &str); 14] = [
    ("suri-dark", include_str!("../assets/themes/suri-dark.json")),
    ("suri-light", include_str!("../assets/themes/suri-light.json")),
    ("nord-dark", include_str!("../assets/themes/nord-dark.json")),
    ("nord-light", include_str!("../assets/themes/nord-light.json")),
    ("catppuccin-mocha", include_str!("../assets/themes/catppuccin-mocha.json")),
    ("catppuccin-latte", include_str!("../assets/themes/catppuccin-latte.json")),
    ("rose-pine", include_str!("../assets/themes/rose-pine.json")),
    ("rose-pine-dawn", include_str!("../assets/themes/rose-pine-dawn.json")),
    ("gruvbox-dark", include_str!("../assets/themes/gruvbox-dark.json")),
    ("gruvbox-light", include_str!("../assets/themes/gruvbox-light.json")),
    ("tokyo-night", include_str!("../assets/themes/tokyo-night.json")),
    ("tokyo-night-light", include_str!("../assets/themes/tokyo-night-light.json")),
    ("solarized-dark", include_str!("../assets/themes/solarized-dark.json")),
    ("solarized-light", include_str!("../assets/themes/solarized-light.json")),
];

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Theme {
    pub name: String,
    #[serde(default)]
    pub appearance: Appearance,
    #[serde(default)]
    pub colors: ThemeColors,
    #[serde(default)]
    pub radii: Radii,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct ThemeColors {
    #[serde(deserialize_with = "de_color")]
    pub canvas: u32,
    #[serde(deserialize_with = "de_color")]
    pub surface: u32,
    #[serde(deserialize_with = "de_color")]
    pub raised: u32,
    #[serde(deserialize_with = "de_color")]
    pub border: u32,
    #[serde(deserialize_with = "de_color")]
    pub text: u32,
    #[serde(deserialize_with = "de_color")]
    pub muted: u32,
    #[serde(deserialize_with = "de_color")]
    pub faint: u32,
    #[serde(deserialize_with = "de_color")]
    pub accent: u32,
    #[serde(deserialize_with = "de_color")]
    pub accent_text: u32,
    #[serde(deserialize_with = "de_color")]
    pub success: u32,
    #[serde(deserialize_with = "de_color")]
    pub warning: u32,
    #[serde(deserialize_with = "de_color")]
    pub danger: u32,
    #[serde(deserialize_with = "de_color")]
    pub backdrop: u32,
    #[serde(deserialize_with = "de_color")]
    pub selection: u32,
}

fn de_color<'de, D>(deserializer: D) -> Result<u32, D::Error>
where
    D: Deserializer<'de>,
{
    struct ColorVisitor;

    impl de::Visitor<'_> for ColorVisitor {
        type Value = u32;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a hex color string or an integer")
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            u32::try_from(value).map_err(E::custom)
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            u32::try_from(value).map_err(E::custom)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
        where
            E: de::Error,
        {
            let value = value.trim().trim_start_matches('#');
            u32::from_str_radix(value, 16)
                .map_err(|_| E::custom(format!("invalid color #{value}")))
        }
    }

    deserializer.deserialize_any(ColorVisitor)
}

impl Default for ThemeColors {
    fn default() -> Self {
        Self {
            canvas: 0x0b0d10,
            surface: 0x12161b,
            raised: 0x1a2027,
            border: 0x2a323c,
            text: 0xe9eef4,
            muted: 0x8d9aa8,
            faint: 0x5a6674,
            accent: 0x8fd8c7,
            accent_text: 0x06120f,
            success: 0x7bdc9a,
            warning: 0xf2c96b,
            danger: 0xff7f7a,
            backdrop: 0x07090b,
            selection: 0x274c48,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(default)]
pub struct Radii {
    pub small: f32,
    pub medium: f32,
    pub large: f32,
}

impl Default for Radii {
    fn default() -> Self {
        Self {
            small: 6.0,
            medium: 10.0,
            large: 16.0,
        }
    }
}

impl Theme {
    pub fn canvas(&self) -> Rgba {
        rgb(self.colors.canvas)
    }

    pub fn surface(&self) -> Rgba {
        rgb(self.colors.surface)
    }

    pub fn raised(&self) -> Rgba {
        rgb(self.colors.raised)
    }

    pub fn border(&self) -> Rgba {
        rgb(self.colors.border)
    }

    pub fn text(&self) -> Rgba {
        rgb(self.colors.text)
    }

    pub fn muted(&self) -> Rgba {
        rgb(self.colors.muted)
    }

    pub fn faint(&self) -> Rgba {
        rgb(self.colors.faint)
    }

    pub fn accent(&self) -> Rgba {
        rgb(self.colors.accent)
    }

    pub fn accent_soft(&self, alpha: f32) -> Rgba {
        let mut color = rgb(self.colors.accent);
        color.a = alpha;
        color
    }

    pub fn accent_text(&self) -> Rgba {
        rgb(self.colors.accent_text)
    }

    pub fn success(&self) -> Rgba {
        rgb(self.colors.success)
    }

    pub fn warning(&self) -> Rgba {
        rgb(self.colors.warning)
    }

    pub fn danger(&self) -> Rgba {
        rgb(self.colors.danger)
    }

    pub fn backdrop(&self) -> Rgba {
        rgb(self.colors.backdrop)
    }

    pub fn selection(&self) -> Rgba {
        rgb(self.colors.selection)
    }

    pub fn radius_small(&self) -> f32 {
        self.radii.small
    }

    pub fn radius_medium(&self) -> f32 {
        self.radii.medium
    }

    pub fn radius_large(&self) -> f32 {
        self.radii.large
    }
}

pub fn load_themes() -> Vec<Theme> {
    let mut themes: Vec<Theme> = BUILTIN_THEMES
        .iter()
        .filter_map(|(_, source)| serde_json::from_str(source).ok())
        .collect();

    let dir = theme_dir();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|value| value.to_str()) != Some("json") {
                continue;
            }
            let Ok(source) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(theme) = serde_json::from_str::<Theme>(&source) else {
                log::warn!("ignoring invalid theme at {}", path.display());
                continue;
            };
            themes.retain(|existing| existing.name != theme.name);
            themes.push(theme);
        }
    }

    themes.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
    themes
}

pub fn theme_dir() -> PathBuf {
    config_root().join("themes")
}

pub fn config_root() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CONFIG_HOME") {
        PathBuf::from(path).join("suri")
    } else {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".config")
            .join("suri")
    }
}

pub fn cache_root() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CACHE_HOME") {
        PathBuf::from(path).join("suri")
    } else {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
            .join(".cache")
            .join("suri")
    }
}

pub fn ensure_dirs() -> Result<()> {
    fs::create_dir_all(theme_dir()).context("creating theme directory")?;
    fs::create_dir_all(cache_root()).context("creating cache directory")?;
    Ok(())
}
