//! Detección de voz por energía, con un umbral que se adapta al ruido de cada grabación.
use crate::model::Interval;

pub const RATE: u32 = 16_000;
const HOP: usize = 160; // 10 ms

pub fn detect(pcm: &[f32]) -> Vec<Interval> {
    let frames = pcm.len() / HOP;
    if frames == 0 {
        return vec![];
    }
    let level: Vec<f64> = (0..frames)
        .map(|f| {
            let from = (f * HOP).saturating_sub(HOP / 2);
            let window = &pcm[from..(from + HOP * 2).min(pcm.len())];
            let energy: f64 = window.iter().map(|&s| s as f64 * s as f64).sum::<f64>() / window.len() as f64;
            (10.0 * (energy + 1e-10).log10()).max(-80.0)
        })
        .collect();
    let mut sorted = level.clone();
    sorted.sort_by(f64::total_cmp);
    let floor = sorted[frames / 10];
    let loud = sorted[frames * 95 / 100];
    if loud < -55.0 {
        return vec![]; // pista muda
    }
    if loud - floor < 8.0 {
        // Sin pausas distinguibles.
        return vec![Interval { start: 0.0, end: pcm.len() as f64 / RATE as f64 }];
    }
    let threshold = (floor + 5.0).max((floor + (loud - floor) * 0.4).min(loud - 12.0)).max(loud - 38.0);
    let hop = HOP as f64 / RATE as f64;
    let mut found: Vec<Interval> = vec![];
    for (f, _) in level.iter().enumerate().filter(|(_, l)| **l >= threshold) {
        let start = f as f64 * hop;
        match found.last_mut() {
            Some(last) if start - last.end < 0.12 => last.end = start + hop,
            _ => found.push(Interval { start, end: start + hop }),
        }
    }
    found.retain(|i| i.end - i.start >= 0.08); // descarta clics
    found
}

/// Como `detect`, pero cada video unido se mide por su cuenta: el umbral de uno ruidoso no debe tapar la voz de otro.
/// `starts` son los segundos en que empieza cada uno.
pub fn detect_parts(pcm: &[f32], starts: &[f64]) -> Vec<Interval> {
    let sample = |s: f64| ((s * RATE as f64).round() as usize).min(pcm.len());
    let mut found = vec![];
    for (i, &start) in starts.iter().enumerate() {
        let end = starts.get(i + 1).map_or(pcm.len(), |&next| sample(next));
        found.extend(detect(&pcm[sample(start)..end]).into_iter().map(|s| Interval { start: s.start + start, end: s.end + start }));
    }
    found
}

/// Tramos para Whisper: se separan en cada pausa y no pasan de 28 s.
pub fn transcription_spans(speech: &[Interval]) -> Vec<Interval> {
    let mut spans: Vec<Interval> = vec![];
    for s in speech {
        let mut start = s.start;
        while start < s.end {
            let end = s.end.min(start + 28.0);
            match spans.last_mut() {
                Some(last) if start - last.end < 0.45 && end - last.start <= 28.0 => last.end = end,
                _ => spans.push(Interval { start, end }),
            }
            start += 28.0;
        }
    }
    spans.retain(|s| s.end - s.start >= 0.2);
    spans
}

/// Junta tramos seguidos mientras quepan en los 28 s que Whisper oye de una vez.
pub fn windows(spans: &[Interval]) -> Vec<&[Interval]> {
    let (mut found, mut from) = (vec![], 0);
    for i in 1..=spans.len() {
        if i == spans.len() || spans[i].end - spans[from].start > 28.0 {
            found.push(&spans[from..i]);
            from = i;
        }
    }
    found
}

pub fn waveform(pcm: &[f32], points: usize) -> Vec<f32> {
    let step = pcm.len().div_ceil(points).max(1);
    let peaks: Vec<f32> = pcm.chunks(step).map(|c| c.iter().fold(0.0, |m: f32, s| m.max(s.abs()))).collect();
    let max = peaks.iter().fold(0.0, |m: f32, p| m.max(*p)).max(1e-6);
    peaks.iter().map(|p| (p / max * 100.0).round() / 100.0).collect()
}
