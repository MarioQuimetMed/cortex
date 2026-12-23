# Diseño de Cortex

Fuente de verdad de la interfaz. Los valores viven en `ui/src/styles.css`; aquí se explica por qué.

## Idea

Montar un video hablado es editar un texto. **El guion es el objeto principal** y se marca como lo haría un montador en papel:
el lápiz rojo tacha lo que se corta y el marcador amarillo señala lo que se destaca. Es la única seña de identidad; todo lo
demás es una herramienta sobria que se aparta.

Quién la usa: alguien que graba o edita videos cortos, varias veces por semana, sentado frente a una pantalla.
Su recorrido: abrir, revisar lo que la app ya decidió, darle estilo y exportar.

## Reglas

1. **Rojo significa cortado y amarillo significa destacado**, en el guion y en la línea de tiempo. No se usan para nada más.
   Los errores llevan icono y texto, no un fondo rojo.
2. El foco y los controles activos usan el color de énfasis de Windows.
3. Guion, video y línea de tiempo están siempre a la vista. Solo los ajustes cambian, en tres pasos que siguen el recorrido:
   **1 Cortes**, **2 Estilo** y **3 Exportar**. Guían a quien empieza, pero no obligan: se puede saltar a cualquiera en todo momento.
4. Todo cambio se ve al instante y se puede deshacer. Solo se pide confirmación para quitar un proyecto.
5. Lo que la app decide sola se puede oír, ver y cambiar en el paso 1: cada silencio, cada toma repetida y cada muletilla.
6. Los controles nombran su acción. Los errores dicen qué pasó y qué hacer.

No se usan: tarjetas dentro de tarjetas, degradados, brillos, sombras decorativas, emojis como iconos, cursor de mano,
transiciones entre pantallas ni ventanas emergentes dibujadas en HTML. La excepción son las acciones de lo elegido, que van a su lado.

Primero se elige y después se actúa, igual en el guion que en la línea de tiempo: no hay herramientas ni modos, y un clic nunca corta.

## Color

| Token | Oscuro | Claro | Uso |
|---|---|---|---|
| `--bg` | `#1b1f23` | `#e4e8eb` | Fondo de la ventana y separadores |
| `--panel` | `#24292e` | `#f3f5f6` | Paneles y barras |
| `--sheet` | `#2b3136` | `#ffffff` | Guion y campos |
| `--line` | `#3b4349` | `#cdd4d9` | Bordes |
| `--ink` | `#eceff1` | `#1a2126` | Texto |
| `--soft` | `#a5b0b8` | `#54616a` | Texto secundario |
| `--pencil` | `#ff7a7d` | `#c1272d` | Cortado |
| `--marker` | `#e8c534` | `#ffdf4d` | Destacado (texto `#1a2126` encima) |
| `--accent` | de Windows | de Windows | Foco, selección, controles activos |

Todo texto cumple contraste AA (4,5:1) sobre su fondo.

## Tipografía

Segoe UI Variable, la fuente de Windows. Interfaz 13 px, secundario 12 px, guion 17 px con interlineado 1,65, inicio 22 px.
Las cifras que cambian usan ancho fijo. En la lista de fuentes, cada nombre se escribe con la suya. El tamaño del guion es mayor a propósito: es lo que se lee.

## Medidas

Espaciado 4, 8, 12, 16 y 24. Radio 4 en controles y 0 en paneles, que van unidos por separadores de 5 px arrastrables.
Desde 980 px de ancho los ajustes tienen su propia columna entre el guion y el video; con menos, van debajo del video.
Controles de 28 px de alto. Ventana mínima 860 × 560.

## Estados

| Estado | Cómo se ve |
|---|---|
| Puntero encima | Fondo ligeramente más claro u oscuro |
| Foco de teclado | Anillo de 2 px del color de énfasis |
| Seleccionado | Fondo del color de énfasis al 28 % |
| Activo (herramienta) | Fondo sólido del color de énfasis |
| Deshabilitado | 45 % de opacidad |
| Cortado | Texto atenuado y tachado en rojo |
| Destacado | Fondo amarillo |
| En reproducción | Subrayado del color de énfasis |

Cada vista contempla carga (con progreso y cancelar), vacío (qué hacer) y error (qué pasó y cómo seguir).

## Movimiento

Solo el de los subtítulos en la vista previa, porque es contenido. La interfaz cambia sin transiciones.
Se ven aunque Windows tenga las animaciones desactivadas: así saldrán en el video.

## Convenciones de Windows

- Barra de título del sistema, con su mismo tema. La ventana recuerda tamaño y posición y no se muestra hasta estar lista.
- Una sola instancia. Abrir y guardar con los diálogos de Windows. Menús nativos, también con el botón derecho.
- Se puede soltar un video en la ventana o sobre el icono del programa; en la ventana, también fuentes y sonidos.

## Teclado

| Tecla | Acción |
|---|---|
| `Espacio` | Reproducir o pausar |
| `Ctrl+O` | Abrir video |
| `Ctrl+E` | Ir al paso de exportar |
| `Ctrl+Z`, `Ctrl+Y` | Deshacer, rehacer |
| Flechas | Moverse por el guion; con `Mayús`, ampliar la selección |
| `Intro` | Corregir lo elegido en el guion |
| `D` | Destacar |
| `+` | Añadir una palabra después |
| `Supr` | Quitar o recuperar lo elegido |
| `S` | Dividir en el cursor |
| `R` | Girar; con `Mayús`, a la izquierda |
| `Mayús` + flechas, en la línea de tiempo | Elegir una parte |
| `Ctrl+F` | Buscar en el guion |
| `Esc` | Cerrar, cancelar o deseleccionar |
| `Ctrl` + rueda | Acercar la línea de tiempo |
