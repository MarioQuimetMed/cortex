//! Actualización del ejecutable portable desde GitHub Releases.
use crate::{ffmpeg::CANCELLED, model::Result};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

pub const RELEASES: &str = "https://github.com/MarioQuimetMed/cortex/releases";
const FILE: &str = "Cortex.exe";

fn agent(releases: &str, redirects: u32, limit: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(releases.starts_with("https://"))
        .max_redirects(redirects)
        .max_redirects_will_error(false)
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global(limit)
        .build()
        .into()
}
fn network(e: impl std::fmt::Display) -> String {
    format!("No se pudo consultar GitHub. Revisa tu conexión y reintenta. ({e})")
}

/// «v1.2.3» o «1.2.3» en números, para comparar: la 0.10 es posterior a la 0.9.
fn version(text: &str) -> Option<[u32; 3]> {
    let mut parts = text.trim_start_matches('v').split('.').map(|p| p.parse().ok());
    let found = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(found)
}

/// Versión publicada más reciente, si es posterior a la actual.
pub fn available(releases: &str, current: &str) -> Result<Option<String>> {
    // «/latest» redirige a la etiqueta: basta con leer adónde, sin gastar el cupo de la API.
    let response = agent(releases, 0, Some(Duration::from_secs(20))).get(format!("{releases}/latest")).call().map_err(network)?;
    let target = response.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or("");
    let latest = target.rsplit_once("/tag/v").map_or("", |(_, v)| v);
    Ok(version(latest).filter(|v| Some(*v) > version(current)).map(|_| latest.to_string()))
}

/// Descarga la versión, comprueba que llegó entera y la pone en el lugar de `exe`, aunque esté en marcha.
pub fn install(releases: &str, latest: &str, exe: &Path, cancel: &AtomicBool, mut progress: impl FnMut(f64)) -> Result<()> {
    let base = format!("{releases}/download/v{latest}/{FILE}");
    let agent = agent(releases, 5, None);
    let sum = agent.get(format!("{base}.sha256")).call().and_then(|r| r.into_body().read_to_string()).map_err(network)?;
    let expected = sum.split_whitespace().next().unwrap_or("").to_lowercase();

    let fresh = exe.with_extension("nueva");
    let disk = |e: std::io::Error| {
        format!("No se pudo escribir en la carpeta de Cortex ({e}). Muévelo a otra carpeta, como Documentos, o descárgalo de {releases}")
    };
    let result = (|| {
        let mut file = fs::File::create(&fresh).map_err(disk)?;
        let response = agent.get(&base).call().map_err(network)?;
        let total = response.headers().get("content-length").and_then(|l| l.to_str().ok()?.parse::<f64>().ok()).unwrap_or(1e8);
        let mut reader = response.into_body().into_reader();
        let (mut hash, mut buffer, mut done) = (Sha256::new(), vec![0u8; 1 << 18], 0.0);
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCELLED.into());
            }
            let n = reader.read(&mut buffer).map_err(network)?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(disk)?;
            done += n as f64;
            progress((done / total).min(1.0));
        }
        file.sync_all().map_err(disk)?;
        drop(file);
        if format!("{:x}", hash.finalize()) != expected {
            return Err("La actualización llegó dañada y no se instaló. Reintenta.".to_string());
        }
        // Windows no deja sobrescribir un programa abierto, pero sí cambiarle el nombre.
        let previous = exe.with_extension("anterior");
        let _ = fs::remove_file(&previous);
        fs::rename(exe, &previous).map_err(disk)?;
        fs::rename(&fresh, exe).map_err(|e| {
            let _ = fs::rename(&previous, exe);
            disk(e)
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(&fresh);
    }
    result
}

/// Borra lo que dejó una actualización. La versión anterior puede tardar un momento en cerrarse.
pub fn clean(exe: &Path) {
    let _ = fs::remove_file(exe.with_extension("nueva"));
    let previous = exe.with_extension("anterior");
    for _ in 0..20 {
        if !previous.exists() || fs::remove_file(&previous).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}
