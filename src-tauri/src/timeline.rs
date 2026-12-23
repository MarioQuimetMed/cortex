//! Cortes, subtítulos y destacados. Es la única implementación: la interfaz la consulta en cada cambio.
use crate::{captions, model::*, sfx};

struct PaceRule {
    min_silence: f64,
    before: f64,
    after: f64,
}

fn rule(settings: &Settings) -> Option<PaceRule> {
    let (min_silence, before, after) = match settings.pace {
        Pace::Off => return None,
        Pace::Soft => (0.7, 0.16, 0.24),
        Pace::Normal => (0.4, 0.1, 0.15),
        Pace::Aggressive => (0.22, 0.05, 0.08),
    };
    let (before, after) = settings.breath.map_or((before, after), |b| (b.clamp(0.0, 1.0), b.clamp(0.0, 1.0) * 1.5));
    Some(PaceRule { min_silence: settings.silence.map_or(min_silence, |s| s.clamp(0.1, 5.0)), before, after })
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

/// Pausas que el ritmo elegido corta, también las del principio y el final. `keep` marca las que se dejan.
fn silences(speech: &[Interval], duration: f64, settings: &Settings, keep: &[f64]) -> Vec<Silence> {
    let Some(r) = rule(settings).filter(|_| !speech.is_empty()) else { return vec![] };
    let mut found = vec![];
    let mut add = |start: f64, end: f64| {
        if end > start {
            found.push(Silence { start, end, kept: keep.iter().any(|k| *k >= start && *k <= end) });
        }
    };
    let mut last: Option<f64> = None;
    for s in speech {
        let start = (s.start - r.before).max(0.0);
        match last {
            None => add(0.0, start),
            Some(end) if s.start - end >= r.min_silence => add(end + r.after, start),
            _ => {}
        }
        last = Some(s.end);
    }
    add((last.unwrap_or(0.0) + r.after).min(duration), duration);
    found
}

/// Lo que se conserva del original según las palabras y los silencios.
fn kept(silences: &[Silence], removed: &[Interval], duration: f64) -> Vec<Interval> {
    let mut ranges = vec![];
    let mut from = 0.0;
    for s in silences.iter().filter(|s| !s.kept) {
        ranges.push(Interval { start: from, end: s.start });
        from = s.end;
    }
    ranges.push(Interval { start: from, end: duration });
    ranges.retain(|r| r.end > r.start);
    for cut in removed {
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
    ranges
}

/// Secciones listas para usar: si no hay ninguna, el video entero.
pub fn sections(edits: &[Section], duration: f64) -> Vec<Section> {
    let mut sections: Vec<Section> = edits.iter().copied().filter(|s| s.end > s.start).collect();
    match sections.iter_mut().max_by(|a, b| a.end.total_cmp(&b.end)) {
        Some(last) => last.end = last.end.max(duration),
        None => sections.push(Section { end: duration, ..Default::default() }),
    }
    sections
}

/// Coloca lo que se conserva en el orden de las secciones.
fn arrange(ranges: &[Interval], sections: &[Section], duration: f64, fps: f64) -> Vec<Clip> {
    // Los cortes caen en fotogramas exactos: ni CapCut ni el MP4 dejan huecos.
    let last_frame = (duration * fps + 1e-6).floor();
    let mut frames = 0.0;
    let mut clips = vec![];
    for (section, s) in sections.iter().enumerate().filter(|(_, s)| !s.removed) {
        for r in ranges {
            let a = (r.start.max(s.start) * fps).round();
            let b = (r.end.min(s.end) * fps).round().min(last_frame);
            if b - a < 3.0 {
                continue;
            }
            clips.push(Clip { source: Interval { start: a / fps, end: b / fps }, at: frames / fps, section, turn: s.turn % 360, scale: 1.0 });
            frames += b - a;
        }
    }
    clips
}

pub fn build_clips(words: &[Word], speech: &[Interval], duration: f64, fps: f64, pace: Pace) -> Vec<Clip> {
    let silences = silences(speech, duration, &Settings { pace, ..Default::default() }, &[]);
    arrange(&kept(&silences, &removed_spans(words, speech, duration), duration), &sections(&[], duration), duration, fps)
}

/// Ajusta cada clip al cuadro final y devuelve su tamaño: se pone de lado solo si todo lo que se ve está girado.
/// Con un reparto a medias, quitar un trozo cambiaría el formato del video sin haberlo pedido.
/// Si se pide otra forma, la imagen la llena entera.
fn frame(clips: &mut [Clip], sections: &[Section], media: &Media, format: Format) -> [u32; 2] {
    let (w, h) = (media.width & !1, media.height & !1);
    let sideways = |turn: u16| turn % 180 == 90;
    let short = w.min(h);
    let long = (short as f64 * 8.0 / 9.0).round() as u32 * 2;
    let canvas = match format {
        Format::Vertical => [short, long],
        Format::Square => [short, short],
        Format::Wide => [long, short],
        Format::Auto if !clips.is_empty() && clips.iter().all(|c| sideways(c.turn)) => [h, w],
        Format::Auto => [w, h],
    };
    for c in clips {
        let s = &sections[c.section];
        let (mut across, mut down) = (w as f64 * s.area[0].clamp(0.05, 1.0), h as f64 * s.area[1].clamp(0.05, 1.0));
        if sideways(c.turn) {
            std::mem::swap(&mut across, &mut down);
        }
        let (x, y) = (canvas[0] as f64 / across, canvas[1] as f64 / down);
        let fit = if format == Format::Auto { x.min(y) } else { x.max(y) };
        c.scale = fit * s.zoom.clamp(0.2, 8.0);
    }
    canvas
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

pub fn build_captions(words: &[Word], clips: &[Clip], sections: &[Section], style: &Style) -> Vec<Caption> {
    let last = sections.iter().fold(0.0, |m: f64, s| m.max(s.end));
    let mut groups: Vec<Vec<(usize, &Word)>> = vec![];
    let own: Vec<Vec<Clip>> = (0..sections.len()).map(|i| clips.iter().filter(|c| c.section == i).copied().collect()).collect();
    for (index, s) in sections.iter().enumerate().filter(|(i, _)| !own[*i].is_empty()) {
        let inside = |w: &&Word| {
            let middle = (w.start + w.end) / 2.0;
            middle >= s.start && (middle < s.end || s.end == last)
        };
        for w in words.iter().filter(|w| w.cut.is_none() && !w.text.trim().is_empty()).filter(inside) {
            match groups.last_mut() {
                Some(g) if g.len() < style.max_words.max(1) && follows(g[g.len() - 1], (index, w), sections) => g.push((index, w)),
                _ => groups.push(vec![(index, w)]),
            }
        }
    }
    let mut cursor = 0.0f64;
    let mut captions: Vec<Caption> = groups
        .iter()
        .map(|group| {
            let words: Vec<CaptionWord> = group
                .iter()
                .map(|(section, w)| {
                    cursor = cursor.max(to_timeline(w.start, &own[*section]));
                    CaptionWord {
                        text: if style.uppercase { w.text.to_uppercase() } else { w.text.clone() },
                        highlight: w.highlight,
                        sound: w.sound.clone(),
                        start: cursor,
                        ..Default::default()
                    }
                })
                .collect();
            let (section, w) = group[group.len() - 1];
            let end = cursor.max(to_timeline(w.end, &own[section]));
            Caption { start: words[0].start, end, words, x: 0.0, y: 0.0 }
        })
        .collect();
    let total = total_duration(clips);
    for i in 0..captions.len() {
        let limit = captions.get(i + 1).map_or(total, |c| c.start);
        let c = &mut captions[i];
        c.end = limit.min((c.end + 0.25).max(c.start + 0.3));
        for w in 0..c.words.len() {
            c.words[w].end = c.words.get(w + 1).map_or(c.end, |next| next.start);
        }
    }
    captions.retain(|c| c.end - c.start > 0.03);
    captions
}

/// Si dos palabras pueden ir en el mismo subtítulo: misma frase, y sin otra sección en medio.
fn follows(before: (usize, &Word), next: (usize, &Word), sections: &[Section]) -> bool {
    let together = before.0 == next.0 || (before.0 + 1 == next.0 && (sections[before.0].end - sections[next.0].start).abs() < 1e-6);
    together && before.1.phrase == next.1.phrase && !ends_sentence(&before.1.text)
}

/// Efectos de sonido al aparecer lo destacado y, si se pide, cada subtítulo. Los elegidos se van turnando,
/// salvo en las palabras que tienen el suyo.
pub fn effects(captions: &[Caption], settings: &Settings) -> Vec<Effect> {
    let turns: Vec<&str> = settings.sounds.iter().map(String::as_str).filter(|id| sfx::exists(id)).collect();
    /// Momento, si manda sobre los de al lado y sonido propio.
    type Moment<'a> = (f64, bool, Option<&'a str>);
    let mut moments: Vec<Moment> = vec![];
    for (first, w) in captions.iter().flat_map(|c| c.words.iter().enumerate().map(|(i, w)| (i == 0, w))) {
        let own = w.sound.as_deref().filter(|id| sfx::exists(id));
        let turn = !turns.is_empty() && w.sound.as_deref() != Some(sfx::NONE) && (w.highlight || first && settings.sfx_on == Moments::All);
        if own.is_none() && !turn {
            continue;
        }
        let leads = w.highlight || own.is_some();
        match moments.last_mut() {
            // Demasiado juntos se pisan: manda el de la palabra destacada.
            Some(last) if w.start - last.0 < if leads && last.1 { 0.2 } else { 0.35 } => {
                if leads && !last.1 {
                    *last = (w.start, true, own);
                }
            }
            _ => moments.push((w.start, leads, own)),
        }
    }
    let mut turns = turns.into_iter().cycle();
    moments.into_iter().filter_map(|(at, _, own)| own.or_else(|| turns.next()).map(|id| Effect { at, id: id.into() })).collect()
}

pub fn build_montage(words: &[Word], speech: &[Interval], media: &Media, settings: &Settings, edits: &[Section], keep: &[f64]) -> Montage {
    let sections = sections(edits, media.duration);
    let removed = removed_spans(words, speech, media.duration);
    let mut silences = silences(speech, media.duration, settings, keep);
    let mut clips = arrange(&kept(&silences, &removed, media.duration), &sections, media.duration, media.fps);
    // Las que caen dentro de una frase quitada se van con ella: no hay nada que decidir.
    silences.retain(|s| !removed.iter().any(|r| r.start <= s.start && r.end >= s.end));
    let canvas = frame(&mut clips, &sections, media, settings.format);
    let mut captions = build_captions(words, &clips, &sections, &settings.style);
    captions::place(&mut captions, canvas, &settings.style);
    let sounds = effects(&captions, settings);
    Montage {
        canvas,
        duration: total_duration(&clips),
        captions: if settings.subtitles { captions } else { vec![] },
        clips,
        sounds,
        silences,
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
