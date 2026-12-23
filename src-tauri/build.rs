use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
    process::Command,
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
    shaders(Path::new(&out));
    tauri_build::build();
}

/// Compila los programas de la tarjeta gráfica (src/deep.rs) con el fxc del SDK de Windows, que ya hace falta para enlazar.
fn shaders(out: &Path) {
    println!("cargo:rerun-if-changed=shaders");
    let kits = Path::new(&env::var_os("ProgramFiles(x86)").expect("solo se compila en Windows")).join("Windows Kits/10/bin");
    let fxc = fs::read_dir(kits).into_iter().flatten().flatten().map(|e| e.path().join("x64/fxc.exe")).filter(|p| p.exists()).max();
    let fxc = fxc.expect("falta fxc.exe, del SDK de Windows (ver README)");
    let programs = ["conv", "linear", "linear_conv", "layer_norm", "norm_stats", "norm_apply", "scan"];
    std::thread::scope(|scope| {
        for name in programs {
            let mut command = Command::new(&fxc);
            command.args(["/nologo", "/T", "cs_5_0", "/WX"]);
            // Este es `linear` con la convolución de Mamba delante.
            let source = if name == "linear_conv" { command.args(["/D", "CAUSAL_CONV=1"]); "linear" } else { name };
            command.arg("/Fo").arg(out.join(name).with_extension("cso")).arg(format!("shaders/{source}.hlsl"));
            scope.spawn(move || {
                let result = command.output().expect("no se pudo ejecutar fxc");
                assert!(result.status.success(), "{name}: {}", String::from_utf8_lossy(&result.stderr));
            });
        }
    });
}
