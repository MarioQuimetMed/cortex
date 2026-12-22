//! Tarjeta gráfica: Vulkan para transcribir y el codificador del fabricante para el video.
//! Si el equipo no tiene una compatible, todo sigue funcionando con el procesador.
use crate::ffmpeg;
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    process::Stdio,
    sync::OnceLock,
};
use whisper_rs::whisper_rs_sys as sys;

type Proc = Option<unsafe extern "system" fn()>;
type GetProc = unsafe extern "system" fn(*mut c_void, *const c_char) -> Proc;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> Proc;
}

/// Finge un Vulkan 1.0: whisper.cpp exige 1.2, así que lo descarta y usa el procesador.
unsafe extern "system" fn outdated_version(version: *mut u32) -> i32 {
    *version = 1 << 22;
    0
}

/// Busca una función en el Vulkan del equipo, si lo tiene.
unsafe fn installed(name: &CStr) -> Proc {
    static MODULE: OnceLock<usize> = OnceLock::new();
    let module = *MODULE.get_or_init(|| {
        const SYSTEM32: u32 = 0x800;
        let dll: Vec<u16> = "vulkan-1.dll\0".encode_utf16().collect();
        LoadLibraryExW(dll.as_ptr(), std::ptr::null_mut(), SYSTEM32) as usize
    });
    if module == 0 { None } else { GetProcAddress(module as *mut c_void, name.as_ptr()) }
}

// Estas tres funciones sustituyen a las de `vulkan-1.lib`, las únicas que whisper.cpp enlaza. Con las originales,
// Cortex.exe ni siquiera abriría en un equipo sin `vulkan-1.dll`; estas la buscan al usarlas.

/// # Safety
/// La llama whisper.cpp con los argumentos que define Vulkan, y solo si encontró una tarjeta.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFeatures2(device: *mut c_void, features: *mut c_void) {
    static REAL: OnceLock<Proc> = OnceLock::new();
    let real = REAL.get_or_init(|| installed(c"vkGetPhysicalDeviceFeatures2")).expect("Vulkan 1.1");
    std::mem::transmute::<unsafe extern "system" fn(), unsafe extern "system" fn(*mut c_void, *mut c_void)>(real)(device, features)
}

/// # Safety
/// La llama whisper.cpp con los argumentos que define Vulkan, y solo si encontró una tarjeta.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn vkCmdCopyBuffer(commands: *mut c_void, from: u64, to: u64, count: u32, regions: *const c_void) {
    type Copy = unsafe extern "system" fn(*mut c_void, u64, u64, u32, *const c_void);
    static REAL: OnceLock<Proc> = OnceLock::new();
    let real = REAL.get_or_init(|| installed(c"vkCmdCopyBuffer")).expect("Vulkan 1.0");
    std::mem::transmute::<unsafe extern "system" fn(), Copy>(real)(commands, from, to, count, regions)
}

/// # Safety
/// La llama whisper.cpp con los argumentos que define Vulkan.
#[no_mangle]
#[allow(non_snake_case)]
pub unsafe extern "system" fn vkGetInstanceProcAddr(instance: *mut c_void, name: *const c_char) -> Proc {
    static REAL: OnceLock<Option<GetProc>> = OnceLock::new();
    let real = REAL.get_or_init(|| std::mem::transmute::<Proc, Option<GetProc>>(installed(c"vkGetInstanceProcAddr")));
    let found = real.and_then(|get| get(instance, name));
    if found.is_none() && CStr::from_ptr(name) == c"vkEnumerateInstanceVersion" {
        return std::mem::transmute::<unsafe extern "system" fn(*mut u32) -> i32, Proc>(outdated_version);
    }
    found
}

pub struct Device {
    /// Posición entre las tarjetas, como la cuenta whisper.cpp.
    pub index: c_int,
    pub name: String,
}

/// La tarjeta para transcribir. En un portátil con dos, la dedicada va antes que la integrada.
pub fn device() -> Option<Device> {
    // Obliga al enlazador a quedarse con nuestra versión.
    std::hint::black_box(vkGetInstanceProcAddr as GetProc);
    let (mut dedicated, mut integrated, mut index) = (None, None, 0);
    // SAFETY: whisper.cpp devuelve dispositivos y textos que viven tanto como el programa.
    unsafe {
        for i in 0..sys::ggml_backend_dev_count() {
            let dev = sys::ggml_backend_dev_get(i);
            let kind = sys::ggml_backend_dev_type(dev);
            let slot = if kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_GPU {
                &mut dedicated
            } else if kind == sys::ggml_backend_dev_type_GGML_BACKEND_DEVICE_TYPE_IGPU {
                &mut integrated
            } else {
                continue;
            };
            if slot.is_none() {
                let name = CStr::from_ptr(sys::ggml_backend_dev_description(dev)).to_string_lossy().into_owned();
                *slot = Some(Device { index, name });
            }
            index += 1;
        }
    }
    dedicated.or(integrated)
}

pub struct Encoder {
    pub name: &'static str,
    /// Calidad equivalente a x264 con CRF 18.
    pub quality: &'static [&'static str],
    pub gpu: bool,
}

pub static SOFTWARE: Encoder = Encoder { name: "libx264", quality: &["-pix_fmt", "yuv420p", "-preset", "veryfast", "-crf", "18"], gpu: false };

/// En orden de preferencia. `h264_mf` llega al codificador de la tarjeta a través de Windows,
/// también con controladores de NVIDIA que `h264_nvenc` ya no admite (serie GTX 10 y anteriores).
static HARDWARE: [Encoder; 4] = [
    Encoder { name: "h264_nvenc", quality: &["-pix_fmt", "nv12", "-preset", "p5", "-rc", "vbr", "-cq", "19", "-b:v", "0"], gpu: true },
    Encoder { name: "h264_amf", quality: &["-pix_fmt", "nv12", "-rc", "cqp", "-qp_i", "18", "-qp_p", "20"], gpu: true },
    Encoder { name: "h264_mf", quality: &["-pix_fmt", "nv12", "-hw_encoding", "1", "-rate_control", "quality", "-quality", "75"], gpu: true },
    Encoder { name: "h264_qsv", quality: &["-pix_fmt", "nv12", "-global_quality", "20"], gpu: true },
];

/// El primer codificador que funciona de verdad en este equipo. Se comprueba una vez.
pub fn encoder() -> &'static Encoder {
    static FOUND: OnceLock<&Encoder> = OnceLock::new();
    FOUND.get_or_init(|| HARDWARE.iter().find(|e| works(e)).unwrap_or(&SOFTWARE))
}

fn works(encoder: &Encoder) -> bool {
    let Ok(mut command) = ffmpeg::command() else { return false };
    command
        .args(["-v", "quiet", "-f", "lavfi", "-i", "color=black:s=1280x720:r=30:d=0.2", "-c:v", encoder.name])
        .args(encoder.quality)
        .args(["-f", "null", "-"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}
