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
    Filler,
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

/// Cuánto ruido de fondo se quita.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Denoise {
    Off,
    Soft,
    Strong,
}

/// Cómo entra cada subtítulo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animation {
    None,
    Pop,
    Left,
    Right,
    /// Un subtítulo desde cada lado.
    Alternate,
    Up,
    Down,
    Fade,
}

impl Animation {
    /// Duración máxima de la entrada y cuántos tramos rectos imitan su curva.
    pub const SECONDS: f64 = 0.28;
    pub const STEPS: usize = 7;

    /// Punto de partida respecto al sitio final, en fracción del ancho y del alto (positivo: derecha y arriba).
    pub fn offset(self, index: usize) -> (f64, f64) {
        match self {
            Self::Left => (-0.18, 0.0),
            Self::Right => (0.18, 0.0),
            Self::Alternate => (if index % 2 == 0 { -0.18 } else { 0.18 }, 0.0),
            Self::Up => (0.0, -0.07),
            Self::Down => (0.0, 0.07),
            _ => (0.0, 0.0),
        }
    }

    /// Parte del recorrido que falta: arranca rápido y frena con suavidad. La vista previa usa la misma curva.
    pub fn remaining(progress: f64) -> f64 {
        (1.0 - progress).powi(3)
    }

    /// Duración en un subtítulo concreto: en los muy cortos no debe comerse la lectura.
    pub fn seconds(length: f64) -> f64 {
        Self::SECONDS.min(length * 0.4)
    }
}

/// Los proyectos anteriores solo guardaban si había animación o no.
fn animation<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Animation, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved {
        Old(bool),
        New(Animation),
    }
    Ok(match Saved::deserialize(d)? {
        Saved::Old(true) => Animation::Pop,
        Saved::Old(false) => Animation::None,
        Saved::New(a) => a,
    })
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
    #[serde(alias = "animate", deserialize_with = "animation")]
    pub animation: Animation,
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
            animation: Animation::Pop,
            max_words: 3,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub pace: Pace,
    pub denoise: Denoise,
    /// Volumen parejo entre frases y al nivel de las redes.
    pub level: bool,
    pub subtitles: bool,
    /// Identificador del sonido o `none`.
    pub sfx: String,
    pub sfx_volume: f64,
    pub style: Style,
}

impl Default for Settings {
    fn default() -> Self {
        Self { pace: Pace::Normal, denoise: Denoise::Off, level: false, subtitles: true, sfx: "pop".into(), sfx_volume: 0.6, style: Style::default() }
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

fn spanish() -> String {
    "es".into()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub source: String,
    /// Carpeta de los videos originales si `source` es una unión hecha por Cortex.
    #[serde(default)]
    pub folder: Option<String>,
    /// Copia ligera, solo si la ventana no puede reproducir el original.
    pub preview: Option<String>,
    pub media: Media,
    /// Idioma hablado: «es», «en» o «pt».
    #[serde(default = "spanish")]
    pub language: String,
    pub speech: Vec<Interval>,
    pub words: Vec<Word>,
    pub peaks: Vec<f32>,
    pub settings: Settings,
}
