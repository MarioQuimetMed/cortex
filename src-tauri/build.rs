use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

/// FFmpeg viaja comprimido dentro del ejecutable (105 MB -> ~33 MB).
fn main() {
    println!("cargo:rerun-if-changed=bin/ffmpeg.exe");
    let raw = fs::read("bin/ffmpeg.exe").expect("falta src-tauri/bin/ffmpeg.exe (ver README)");
    let level = if env::var("PROFILE").as_deref() == Ok("release") { 19 } else { 3 };
    // Comprimir tarda más de un minuto: se guarda junto al original y sirve mientras FFmpeg sea el mismo.
    let mut hash = DefaultHasher::new();
    raw.hash(&mut hash);
    let saved = format!("bin/ffmpeg-{:016x}-{level}.zst", hash.finish());
    let out = env::var("OUT_DIR").unwrap();
    if !Path::new(&saved).exists() {
        let packed = zstd::bulk::compress(&raw, level).expect("no se pudo comprimir FFmpeg");
        // Se escribe con otro nombre para que una compilación interrumpida no deje un archivo a medias.
        let partial = Path::new(&out).join("ffmpeg.part");
        fs::write(&partial, packed).unwrap();
        fs::rename(&partial, &saved).unwrap();
    }
    fs::copy(&saved, Path::new(&out).join("ffmpeg.zst")).unwrap();
    println!("cargo:rustc-env=FFMPEG_SIZE={}", raw.len());
    tauri_build::build();
}
