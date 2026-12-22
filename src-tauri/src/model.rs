use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Interval {
    pub start: f64,
    pub end: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CutReason {
    Repeat,
    Manual,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Word {
    pub id: usize,
    pub phrase: usize,
    pub text: String,
    pub start: f64,
    pub end: f64,
    /// Por qué está fuera del montaje; `None` si se conserva.
    pub cut: Option<CutReason>,
    pub highlight: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pace {
    Off,
    Soft,
    Normal,
    Aggressive,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Style {
    pub font: String,
    /// En unidades de CapCut.
    pub size: f64,
    pub color: String,
    pub highlight_color: String,
    pub stroke_color: String,
    /// De -1 (abajo) a 1 (arriba), igual que en CapCut.
    pub position_y: f64,
    pub uppercase: bool,
    pub animate: bool,
    pub max_words: usize,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: "arial-black".into(),
            size: 12.0,
            color: "#ffffff".into(),
            highlight_color: "#ffe14a".into(),
            stroke_color: "#000000".into(),
            position_y: -0.4,
            uppercase: false,
            animate: true,
            max_words: 3,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub pace: Pace,
    pub subtitles: bool,
    /// Identificador del sonido o `none`.
    pub sfx: String,
    pub sfx_volume: f64,
    pub style: Style,
}

impl Default for Settings {
    fn default() -> Self {
        Self { pace: Pace::Normal, subtitles: true, sfx: "pop".into(), sfx_volume: 0.6, style: Style::default() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Media {
    pub width: u32,
    pub height: u32,
    pub duration: f64,
    pub fps: f64,
    pub has_audio: bool,
    #[serde(default)]
    pub hdr: bool,
}

/// Trozo del video original que se conserva y su lugar en el montaje.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Clip {
    pub source: Interval,
    pub at: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct CaptionWord {
    pub text: String,
    pub highlight: bool,
    pub start: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Caption {
    pub start: f64,
    pub end: f64,
    pub words: Vec<CaptionWord>,
}

/// Todo lo que se deduce de las palabras y los ajustes.
#[derive(Clone, Debug, Serialize)]
pub struct Montage {
    pub clips: Vec<Clip>,
    pub captions: Vec<Caption>,
    pub sounds: Vec<f64>,
    pub duration: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub source: String,
    /// Copia ligera, solo si la ventana no puede reproducir el original.
    pub preview: Option<String>,
    pub media: Media,
    pub speech: Vec<Interval>,
    pub words: Vec<Word>,
    pub peaks: Vec<f32>,
    pub settings: Settings,
}
