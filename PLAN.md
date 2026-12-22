# Cortex de escritorio: plan

Estado: pendiente de aprobación. Fecha: 2026-12-21.

## Resultado

Un solo `Cortex.exe` portable para Windows 10/11 de 64 bits, de unos 60 MB. Se abre con doble clic, sin instalar nada.
La primera vez descarga el modelo de voz (574 MB) y desde entonces funciona sin internet.

## Decisiones tomadas

| Tema | Decisión |
|---|---|
| Nombre | Cortex |
| Ventana | Mesa de edición: guion, video, ajustes y línea de tiempo a la vista |
| Tema | Oscuro y claro; sigue a Windows y se puede cambiar |
| Tecnología | Tauri 2, motor en Rust, interfaz en React + TypeScript |
| Transcripción | Whisper large-v3-turbo (`q5_0`), descargado en el primer uso |
| Función nueva | Exportar MP4 con subtítulos, sin necesitar CapCut |
| Fuera de esta versión | Mac, galería de estilos, sonidos y fuentes propios, cola de videos |

## Diseño

### Qué se toma de cada skill

Se aplican sus reglas a través de `DESIGN.md`. No se instalan: sus reglas son texto y no hace falta ejecutar código de terceros.

- **Native Feel:** la lista de 75 puntos, filtrada a los que aplican en Windows. Sin destello blanco al abrir, posición de
  ventana recordada, una sola instancia, diálogos de archivo del sistema, sin cursor de mano ni texto seleccionable en
  controles, foco visible, todo accesible por teclado.
- **Impeccable:** modo herramienta: primero producto claro, y una sola seña de identidad. Contraste AA, iconos de una
  misma familia, sin tarjetas anidadas, brillos ni degradados decorativos.
- **Desktop Taste:** objeto principal y acción principal siempre a la vista; estados distintos para seleccionado, activo,
  foco y puntero encima; pruebas con guiones vacíos, cortos y muy largos.
- **Tauri UI/UX:** paneles que conservan su estado, escalado DPI y tema mediante tokens.

### Identidad

El guion es el objeto principal y se edita como un montador con papel: **lápiz rojo** para lo cortado y **marcador
amarillo** para lo destacado. Esos dos colores se reservan para ese significado, tanto en el guion como en la línea de
tiempo. El resto es neutro. El foco y la selección usan el color de acento de Windows, y el texto, Segoe UI Variable.

### Ventana

- Barra de título de Windows, para conservar el ajuste de ventanas y los gestos del sistema.
- Barra de herramientas: abrir, deshacer/rehacer, Cortar | Destacar | Corregir, exportar.
- Guion a la izquierda; video y ajustes a la derecha; línea de tiempo abajo. Separadores arrastrables que se recuerdan.
- Barra de estado: duración antes y después, clips, subtítulos y progreso de tareas.
- Inicio: proyectos recientes y zona para arrastrar un video. El video no se copia: se usa desde donde está.
- Menú contextual en palabras y frases.

### Teclado

`Espacio` reproducir · `Ctrl+O` abrir · `Ctrl+E` exportar · `Ctrl+Z / Ctrl+Y` deshacer y rehacer · `1 2 3` herramienta ·
flechas para moverse por el guion · `Supr` cortar o recuperar · `Ctrl+F` buscar · `Esc` cancelar.

## Fases

1. **Base.** Instalar herramientas, crear el proyecto Tauri y compilar un `.exe` vacío. Medir ya si Whisper turbo compila
   y cuánto tarda en este equipo.
2. **Motor en Rust.** Audio, silencios, repeticiones, línea de tiempo, sonidos y CapCut. Se trasladan las 12 pruebas y se
   compara la salida con la versión TypeScript usando el mismo video.
3. **Transcripción.** Descarga con progreso, reanudación, verificación SHA-256 y cancelación. Si turbo en procesador tarda
   más que la duración del video, se añade aceleración por tarjeta gráfica (Vulkan) con retorno automático al procesador.
4. **Diseño.** Escribir `DESIGN.md` con tokens, componentes, estados y teclado.
5. **Interfaz en React.** La mesa de edición completa, en ambos temas, con estados de carga, error y vacío.
6. **Exportar MP4.** Cortes, subtítulos, destacados y sonidos en un archivo final, con progreso y cancelación.
7. **Auditoría visual.** Lista filtrada de Native Feel e Impeccable, con capturas de la app real a varios tamaños y al
   100 %, 150 % y 200 % de escala. Corregir lo encontrado.
8. **Entrega.** `Cortex.exe` probado sin acceso al Node, FFmpeg ni modelo de este equipo. Retirar el código anterior
   solo entonces, y escribir una guía corta para quien lo reciba.

## Cómo sabremos que está listo

- Las pruebas pasan y el video de prueba da los mismos cortes que la versión actual.
- El `.exe` se abre desde una carpeta vacía y completa el recorrido: abrir, corregir, exportar MP4 y exportar a CapCut.
- El MP4 exportado dura lo previsto y sus subtítulos coinciden con la voz.
- Un proyecto exportado se abre en CapCut Desktop. **Requiere que CapCut esté instalado en este equipo.**

## Riesgos

- **CapCut:** su formato no es público y aún no se ha probado en la aplicación real. Conviene hacerlo en la fase 2.
- **Velocidad de turbo:** es un modelo mucho mayor que small. La fase 1 lo mide antes de construir encima.
- **Aviso de Windows:** el `.exe` no va firmado, así que SmartScreen puede mostrar una advertencia.
- **WebView2:** viene con Windows 11 y con casi todos los Windows 10. Si falta, la app mostrará cómo instalarlo.
- **Archivos en disco:** el `.exe` guarda el modelo, FFmpeg y los proyectos en `%LOCALAPPDATA%\Cortex`.
- **Licencia:** el FFmpeg incluido es GPL. Al compartir la app hay que acompañarla de su licencia y del enlace a su código.

## Descargas que se autorizan al aprobar

| Qué | Origen | Tamaño aproximado |
|---|---|---|
| Rust (rustup) | rust-lang.org, con winget | cientos de MB |
| Visual Studio Build Tools 2022, C++ | Microsoft, con winget; acepta su licencia y pide administrador | varios GB |
| CMake | cmake.org, con winget | 50 MB |
| LLVM (lo usa el enlace con Whisper) | llvm.org, con winget | cientos de MB |
| Whisper large-v3-turbo `q5_0` | huggingface.co/ggerganov/whisper.cpp | 574 MB |
| Librerías de Rust y npm del proyecto | crates.io y npmjs.com | cientos de MB |

Si hace falta Vulkan, su SDK se pedirá aparte.
