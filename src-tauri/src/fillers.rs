//! Encuentra muletillas y titubeos. Ante la duda no corta: «este video» no es lo mismo que «este, eh, el video».
use crate::{model::*, repeats::normalize};
use regex::Regex;

/// Sonidos sin significado, por idioma: en portugués «um» y «em» son palabras corrientes.
fn sounds(language: &str) -> Regex {
    Regex::new(match language {
        "pt" => "^(e+h+|m{2,}|h+u*m+|a+h+n+)$",
        _ => "^(e+h+|e+h*m+|m{2,}|h+u*m+|u+h+m*|u+m+)$",
    }).unwrap()
}

/// Expresiones que solo son muletilla cuando van sueltas, separadas por comas o pausas.
fn expressions(language: &str) -> &'static [&'static [&'static str]] {
    match language {
        "en" => &[&["like"], &["you", "know"], &["i", "mean"]],
        "pt" => &[&["tipo"], &["ou", "seja"], &["digamos"]],
        _ => &[&["este"], &["o", "sea"], &["digamos"]],
    }
}

/// Palabras que nadie repite a propósito («de de»), al contrario que «muy muy» o «no no».
const LINKS: &str = " a al con de del el en la las lo los mi para por que se si su un una y the to of and in my os um uma o e ";

/// Lo que Whisper debe esperar oír: sin esta guía se calla las muletillas y no se podrían cortar.
pub fn guide(language: &str) -> &'static str {
    match language {
        "en" => "So, um, today we're going to, uh, talk about, you know, a few things. I mean, um, it's important.",
        "pt" => "Bom, eh, hoje a gente vai, hum, falar de, tipo, várias coisas. Ou seja, eh, é importante.",
        "es" => "Bueno, eh, hoy vamos a, este, hablar de, mmm, varias cosas. O sea, eh, es importante.",
        _ => "",
    }
}

pub fn mark_fillers(words: &mut [Word], language: &str) {
    let sounds = sounds(language);
    let tokens: Vec<String> = words.iter().map(|w| normalize(&w.text)).collect();
    let len = words.len();
    let pause = |words: &[Word], i: usize| words[i].phrase != words[i - 1].phrase || words[i].start - words[i - 1].end >= 0.3;
    let mut i = 0;
    while i < len {
        let text = &words[i].text;
        // «¿eh?» es una pregunta; la «e» seguida de coma es un «eh» mal escrito, no la conjunción.
        let sound = (sounds.is_match(&tokens[i]) && !text.contains('?')) || (tokens[i] == "e" && text.ends_with(','));
        let mut size = usize::from(sound);
        if size == 0 && i + 1 < len && !pause(words, i + 1) && tokens[i] == tokens[i + 1] && LINKS.contains(&format!(" {} ", tokens[i])) {
            size = 1;
        }
        if size == 0 {
            let before = i == 0 || pause(words, i) || words[i - 1].text.ends_with([',', '.', ';', ':', '?', '!', '…']) || words[i - 1].cut == Some(CutReason::Filler);
            size = expressions(language).iter().find(|e| before && tokens[i..].iter().zip(**e).filter(|(a, b)| a == *b).count() == e.len()).map_or(0, |e| {
                let last = &words[i + e.len() - 1].text;
                let after = i + e.len();
                let hesitates = last.ends_with([',', '…']) || last.ends_with("...");
                let silent = after < len && pause(words, after) && !last.ends_with(['.', '?', '!']);
                if hesitates || silent { e.len() } else { 0 }
            });
        }
        for w in &mut words[i..i + size] {
            w.cut = w.cut.or(Some(CutReason::Filler));
        }
        i += size.max(1);
    }
}
