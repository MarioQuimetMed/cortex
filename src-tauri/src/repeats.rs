//! Encuentra tomas repetidas y conserva la última.
use crate::model::*;
use crate::timeline::ends_sentence;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

const PHRASE_PAUSE: f64 = 0.45;
const MAX_RETAKE_WORDS: usize = 60;
const MAX_GAP_SECONDS: f64 = 12.0;

#[derive(Clone, Debug)]
pub struct RawWord {
    pub text: String,
    pub start: f64,
    pub end: f64,
}

/// Reparte las palabras entre los tramos de voz: cada una va al más cercano, sin volver atrás.
pub fn by_span(texts: Vec<(String, f64)>, spans: &[Interval]) -> Vec<Vec<(String, f64)>> {
    let mut found = vec![vec![]; spans.len()];
    let mut at = 0;
    for (text, time) in texts {
        while at + 1 < spans.len() && time - spans[at].end > spans[at + 1].start - time {
            at += 1;
        }
        found[at].push((text, time));
    }
    found
}

/// Da principio y fin a las palabras de un tramo. La primera empieza con él.
pub fn place(texts: &[(String, f64)], span: &Interval, speech: &[Interval]) -> Vec<RawWord> {
    // Whisper a veces sitúa las últimas palabras cuando ya hay silencio: se les hace un hueco mínimo antes del final.
    let least = (0.08f64).min((span.end - span.start) / texts.len().max(1) as f64);
    let mut starts: Vec<f64> = texts.iter().map(|(_, time)| *time).collect();
    for i in 0..starts.len() {
        starts[i] = if i == 0 { span.start } else { starts[i].max(starts[i - 1] + least) };
    }
    let mut limit = span.end;
    for start in starts.iter_mut().rev() {
        *start = start.min(limit - least).max(span.start);
        limit = *start;
    }
    let word = |(i, (text, _)): (usize, &(String, f64))| {
        let start = starts[i];
        let next = starts.get(i + 1).copied().unwrap_or(span.end);
        // La palabra termina donde empieza el silencio, si lo hay antes de la siguiente.
        let end = speech.iter().map(|s| s.end).find(|e| *e > start + 0.05 && *e < next).unwrap_or(next);
        RawWord { text: text.clone(), start, end }
    };
    texts.iter().enumerate().map(word).collect()
}

/// Agrupa las palabras en frases, por pausas y por puntuación.
pub fn to_words(raw: Vec<RawWord>, span_starts: &[f64]) -> Vec<Word> {
    let mut words: Vec<Word> = vec![];
    for (id, w) in raw.into_iter().enumerate() {
        let phrase = words.last().map_or(0, |prev| {
            let new_span = span_starts.iter().any(|&s| s > prev.start && s <= w.start);
            prev.phrase + usize::from(new_span || w.start - prev.end >= PHRASE_PAUSE || ends_sentence(&prev.text))
        });
        words.push(Word { id, phrase, text: w.text, start: w.start, end: w.end, cut: None, highlight: false });
    }
    words
}

pub fn normalize(text: &str) -> String {
    text.nfd().filter(|c| !is_combining_mark(*c) && c.is_alphanumeric()).collect::<String>().to_lowercase()
}

/// Palabras en común, en orden, entre dos tomas. La última puede haber quedado a medias.
fn common_words(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0; b.len() + 1];
    for (i, word) in a.iter().enumerate() {
        let mut next = vec![0; b.len() + 1];
        for (j, other) in b.iter().enumerate() {
            let same = word == other || (i + 1 == a.len() && word.chars().count() >= 2 && other.starts_with(word.as_str()));
            next[j + 1] = if same { row[j] + 1 } else { row[j + 1].max(next[j]) };
        }
        row = next;
    }
    row[b.len()]
}

/// En cada posible reinicio compara las N palabras anteriores con las siguientes y elige el N que mejor encaja.
/// Las muletillas ya marcadas no cuentan: «quiero que, eh, quiero que veas» también es una repetición.
pub fn mark_repeats(all: &mut [Word]) {
    let mut words: Vec<&mut Word> = all.iter_mut().filter(|w| w.cut != Some(CutReason::Filler)).collect();
    let tokens: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
    let len = tokens.len();
    for k in 1..len {
        let phrase_start = words[k].phrase != words[k - 1].phrase;
        let mut best = (0i64, 0usize);
        for n in 1..=k.min(MAX_RETAKE_WORDS) {
            let start = k - n;
            if words[k].start - words[start].start > MAX_GAP_SECONDS + n as f64 * 0.6 {
                break;
            }
            if tokens[start].is_empty() || tokens[start] != tokens[k] {
                continue;
            }
            let a = &tokens[start..k];
            let (accepted, matches) = if phrase_start {
                let matches = common_words(a, &tokens[k..len.min(k + n + 3)]);
                let ratio = matches as f64 / n as f64;
                // "No es caro. No es difícil." es un recurso retórico, no una repetición.
                (n > 1 && if n <= 5 { ratio > 0.8 } else { ratio >= 0.7 }, matches)
            } else {
                // Dentro de una frase solo cuenta un tartamudeo exacto de dos o más palabras.
                (n >= 2 && k + n <= len && a == &tokens[k..k + n], n)
            };
            let score = matches as i64 - 2 * (n - matches.min(n)) as i64;
            if accepted && score > best.0 {
                best = (score, n);
            }
        }
        for w in &mut words[k - best.1..k] {
            w.cut = Some(CutReason::Repeat);
        }
    }
}
