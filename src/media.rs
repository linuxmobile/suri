#[derive(Clone, Debug, PartialEq)]
pub struct MediaChoice {
    pub id: String,
    pub label: String,
    pub width_pt: f32,
    pub height_pt: f32,
}

impl MediaChoice {
    pub fn new(id: impl Into<String>, label: impl Into<String>, width_mm: f32, height_mm: f32) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            width_pt: width_mm * 72.0 / 25.4,
            height_pt: height_mm * 72.0 / 25.4,
        }
    }

    pub fn label_with_size(&self) -> String {
        let width = self.width_pt * 25.4 / 72.0;
        let height = self.height_pt * 25.4 / 72.0;
        format!("{} · {:.0}×{:.0} mm", self.label, width, height)
    }

    pub fn is_borderless(&self) -> bool {
        let id = self.id.to_ascii_lowercase();
        let label = self.label.to_ascii_lowercase();
        id.contains("borderless")
            || id.ends_with(".fb")
            || label.contains("borderless")
            || label.contains("edge-to-edge")
    }
}

pub fn builtin_media() -> Vec<MediaChoice> {
    vec![
        MediaChoice::new("iso_a4", "A4", 210.0, 297.0),
        MediaChoice::new("na_letter", "Letter", 215.9, 279.4),
        MediaChoice::new("iso_a3", "A3", 297.0, 420.0),
        MediaChoice::new("iso_a5", "A5", 148.0, 210.0),
        MediaChoice::new("na_legal", "Legal", 215.9, 355.6),
        MediaChoice::new("na_statement", "Statement", 139.7, 215.9),
        MediaChoice::new("na_executive", "Executive", 184.15, 266.7),
        MediaChoice::new("na_tabloid", "Tabloid", 279.4, 431.8),
        MediaChoice::new("iso_b5", "B5", 176.0, 250.0),
        MediaChoice::new("jis_b5", "JIS B5", 182.0, 257.0),
        MediaChoice::new("om_photo_4x6", "Photo 4×6", 101.6, 152.4),
        MediaChoice::new("om_photo_5x7", "Photo 5×7", 127.0, 177.8),
        MediaChoice::new("om_10x15", "Photo 10×15", 100.0, 150.0),
    ]
}

pub fn media_for_id(id: &str) -> Option<MediaChoice> {
    builtin_media().into_iter().find(|media| media.id == id)
}
