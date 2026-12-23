//! Diseño y movimiento de los subtítulos: dónde va cada palabra y qué aspecto tiene en cada instante.
//! La vista previa repite `pose` y `Timing` en ui/src/captions.ts; si cambia uno, cambia el otro.
use crate::{fonts::{self, Font}, model::*};
use std::{collections::HashMap, fs, path::PathBuf, sync::{Arc, Mutex}};

/// Tramos rectos con los que se imita cada curva en ASS y en CapCut.
pub const STEPS: usize = 10;
/// Parte del ancho que puede ocupar una línea.
const FIT: f64 = 0.82;

// ---------- Medidas de las fuentes ----------

pub struct Metrics {
    face: Option<ttf_parser::Face<'static>>,
    /// En cuadratines, por encima y por debajo de la línea base.
    ascent: f64,
    descent: f64,
}

impl Metrics {
    fn load(font: Option<&Font>) -> Self {
        let face = font
            .and_then(|f| fs::read(&f.path).ok())
            // Se usan durante toda la vida del programa y son muy pocas.
            .and_then(|data| ttf_parser::Face::parse(Box::leak(data.into_boxed_slice()), 0).ok());
        let em = face.as_ref().map_or(1.0, |f| f.units_per_em() as f64);
        let (ascent, descent) = face
            .as_ref()
            .and_then(|f| f.tables().os2)
            .map_or((0.95, 0.25), |o| (o.windows_ascender() as f64 / em, -o.windows_descender() as f64 / em));
        Self { face, ascent, descent }
    }
    /// libass mide la fuente por su altura total; el diseño, por el cuadratín.
    pub fn ratio(&self) -> f64 {
        self.ascent + self.descent
    }
    /// Distancia del centro de la letra a la línea base.
    fn baseline(&self) -> f64 {
        (self.ascent - self.descent) / 2.0
    }
    fn width(&self, text: &str) -> f64 {
        let Some(face) = &self.face else { return text.chars().count() as f64 * 0.6 };
        let em = face.units_per_em() as f64;
        text.chars().map(|c| face.glyph_index(c).and_then(|g| face.glyph_hor_advance(g)).map_or(0.6, |a| a as f64 / em)).sum()
    }
}

pub fn metrics(font: Option<&Font>) -> &'static Metrics {
    static LOADED: Mutex<Option<HashMap<PathBuf, &'static Metrics>>> = Mutex::new(None);
    let mut guard = LOADED.lock().unwrap_or_else(|e| e.into_inner());
    guard.get_or_insert_with(HashMap::new).entry(font.map(|f| f.path.clone()).unwrap_or_default()).or_insert_with(|| Box::leak(Box::new(Metrics::load(font))))
}

/// Fuente de una palabra: las destacadas pueden llevar la suya.
pub fn font(style: &Style, highlight: bool) -> Option<Arc<Font>> {
    fonts::find(if highlight && !style.highlight_font.is_empty() { &style.highlight_font } else { &style.font })
}

// ---------- Diseño ----------

/// Altura de la letra en puntos del cuadro. CapCut usa una unidad propia; esto la aproxima.
pub fn em(canvas: [u32; 2], style: &Style) -> f64 {
    let [w, h] = canvas;
    style.size / if h > w { 190.0 } else { 110.0 } * h as f64
}

/// Reparte en las líneas justas para que quepa y, con esas líneas, las deja lo más parejas posible.
fn wrap(items: &[(usize, f64)], space: f64, limit: f64) -> Vec<Vec<(usize, f64)>> {
    let fill = |limit: f64| {
        let mut lines: Vec<Vec<(usize, f64)>> = vec![];
        let mut width = 0.0;
        for &(i, w) in items {
            match lines.last_mut() {
                Some(line) if width + space + w <= limit + 0.01 => {
                    line.push((i, w));
                    width += space + w;
                }
                _ => {
                    lines.push(vec![(i, w)]);
                    width = w;
                }
            }
        }
        lines
    };
    let best = fill(limit);
    let (mut low, mut high) = (items.iter().fold(0.0, |m: f64, i| m.max(i.1)), limit);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if fill(middle).len() > best.len() { low = middle } else { high = middle }
    }
    fill(high)
}

/// Da a cada palabra su centro y su tamaño, en puntos del cuadro.
pub fn place(captions: &mut [Caption], canvas: [u32; 2], style: &Style) {
    let [w, h] = canvas.map(f64::from);
    let em = em(canvas, style);
    let faces = [false, true].map(|highlight| metrics(font(style, highlight).as_deref()));
    let face = |word: &CaptionWord| faces[usize::from(word.highlight)];
    let space = em * faces[0].width(" ").max(0.2);
    let limit = w * FIT;
    for c in captions {
        let mut items = vec![];
        for (i, word) in c.words.iter_mut().enumerate() {
            word.size = em * if word.highlight { style.highlight_scale.clamp(0.5, 4.0) } else { 1.0 };
            let width = face(word).width(&word.text) * word.size;
            word.size *= (limit / width).min(1.0);
            items.push((i, width.min(limit)));
        }
        let groups: Vec<&[(usize, f64)]> = match style.layout {
            Layout::Line => vec![&items],
            // Cada palabra destacada, sola en su línea.
            Layout::Stack => items.chunk_by(|a, b| !c.words[a.0].highlight && !c.words[b.0].highlight).collect(),
        };
        let lines: Vec<_> = groups.into_iter().flat_map(|g| wrap(g, space, limit)).collect();
        let width = |line: &[(usize, f64)]| line.iter().map(|i| i.1).sum::<f64>() + space * (line.len() - 1) as f64;
        let largest = |line: &[(usize, f64)]| line.iter().map(|i| i.0).max_by(|a, b| c.words[*a].size.total_cmp(&c.words[*b].size)).unwrap();
        // Alto de cada línea y distancia de su centro a la línea base: las manda la palabra más grande.
        let shapes: Vec<(f64, f64)> = lines.iter().map(|l| {
            let big = &c.words[largest(l)];
            (big.size * 1.15 * style.spacing.clamp(0.4, 2.0), face(big).baseline() * big.size)
        }).collect();
        let (half, tall) = (lines.iter().fold(0.0, |m: f64, l| m.max(width(l))) / 2.0, shapes.iter().map(|s| s.0).sum::<f64>() / 2.0);
        // Sin salirse del cuadro, si cabe.
        let inside = |v: f64, half: f64, size: f64| if half * 2.0 < size { v.clamp(half, size - half) } else { size / 2.0 };
        c.x = inside((1.0 + style.position_x) / 2.0 * w, half, w);
        c.y = inside((1.0 - style.position_y) / 2.0 * h, tall, h);
        let mut y = c.y - tall;
        for (line, (height, baseline)) in lines.iter().zip(&shapes) {
            // Los tamaños distintos comparten la línea base.
            let base = y + height / 2.0 + baseline;
            let mut x = c.x - width(line) / 2.0;
            for &(i, width) in line {
                let word = &mut c.words[i];
                word.x = x + width / 2.0;
                word.y = base - faces[usize::from(word.highlight)].baseline() * word.size;
                x += width + space;
            }
            y += height;
        }
    }
}

// ---------- Movimiento ----------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub x: f64,
    pub y: f64,
    pub scale: f64,
    /// Grados, positivo en el sentido del reloj.
    pub angle: f64,
    pub alpha: f64,
    pub blur: f64,
}

/// Parte del recorrido que falta. Con rebote se pasa un poco del sitio y vuelve.
fn remaining(easing: Easing, p: f64) -> f64 {
    let q = 1.0 - p;
    match easing {
        Easing::Smooth => q.powi(3),
        Easing::Linear => q,
        Easing::Bounce => q * q * (2.70158 * q - 1.70158),
    }
}

/// Momentos de una palabra: cuándo empieza, cuánto tarda en entrar y cuándo empieza a irse.
pub struct Timing {
    pub start: f64,
    pub enter: f64,
    pub leave: f64,
    pub end: f64,
    pub animation: Animation,
    /// Se mueve junto con el resto del subtítulo, no por su cuenta.
    grouped: bool,
}

pub fn timing(style: &Style, c: &Caption, word: &CaptionWord) -> Timing {
    let own = style.highlight_animation.filter(|_| word.highlight);
    let animation = own.unwrap_or(style.animation);
    let start = if style.reveal == Reveal::Word { word.start.clamp(c.start, c.end) } else { c.start };
    // En los muy cortos el movimiento no debe comerse la lectura.
    let seconds = |part: f64| style.duration.clamp(0.05, 2.0).min((c.end - start) * part);
    Timing {
        start,
        enter: if animation == Animation::None { 0.0 } else { seconds(0.4) },
        leave: c.end - if style.exit == Animation::None { 0.0 } else { seconds(0.3) },
        end: c.end,
        animation,
        grouped: style.reveal == Reveal::All && own.is_none(),
    }
}

/// Instantes entre los que el movimiento se puede tomar como recto, con el primero y el último.
pub fn breakpoints(t: &Timing) -> Vec<f64> {
    let mut times = vec![t.start];
    let mut span = |from: f64, length: f64| {
        if length > 0.0 {
            times.extend((0..=STEPS).map(|i| from + length * i as f64 / STEPS as f64));
        }
    };
    span(t.start, t.enter);
    span(t.leave, t.end - t.leave);
    times.push(t.end);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    times
}

/// Aspecto de una palabra en el instante `at`. `index` es el número del subtítulo, para alternar lados.
pub fn pose(style: &Style, canvas: [u32; 2], c: &Caption, index: usize, word: &CaptionWord, at: f64) -> Pose {
    let [w, h] = canvas.map(f64::from);
    let t = timing(style, c, word);
    let still = Pose { x: word.x, y: word.y, scale: 1.0, angle: 0.0, alpha: 1.0, blur: 0.0 };
    let (animation, left, shown, sign, grouped) = if at < t.start + t.enter {
        let p = ((at - t.start) / t.enter).clamp(0.0, 1.0);
        let easing = if t.animation == Animation::Pop { Easing::Bounce } else { style.easing };
        (t.animation, remaining(easing, p), p, 1.0, t.grouped)
    } else if at > t.leave && t.end > t.leave {
        // La salida va en sentido contrario: «hacia arriba» termina arriba.
        let p = ((t.end - at) / (t.end - t.leave)).clamp(0.0, 1.0);
        (style.exit, remaining(Easing::Smooth, p), p, -1.0, true)
    } else {
        return still;
    };
    let travel = style.distance.clamp(0.0, 4.0) * left;
    let (dx, dy) = animation.offset(index);
    let from = match animation {
        Animation::Pop => 0.7,
        Animation::Zoom => 1.8,
        Animation::Grow => 0.3,
        _ => 1.0,
    };
    let scale = (1.0 + (from - 1.0) * travel).max(0.05);
    let angle = if animation == Animation::Tilt { -12.0 * travel } else { 0.0 };
    let (px, py) = if grouped { (c.x, c.y) } else { (word.x, word.y) };
    let (rx, ry) = ((word.x - px) * scale, (word.y - py) * scale);
    let (sin, cos) = angle.to_radians().sin_cos();
    Pose {
        x: px + rx * cos - ry * sin + sign * dx * travel * w,
        y: py + rx * sin + ry * cos - sign * dy * travel * h,
        scale,
        angle,
        alpha: if animation == Animation::Pop && sign > 0.0 { 1.0 } else { (shown * 2.0).min(1.0) },
        blur: style.blur.clamp(0.0, 1.0) * word.size * 0.3 * left.clamp(0.0, 1.0),
    }
}

/// Si la palabra lleva el color de destacado en ese instante.
pub fn lit(style: &Style, word: &CaptionWord, at: f64) -> bool {
    if style.karaoke { at >= word.start && at < word.end } else { word.highlight }
}
