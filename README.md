# Cortex

Corta silencios y tomas repetidas, subtitula y exporta a CapCut Desktop o a MP4. Es un solo archivo para Windows 10/11 de
64 bits y todo corre en la computadora.

## Usar

Abre `Cortex.exe`. La primera vez descarga el modelo de voz (574 MB); después funciona sin internet.
Si Windows avisa de que no reconoce el programa, pulsa **Más información** y **Ejecutar de todas formas**: no está firmado.

Los proyectos, el modelo y FFmpeg se guardan en `%LOCALAPPDATA%\Cortex`. Para quitar todo rastro, borra esa carpeta y el `.exe`.

## Compilar

Hace falta Node 22, Rust, Visual Studio Build Tools 2022 (C++), CMake y LLVM. Copia un `ffmpeg.exe` estático con libx264,
libass y zimg (el «essentials» de gyan.dev sirve) en `src-tauri/bin/`. En la primera compilación, si no encuentra LLVM,
define `LIBCLANG_PATH` como `C:\Program Files\LLVM\bin`.

```powershell
npm install
npm run build
```

El resultado queda en `src-tauri/target/release/cortex.exe`. Para desarrollar, `npm run dev`; para las pruebas, `npm test`.

## Dónde está cada cosa

| Archivo | Qué hace |
|---|---|
| `src-tauri/src/ffmpeg.rs` | FFmpeg incluido: lectura, vista previa y audio |
| `src-tauri/src/speech.rs` | Detecta la voz y los silencios |
| `src-tauri/src/whisper.rs` | Descarga el modelo y transcribe |
| `src-tauri/src/repeats.rs` | Encuentra tomas repetidas y conserva la última |
| `src-tauri/src/timeline.rs` | Cortes, subtítulos y destacados |
| `src-tauri/src/capcut.rs` | Proyecto editable de CapCut |
| `src-tauri/src/render.rs` | MP4 terminado |
| `src-tauri/src/app.rs` | Órdenes que usa la ventana |
| `ui/src` | Interfaz en React; sus reglas están en `DESIGN.md` |

`cargo run --release --example medir -- video.mp4 salida.mp4` recorre el motor completo sin abrir la ventana.

## Límites conocidos

- El formato de CapCut no es público. Se sigue la estructura documentada por
  [pyCapCut](https://github.com/GuanYixuan/pyCapCut) y puede cambiar con una actualización.
- El tamaño del texto en CapCut puede variar un poco respecto a la vista previa: usa su propia unidad.
- Los silencios se detectan por volumen: con música de fondo alta se encuentran menos pausas.
- Necesita un procesador con AVX2 (2013 en adelante).

FFmpeg se distribuye bajo GPL; los avisos están en `src-tauri/licencias.txt` y en **Opciones > Acerca de Cortex**.
