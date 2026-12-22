//! Cortes, subtítulos y destacados. Es la única implementación: la interfaz la consulta en cada cambio.
use crate::model::*;

struct PaceRule {
    min_silence: f64,
    before: f64,
    after: f64,
}

fn rule(pace: Pace) -> Option<PaceRule> {
    let (min_silence, before, after) = match pace {
        Pace::Off => return None,
        Pace::Soft => (0.7, 0.16, 0.24),
        Pace::Normal => (0.4, 0.1, 0.15),
        Pace::Aggressive => (0.22, 0.05, 0.08),
    };
    Some(PaceRule { min_silence, before, after })
}

/// Punto de corte entre dos palabras: el centro de la pausa más larga que haya entre ellas.
fn boundary(a: &Word, b: &Word, speech: &[Interval]) -> f64 {
    let from = (a.start + a.end) / 2.0;
    let to = (b.start + b.end) / 2.0;
    let mut longest = 0.0;
    let mut at = (a.end + b.start) / 2.0;
    for pair in speech.windows(2) {
        let start = from.max(pair[0].end);
        let end = to.min(pair[1].start);
        if end - start > longest {
            longest = end - start;
            at = (start + end) / 2.0;
        }
    }
    at
}

fn removed_spans(words: &[Word], speech: &[Interval], duration: f64) -> Vec<Interval> {
    let mut spans = vec![];
    let mut i = 0;
    while i < words.len() {
        if words[i].cut.is_none() {
            i += 1;
            continue;
        }
        let mut j = i;
        while j + 1 < words.len() && words[j + 1].cut.is_some() {
            j += 1;
        }
        spans.push(Interval {
            start: if i == 0 { 0.0 } else { boundary(&words[i - 1], &words[i], speech) },
            end: if j + 1 == words.len() { duration } else { boundary(&words[j], &words[j + 1], speech) },
        });
        i = j + 1;
    }
    spans
}

pub fn build_clips(words: &[Word], speech: &[Interval], duration: f64, fps: f64, pace: Pace) -> Vec<Clip> {
    let mut ranges: Vec<Interval> = vec![];
    match rule(pace).filter(|_| !speech.is_empty()) {
        None => ranges.push(Interval { start: 0.0, end: duration }),
        Some(r) => {
            for s in speech {
                let start = (s.start - r.before).max(0.0);
                let end = (s.end + r.after).min(duration);
                match ranges.last_mut() {
                    // last.end ya lleva el margen; se descuenta para medir el silencio real.
                    Some(last) if s.start - (last.end - r.after) < r.min_silence || start <= last.end => last.end = end,
                    _ => ranges.push(Interval { start, end }),
                }
            }
        }
    }
    for cut in removed_spans(words, speech, duration) {
        ranges = ranges
            .into_iter()
            .flat_map(|r| {
                if cut.end <= r.start || cut.start >= r.end {
                    vec![r]
                } else {
                    vec![Interval { start: r.start, end: cut.start }, Interval { start: cut.end, end: r.end }]
                }
            })
            .filter(|r| r.end > r.start)
            .collect();
    }
    // Los cortes caen en fotogramas exactos: ni CapCut ni el MP4 dejan huecos.
    let last_frame = (duration * fps + 1e-6).floor();
    let mut frames = 0.0;
    let mut clips = vec![];
    for r in ranges {
        let a = (r.start * fps).round();
        let b = (r.end * fps).round().min(last_frame);
        if b - a < 3.0 {
            continue;
        }
        clips.push(Clip { source: Interval { start: a / fps, end: b / fps }, at: frames / fps });
        frames += b - a;
    }
    clips
}

pub fn total_duration(clips: &[Clip]) -> f64 {
    clips.last().map_or(0.0, |c| c.at + c.source.end - c.source.start)
}

/// Pasa un instante del original al montaje; si cayó en un corte, usa el borde más cercano.
pub fn to_timeline(time: f64, clips: &[Clip]) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for c in clips {
        let inside = time.clamp(c.source.start, c.source.end);
        let distance = (inside - time).abs();
        if distance < best.0 {
            best = (distance, c.at + inside - c.source.start);
        }
    }
    best.1
}

pub fn ends_sentence(text: &str) -> bool {
    text.ends_with(['.', '?', '!', '…'])
}

pub fn build_captions(words: &[Word], clips: &[Clip], style: &Style) -> Vec<Caption> {
    if clips.is_empty() {
        return vec![];
    }
    let mut groups: Vec<Vec<&Word>> = vec![];
    for w in words.iter().filter(|w| w.cut.is_none() && !w.text.trim().is_empty()) {
        match groups.last_mut() {
            Some(g) if g.len() < style.max_words.max(1) && g[0].phrase == w.phrase && !ends_sentence(&g[g.len() - 1].text) => g.push(w),
            _ => groups.push(vec![w]),
        }
    }
    let mut cursor = 0.0f64;
    let mut captions: Vec<Caption> = groups
        .iter()
        .map(|group| {
            let words: Vec<CaptionWord> = group
                .iter()
                .map(|w| {
                    cursor = cursor.max(to_timeline(w.start, clips));
                    CaptionWord {
                        text: if style.uppercase { w.text.to_uppercase() } else { w.text.clone() },
                        highlight: w.highlight,
                        start: cursor,
                    }
                })
                .collect();
            let end = cursor.max(to_timeline(group[group.len() - 1].end, clips));
            Caption { start: words[0].start, end, words }
        })
        .collect();
    let total = total_duration(clips);
    for i in 0..captions.len() {
        let limit = captions.get(i + 1).map_or(total, |c| c.start);
        let c = &mut captions[i];
        c.end = limit.min((c.end + 0.25).max(c.start + 0.3));
    }
    captions.retain(|c| c.end - c.start > 0.03);
    captions
}

/// Momentos del montaje en los que aparece una palabra destacada.
pub fn highlight_times(captions: &[Caption]) -> Vec<f64> {
    let mut times: Vec<f64> = vec![];
    for w in captions.iter().flat_map(|c| &c.words).filter(|w| w.highlight) {
        if times.last().is_none_or(|t| w.start - t >= 0.2) {
            times.push(w.start);
        }
    }
    times
}

pub fn build_montage(words: &[Word], speech: &[Interval], media: &Media, settings: &Settings) -> Montage {
    let clips = build_clips(words, speech, media.duration, media.fps, settings.pace);
    let captions = build_captions(words, &clips, &settings.style);
    let sounds = if settings.sfx == "none" { vec![] } else { highlight_times(&captions) };
    Montage {
        duration: total_duration(&clips),
        captions: if settings.subtitles { captions } else { vec![] },
        clips,
        sounds,
    }
}

const STOPWORDS: &str = " para como cómo cuando cuándo donde dónde porque sobre desde hasta entre también tambien pero esta este \
estos estas todo todos toda todas mucho mucha muchos muchas después despues antes ahora cada tiene tienes tengo puede puedes vamos \
hacer haces está están estan ustedes nosotros ellos ellas cual quien aquí solo sólo primero entonces about there their which would \
could should because really going thing things with that this from have your você isso então muito quando ";

/// Destaca la palabra con más peso de cada grupo de cinco.
pub fn auto_highlight(words: &mut [Word]) {
    let active: Vec<usize> = (0..words.len()).filter(|&i| words[i].cut.is_none()).collect();
    words.iter_mut().for_each(|w| w.highlight = false);
    for group in active.chunks(5) {
        let mut best: Option<(usize, usize)> = None;
        for &i in group {
            let clean: String = words[i].text.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
            if STOPWORDS.contains(&format!(" {clean} ")) {
                continue;
            }
            let score = if clean.chars().any(|c| c.is_ascii_digit()) { 20 } else { clean.chars().count() };
            if score > 4 && best.is_none_or(|(s, _)| score > s) {
                best = Some((score, i));
            }
        }
        if let Some((_, i)) = best {
            words[i].highlight = true;
        }
    }
}
