# Cortex

Corta silencios y tomas repetidas, subtitula y exporta a CapCut Desktop o a MP4. Es un solo archivo para Windows 10/11 de
64 bits y todo corre en la computadora.

## Usar

Abre `Cortex.exe`. La primera vez descarga el modelo de voz (1,1 GB, o 574 MB si eliges la transcripción rápida); después funciona sin internet.
Si Windows avisa de que no reconoce el programa, pulsa **Más información** y **Ejecutar de todas formas**: no está firmado.

Los proyectos, el modelo y FFmpeg se guardan en `%LOCALAPPDATA%\Cortex`. Para quitar todo rastro, borra esa carpeta y el `.exe`.

### Los tres pasos

1. **Cortes.** Cuánto dura ahora y cuánto se quitó. Cada silencio, cada toma repetida y cada muletilla se puede oír y recuperar; en las
   repeticiones se elige qué toma se queda. «Ajuste fino» cambia la pausa mínima y el respiro. Si la transcripción salió mal, desde aquí
   se repite con otro idioma o con los nombres difíciles escritos. «Voz de estudio» quita el ruido, realza la voz y deja el volumen parejo;
   cada cosa se puede elegir por separado. «Quitar ruido: Máxima» quita también el eco con la tarjeta gráfica; tarda más, y se guarda para no repetirla.
2. **Estilo.** Un estilo de partida con su muestra, palabras destacadas, fuentes, colores, tamaño, movimiento y sonidos. Los estilos
   propios se guardan con un nombre. El subtítulo se coloca arrastrándolo sobre el video.
3. **Exportar.** La forma (original, 9:16, 1:1 o 16:9), el nombre y el resultado: proyecto de CapCut, MP4 o
   subtítulos SRT.

En «Nombres», antes de abrir el video, escribe las marcas y los apellidos que dices: así salen bien en los subtítulos.

### Quitar, mover y girar partes del video

Arrastra sobre la onda para elegir una parte y pulsa «Quitar» (o Supr). Los bordes de lo elegido se pueden ajustar. S divide el
video en el cursor y deja elegido el trozo más corto; un clic elige otro. Una sección se mueve arrastrando su franja numerada.
R gira lo elegido o, si no hay nada elegido, todo el video.

### Fuentes, colores y sonidos propios

- **Fuentes.** La lista muestra las de Windows, cada una con su letra, y las que importes (TTF, OTF o TTC) sin tener que instalarlas. La estrella
  la pone arriba, en «Favoritas». «Sin tildes» avisa de las que no tienen todas las letras del español.
- **Colores.** Al pulsar un color se abre su paleta: el selector, el código (`#ff9a3d`) y los favoritos, que sirven para todos los colores.
- **Sonidos.** Suenan con las palabras destacadas y se van turnando. «Añadir desde un archivo» acepta audio o video; Cortex quita el silencio
  del principio, lo deja al volumen de los demás y usa como mucho 8 segundos. Desde el guion, cada palabra puede llevar uno concreto o ninguno.

Las fuentes y los sonidos también se añaden soltando sus archivos en la ventana.

### Trabajar con el texto

Elige palabras con un clic o arrastrando: sobre ellas aparece un menú para quitarlas, destacarlas, corregirlas o añadir otras.
Un doble clic corrige directamente. Quitar palabras quita también su parte del video; corregir y añadir solo cambia el subtítulo.

### Estilos de subtítulos

Los diez estilos son puntos de partida: fuentes, tamaños, colores, brillo, desenfoque, entrada, salida
y ritmo se pueden cambiar. La vista previa y el MP4 usan las mismas cuentas. CapCut recibe el texto, el lugar y el movimiento, pero no
el brillo, el desenfoque, las transparencias ni el color de «Karaoke».

### Unir varios videos

Abre o suelta varios videos a la vez y elige el orden. Cortex los une en uno y lo trata como cualquier otro: silencios, tomas
repetidas, muletillas y subtítulos. Pueden tener tamaños y velocidades distintos; lo que no llena el cuadro lleva bandas negras.
El video unido se guarda en la carpeta del proyecto y se borra al quitarlo de la lista.

## Compilar

Hace falta Node 22, Rust, Visual Studio Build Tools 2022 (C++), CMake, LLVM y el SDK de Vulkan
(`winget install KhronosGroup.VulkanSDK`). Copia un `ffmpeg.exe` estático con libx264,
libass y zimg (el «essentials» de gyan.dev sirve) en `src-tauri/bin/`, y ahí mismo, con el nombre `voz.onnx`, el
modelo [dpdfnet2_48khz_hr](https://huggingface.co/Ceva-IP/DPDFNet/tree/main/onnx) y, como `maxima.safetensors`, el
[RE-USE](https://huggingface.co/nvidia/NVIDIA-NemotronLabs-RE-USE) de NVIDIA (`model.safetensors`).

```powershell
npm install
npm run build
```

El resultado queda en `Cortex.exe`, en esta carpeta. Para desarrollar, `npm run dev`; para las pruebas, `npm test`.

## Publicar una versión

GitHub Actions compila cada cambio en `main`. Para publicar en Releases, sube la versión en `package.json`, `src-tauri/Cargo.toml`
y `src-tauri/tauri.conf.json`, guarda el cambio y crea la etiqueta con el mismo número:

```powershell
git push origin main
git tag v0.3.0
git push origin v0.3.0
```

La etiqueta espera a que termine la compilación de `main` y publica ese mismo `Cortex.exe`, sin compilar otra vez.

## Dónde está cada cosa

| Archivo | Qué hace |
|---|---|
| `src-tauri/src/ffmpeg.rs` | FFmpeg incluido: lectura, vista previa y audio |
| `src-tauri/src/speech.rs` | Detecta la voz y los silencios |
| `src-tauri/src/clean.rs` | Separa la voz del ruido con la red DPDFNet |
| `src-tauri/src/deep.rs` | Limpieza máxima: quita ruido y eco con la red RE-USE en la tarjeta gráfica (programas en `src-tauri/shaders`) |
| `src-tauri/src/voice.rs` | Limpia, realza y nivela la voz |
| `src-tauri/src/fonts.rs` | Fuentes de Windows e importadas |
| `src-tauri/src/sfx.rs` | Sonidos de Cortex y propios |
| `src-tauri/src/whisper.rs` | Descarga el modelo y transcribe |
| `src-tauri/src/gpu.rs` | Elige la tarjeta gráfica para transcribir y para el video |
| `src-tauri/src/names.rs` | Escribe bien los nombres y marcas que se le indican |
| `src-tauri/src/fillers.rs` | Encuentra muletillas y titubeos |
| `src-tauri/src/captions.rs` | Diseño y movimiento de los subtítulos (repetido en `ui/src/captions.ts`) |
| `src-tauri/src/join.rs` | Une varios videos en uno |
| `src-tauri/src/update.rs` | Busca e instala la última versión publicada |
| `src-tauri/src/repeats.rs` | Encuentra tomas repetidas y conserva la última |
| `src-tauri/src/timeline.rs` | Cortes, subtítulos y destacados |
| `src-tauri/src/capcut.rs` | Proyecto editable de CapCut |
| `src-tauri/src/render.rs` | MP4 terminado |
| `src-tauri/src/app.rs` | Órdenes que usa la ventana |
| `ui/src` | Interfaz en React; sus reglas están en `DESIGN.md` |

`cargo run --release --example medir -- video.mp4 salida.mp4` recorre el motor completo sin abrir la ventana.

## Tarjeta gráfica

Cortex transcribe con la tarjeta gráfica (Vulkan 1.2: NVIDIA, AMD o Intel) y crea los videos con su codificador. Si hay
dos, transcribe con la dedicada. La limpieza máxima de la voz usa Direct3D 11 y sí necesita una tarjeta; con las integradas en el procesador tarda mucho más. Si no hay ninguna compatible, usa el procesador. Mientras trabaja, la ventana dice cuál usa.

## Límites conocidos

- El formato de CapCut no es público. Se sigue la estructura documentada por
  [pyCapCut](https://github.com/GuanYixuan/pyCapCut) y puede cambiar con una actualización.
- El tamaño del texto en CapCut puede variar un poco respecto a la vista previa: usa su propia unidad.
- La limpieza de ruido deja solo la voz: también quita la música. No separa a otras personas que hablen de fondo, y solo «Máxima» quita bien el eco.
- CapCut busca las fuentes importadas en la carpeta de datos de Cortex: si la borras o abres el proyecto en otra computadora, usará otra.
- Los silencios se detectan por volumen: con música de fondo alta se encuentran menos pausas.
- Necesita un procesador con AVX2 (2013 en adelante).

FFmpeg se distribuye bajo GPL; los avisos están en `src-tauri/licencias.txt` y en **Opciones > Acerca de Cortex**.
