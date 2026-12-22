use std::{env, fs, path::Path};

/// FFmpeg viaja comprimido dentro del ejecutable (105 MB -> ~33 MB).
fn main() {
    println!("cargo:rerun-if-changed=bin/ffmpeg.exe");
    let raw = fs::read("bin/ffmpeg.exe").expect("falta src-tauri/bin/ffmpeg.exe (ver README)");
    let level = if env::var("PROFILE").as_deref() == Ok("release") { 19 } else { 3 };
    let packed = zstd::bulk::compress(&raw, level).expect("no se pudo comprimir FFmpeg");
    let out = env::var("OUT_DIR").unwrap();
    fs::write(Path::new(&out).join("ffmpeg.zst"), packed).unwrap();
    println!("cargo:rustc-env=FFMPEG_SIZE={}", raw.len());
    tauri_build::build();
}
