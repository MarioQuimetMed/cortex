use serde::{Deserialize, Serialize};

pub type Result<T> = std::result::Result<T, String>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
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

/// Cómo entra o sale cada subtítulo.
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
    /// Llega desde más grande.
    Zoom,
    /// Crece desde pequeño.
    Grow,
    Tilt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Easing {
    Smooth,
    Bounce,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    Line,
    /// La palabra destacada, grande y sola en su línea.
    Stack,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Reveal {
    All,
    /// Cada palabra aparece cuando se dice.
    Word,
}

impl Animation {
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
    /// De -1 (izquierda) a 1 (derecha).
    pub position_x: f64,
    pub layout: Layout,
    pub reveal: Reveal,
    /// Fuente de las palabras destacadas; vacía para usar la misma.
    pub highlight_font: String,
    pub highlight_scale: f64,
    /// Entrada propia de las palabras destacadas; `None` para usar la misma.
    pub highlight_animation: Option<Animation>,
    pub exit: Animation,
    pub easing: Easing,
    /// Segundos de la entrada y de la salida.
    pub duration: f64,
    /// Cuánto se mueve: 1 es lo normal.
    pub distance: f64,
    /// Desenfoque mientras se mueve, de 0 a 1.
    pub blur: f64,
    /// Brillo de neón de lo destacado, de 0 a 1.
    pub glow: f64,
    pub glow_color: String,
    /// Grosor del borde: 1 es lo normal.
    pub stroke: f64,
    /// Separación entre líneas: 1 es lo normal.
    pub spacing: f64,
    /// Colorea cada palabra mientras se dice.
    pub karaoke: bool,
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
            position_x: 0.0,
            layout: Layout::Line,
            reveal: Reveal::All,
            highlight_font: String::new(),
            highlight_scale: 1.15,
            highlight_animation: None,
            exit: Animation::None,
            easing: Easing::Smooth,
            duration: 0.28,
            distance: 1.0,
            blur: 0.0,
            glow: 0.0,
            glow_color: "#1e7bff".into(),
            stroke: 1.0,
            spacing: 1.0,
            karaoke: false,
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

/// Parte del video original que se trata por separado. Van en el orden en que se verán y, juntas, cubren todo el video.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Section {
    pub start: f64,
    pub end: f64,
    /// Giro en grados, en el sentido del reloj: 0, 90, 180 o 270.
    pub turn: u16,
    pub zoom: f64,
    pub removed: bool,
    /// Parte del ancho y del alto que ocupa la imagen; el resto son las bandas negras de una unión.
    pub area: [f64; 2],
}

impl Default for Section {
    fn default() -> Self {
        Self { start: 0.0, end: 0.0, turn: 0, zoom: 1.0, removed: false, area: [1.0, 1.0] }
    }
}

/// Trozo del video original que se conserva y su lugar en el montaje.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct Clip {
    pub source: Interval,
    pub at: f64,
    /// Número de la sección a la que pertenece.
    pub section: usize,
    pub turn: u16,
    /// Puntos del cuadro final por cada punto del original.
    pub scale: f64,
}

impl Default for Clip {
    fn default() -> Self {
        Self { source: Interval::default(), at: 0.0, section: 0, turn: 0, scale: 1.0 }
    }
}

/// Palabra de un subtítulo. El centro y el tamaño van en puntos del cuadro final.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CaptionWord {
    pub text: String,
    pub highlight: bool,
    pub start: f64,
    /// Hasta que empieza la siguiente.
    pub end: f64,
    pub x: f64,
    pub y: f64,
    pub size: f64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Caption {
    pub start: f64,
    pub end: f64,
    pub words: Vec<CaptionWord>,
    pub x: f64,
    pub y: f64,
}

/// Todo lo que se deduce de las palabras y los ajustes.
#[derive(Clone, Debug, Serialize)]
pub struct Montage {
    /// Ancho y alto del resultado.
    pub canvas: [u32; 2],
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
    /// Secciones cortadas, movidas o giradas; vacío si no se ha tocado nada.
    #[serde(default)]
    pub edits: Vec<Section>,
}
