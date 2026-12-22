//! Fuentes del sistema que existen de verdad: CapCut y FFmpeg las cargan desde su archivo.
use serde::Serialize;
use std::path::PathBuf;

#[derive(Serialize)]
pub struct Font {
    pub id: &'static str,
    pub label: &'static str,
    pub css: &'static str,
    pub weight: u16,
    #[serde(skip)]
    file: &'static str,
}

const FONTS: [Font; 12] = [
    Font { id: "arial-black", label: "Arial Black", css: "Arial Black", weight: 900, file: "ariblk.ttf" },
    Font { id: "impact", label: "Impact", css: "Impact", weight: 400, file: "impact.ttf" },
    Font { id: "segoe-black", label: "Segoe UI Black", css: "Segoe UI Black", weight: 900, file: "seguibl.ttf" },
    Font { id: "verdana", label: "Verdana", css: "Verdana", weight: 700, file: "verdanab.ttf" },
    Font { id: "trebuchet", label: "Trebuchet", css: "Trebuchet MS", weight: 700, file: "trebucbd.ttf" },
    Font { id: "bahnschrift", label: "Bahnschrift", css: "Bahnschrift", weight: 400, file: "bahnschrift.ttf" },
    Font { id: "georgia", label: "Georgia", css: "Georgia", weight: 700, file: "georgiab.ttf" },
    Font { id: "arial", label: "Arial", css: "Arial", weight: 400, file: "arial.ttf" },
    Font { id: "arial-bold", label: "Arial negrita", css: "Arial", weight: 700, file: "arialbd.ttf" },
    Font { id: "segoe", label: "Segoe UI", css: "Segoe UI", weight: 400, file: "segoeui.ttf" },
    Font { id: "segoe-bold", label: "Segoe UI negrita", css: "Segoe UI", weight: 700, file: "segoeuib.ttf" },
    Font { id: "comic", label: "Comic Sans", css: "Comic Sans MS", weight: 700, file: "comicbd.ttf" },
];

impl Font {
    pub fn path(&self) -> PathBuf {
        let windows = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        PathBuf::from(windows).join("Fonts").join(self.file)
    }
}

pub fn available() -> Vec<&'static Font> {
    FONTS.iter().filter(|f| f.path().exists()).collect()
}

pub fn find(id: &str) -> Option<&'static Font> {
    let fonts = available();
    fonts.iter().find(|f| f.id == id).or(fonts.first()).copied()
}
