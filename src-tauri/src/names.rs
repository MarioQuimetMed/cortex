//! Nombres y marcas que Whisper no conoce: se le dan como pista y luego se escriben tal como se pidió.
use crate::repeats::{normalize, RawWord};

fn list(names: &str) -> Vec<&str> {
    names.split([',', ';', '\n']).map(str::trim).filter(|n| !normalize(n).is_empty()).take(40).collect()
}

/// Whisper solo recuerda unas 200 piezas de texto: con más, se olvidaría del resto de la guía.
pub fn prompt(names: &str) -> String {
    let mut text = String::new();
    for name in list(names) {
        if text.chars().count() + name.chars().count() > 300 {
            break;
        }
        text += if text.is_empty() { "" } else { ", " };
        text += name;
    }
    if text.is_empty() { text } else { text + "." }
}

/// «capcut» y «cap cut» pasan a «CapCut», con la puntuación que llevaran. Solo si suenan igual letra por letra: ante la duda no toca nada.
pub fn apply(words: Vec<RawWord>, names: &str) -> Vec<RawWord> {
    let names: Vec<(Vec<&str>, String)> = list(names).into_iter().map(|n| (n.split_whitespace().collect(), normalize(n))).collect();
    let mut done: Vec<RawWord> = vec![];
    let mut i = 0;
    while i < words.len() {
        let close = |n: usize| {
            i + n <= words.len()
                && words[i..i + n].windows(2).all(|w| w[1].start - w[0].end < 0.45 && w[0].text.ends_with(char::is_alphanumeric))
        };
        let same = |n: usize, plain: &str| words[i..i + n].iter().map(|w| normalize(&w.text)).collect::<String>() == plain;
        let found = names.iter().find_map(|(parts, plain)| {
            // Un nombre de una palabra puede venir partido; uno de varias tiene que traerlas todas.
            let sizes = if parts.len() == 1 { 1..=3 } else { parts.len()..=parts.len() };
            sizes.into_iter().find(|n| close(*n) && same(*n, plain)).map(|n| (parts, n))
        });
        let Some((parts, n)) = found else {
            done.push(words[i].clone());
            i += 1;
            continue;
        };
        let (first, last) = (&words[i], &words[i + n - 1]);
        let open: String = first.text.chars().take_while(|c| !c.is_alphanumeric()).collect();
        let close: String = last.text.chars().rev().take_while(|c| !c.is_alphanumeric()).collect::<Vec<_>>().into_iter().rev().collect();
        for (p, part) in parts.iter().enumerate() {
            let (a, b) = if parts.len() == 1 { (first, last) } else { (&words[i + p], &words[i + p]) };
            let text = format!("{}{part}{}", if p == 0 { &open } else { "" }, if p + 1 == parts.len() { &close } else { "" });
            done.push(RawWord { text, start: a.start, end: b.end });
        }
        i += n;
    }
    done
}
