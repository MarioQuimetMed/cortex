//! Limpieza máxima: RE-USE, la red de NVIDIA NemotronLabs que quita ruido y eco. Es demasiado grande para el
//! procesador, así que corre en la tarjeta gráfica con Direct3D 11: sirve cualquiera, sin instalar nada.
//! El orden de las cuentas y los programas de `shaders/` vienen de reuse-win-cli, de manju summoner (MIT).
use crate::{ffmpeg::CANCELLED, model::Result, sfx::RATE};
use realfft::{num_complex::Complex64, RealFftPlanner};
use serde::Serialize;
use std::{
    cell::RefCell,
    collections::HashMap,
    ffi::c_void,
    rc::Rc,
    sync::{atomic::{AtomicBool, Ordering}, OnceLock},
    thread,
    time::Duration,
};
use windows::{
    core::{Error, Result as Win},
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1},
            Direct3D11::*,
            Dxgi::{CreateDXGIFactory1, IDXGIAdapter, IDXGIAdapter1, IDXGIFactory6, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE},
        },
    },
};

static WEIGHTS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/bin/maxima.safetensors"));

/// Ventana (40 ms) y paso (5 ms) a 48 kHz.
const FFT: usize = RATE as usize / 25;
const HOP: usize = RATE as usize / 200;
const BINS: usize = FFT / 2 + 1;
/// Lo que oye la red de una vez, y lo que se funde con lo anterior.
const LONGEST: usize = RATE as usize * 5;
const SHARED: usize = RATE as usize / 2;

const CHANNELS: usize = 64;
const INNER: usize = 256;
const STATE: usize = 16;
const RANK: usize = 4;
const MIXED: usize = RANK + STATE * 2;
const EPSILON: f32 = 1e-5;

/// Fabricante de las tarjetas simuladas de Windows.
const MICROSOFT: u32 = 0x1414;

#[derive(Clone, Copy)]
enum Shader { Conv, Linear, LinearConv, LayerNorm, NormStats, NormApply, Scan }
macro_rules! shader {
    ($name:literal) => { include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cso")) };
}
/// En el orden de `Shader`.
static SHADERS: [&[u8]; 7] = [
    shader!("conv"), shader!("linear"), shader!("linear_conv"), shader!("layer_norm"), shader!("norm_stats"), shader!("norm_apply"), shader!("scan"),
];

fn failed(e: Error) -> String {
    format!("La tarjeta gráfica no pudo terminar la limpieza máxima. Cierra otros programas que la usen o elige «Fuerte». ({})", e.message().trim())
}

/// Tarjeta que hará la limpieza máxima.
#[derive(Clone, Serialize)]
pub struct Card {
    pub name: String,
    /// Con memoria propia. Las integradas en el procesador tardan mucho más.
    pub dedicated: bool,
}

/// `CORTEX_WARP` usa el Direct3D por software de Windows: da lo mismo, pero es lentísimo. Es para las pruebas.
fn software() -> bool {
    std::env::var_os("CORTEX_WARP").is_some()
}

/// La mejor tarjeta del equipo, si tiene alguna.
pub fn card() -> Option<&'static Card> {
    static FOUND: OnceLock<Option<Card>> = OnceLock::new();
    FOUND.get_or_init(|| {
        let (_, _, adapter) = open(software()).ok()?;
        let Some((name, memory)) = adapter else { return Some(Card { name: "Direct3D por software".into(), dedicated: false }) };
        Some(Card { name, dedicated: memory >= 1 << 30 })
    }).as_ref()
}

type Opened = (ID3D11Device, ID3D11DeviceContext, Option<(String, usize)>);

/// Abre la tarjeta más potente que sirva, con su nombre y su memoria.
fn open(software: bool) -> Win<Opened> {
    let create = |adapter: Option<&IDXGIAdapter>| -> Win<(ID3D11Device, ID3D11DeviceContext)> {
        let (mut device, mut context) = (None, None);
        let kind = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_WARP };
        let levels = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
        // SAFETY: los punteros son de variables que viven durante toda la llamada.
        unsafe { D3D11CreateDevice(adapter, kind, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), Some(&levels), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
        device.zip(context).ok_or_else(|| Error::from_hresult(E_FAIL))
    };
    if software {
        return create(None).map(|(device, context)| (device, context, None));
    }
    // SAFETY: llamadas a DXGI sin punteros propios.
    unsafe {
        let factory: IDXGIFactory6 = CreateDXGIFactory1()?;
        let mut last = Error::from_hresult(E_FAIL);
        for n in 0.. {
            let adapter: IDXGIAdapter1 = match factory.EnumAdapterByGpuPreference(n, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) {
                Ok(adapter) => adapter,
                Err(_) => break,
            };
            let about = adapter.GetDesc1()?;
            // Las de Microsoft son simuladas (escritorio remoto, máquinas virtuales): por dentro usan el procesador.
            if about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || about.VendorId == MICROSOFT {
                continue;
            }
            match create(Some(&*adapter)) {
                Ok((device, context)) => {
                    let end = about.Description.iter().position(|c| *c == 0).unwrap_or(about.Description.len());
                    return Ok((device, context, Some((String::from_utf16_lossy(&about.Description[..end]), about.DedicatedVideoMemory))));
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

/// Números guardados en la tarjeta.
struct Buffer {
    data: ID3D11Buffer,
    read: ID3D11ShaderResourceView,
    write: ID3D11UnorderedAccessView,
    length: usize,
}

struct Machine {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    memory: usize,
    constants: ID3D11Buffer,
    query: ID3D11Query,
    shaders: Vec<ID3D11ComputeShader>,
    /// Búferes de trabajo, que se aprovechan de un trozo al siguiente.
    work: RefCell<HashMap<String, Rc<Buffer>>>,
}

fn made<T>(value: Option<T>) -> Win<T> {
    value.ok_or_else(|| Error::from_hresult(E_FAIL))
}
fn groups(count: usize, size: usize) -> usize {
    count.div_ceil(size)
}

// SAFETY (en todo el bloque): cada puntero que recibe Direct3D es de datos vivos durante la llamada, con el tamaño que
// se declara, y los objetos COM los libera `windows` al soltarlos.
impl Machine {
    fn new(software: bool) -> Win<Self> {
        let (device, context, adapter) = open(software)?;
        let (mut constants, mut query) = (None, None);
        let about = D3D11_BUFFER_DESC {
            ByteWidth: 128, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default()
        };
        let mut shaders = Vec::new();
        unsafe {
            device.CreateBuffer(&about, None, Some(&mut constants))?;
            device.CreateQuery(&D3D11_QUERY_DESC { Query: D3D11_QUERY_EVENT, MiscFlags: 0 }, Some(&mut query))?;
            for code in SHADERS {
                let mut shader = None;
                device.CreateComputeShader(code, None, Some(&mut shader))?;
                shaders.push(made(shader)?);
            }
        }
        Ok(Self {
            memory: adapter.map_or(0, |a| a.1), constants: made(constants)?, query: made(query)?, shaders, work: RefCell::default(), device, context,
        })
    }

    fn buffer(&self, length: usize, values: Option<&[f32]>) -> Win<Buffer> {
        let about = D3D11_BUFFER_DESC {
            ByteWidth: (length * 4) as u32,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_UNORDERED_ACCESS.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
        };
        debug_assert!(values.is_none_or(|v| v.len() == length));
        let first = values.map(|v| D3D11_SUBRESOURCE_DATA { pSysMem: v.as_ptr().cast(), ..Default::default() });
        let (mut data, mut read, mut write) = (None, None, None);
        unsafe {
            self.device.CreateBuffer(&about, first.as_ref().map(|f| f as *const _), Some(&mut data))?;
            let data: ID3D11Buffer = made(data)?;
            self.device.CreateShaderResourceView(&data, None, Some(&mut read))?;
            self.device.CreateUnorderedAccessView(&data, None, Some(&mut write))?;
            Ok(Buffer { data, read: made(read)?, write: made(write)?, length })
        }
    }

    fn work(&self, name: impl Into<String>, length: usize) -> Win<Rc<Buffer>> {
        let name = name.into();
        if let Some(found) = self.work.borrow().get(&name).filter(|b| b.length >= length) {
            return Ok(found.clone());
        }
        self.work.borrow_mut().remove(&name);
        let made = Rc::new(self.buffer(length, None)?);
        self.work.borrow_mut().insert(name, made.clone());
        Ok(made)
    }

    fn upload(&self, buffer: &Buffer, values: &[f32]) {
        let part = D3D11_BOX { left: 0, top: 0, front: 0, right: (values.len().min(buffer.length) * 4) as u32, bottom: 1, back: 1 };
        unsafe { self.context.UpdateSubresource(&buffer.data, 0, Some(&part), values.as_ptr().cast(), 0, 0) };
    }

    fn download(&self, buffer: &Buffer, count: usize) -> Win<Vec<f32>> {
        let about = D3D11_BUFFER_DESC {
            ByteWidth: (count * 4) as u32, Usage: D3D11_USAGE_STAGING, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, ..Default::default()
        };
        let part = D3D11_BOX { left: 0, top: 0, front: 0, right: about.ByteWidth, bottom: 1, back: 1 };
        let (mut copy, mut mapped) = (None, D3D11_MAPPED_SUBRESOURCE::default());
        unsafe {
            self.device.CreateBuffer(&about, None, Some(&mut copy))?;
            let copy: ID3D11Buffer = made(copy)?;
            self.context.CopySubresourceRegion(&copy, 0, 0, 0, 0, &buffer.data, 0, Some(&part));
            self.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let values = std::slice::from_raw_parts(mapped.pData.cast::<f32>(), count).to_vec();
            self.context.Unmap(&copy, 0);
            Ok(values)
        }
    }

    fn run(&self, shader: Shader, constants: &[u32], (x, y): (usize, usize), inputs: &[Option<&Buffer>], outputs: [Option<&Buffer>; 2]) {
        let mut values = [0u32; 32];
        values[..constants.len()].copy_from_slice(constants);
        let mut read: [Option<ID3D11ShaderResourceView>; 7] = Default::default();
        for (slot, input) in read.iter_mut().zip(inputs) {
            *slot = input.map(|b| b.read.clone());
        }
        let write = outputs.map(|o| o.map(|b| b.write.clone()));
        let none: [Option<ID3D11UnorderedAccessView>; 2] = [None, None];
        debug_assert!(x <= 65_535 && y <= 65_535);
        let c = &self.context;
        unsafe {
            c.UpdateSubresource(&self.constants, 0, None, values.as_ptr().cast(), 0, 0);
            c.CSSetShader(&self.shaders[shader as usize], None);
            c.CSSetConstantBuffers(0, Some(&[Some(self.constants.clone())]));
            c.CSSetShaderResources(0, Some(&read));
            c.CSSetUnorderedAccessViews(0, 2, Some(write.as_ptr()), None);
            c.Dispatch(x as u32, y as u32, 1);
            // El resultado será la entrada del siguiente paso, y Direct3D no deja que un búfer sea las dos cosas a la vez.
            c.CSSetShaderResources(0, Some(&[const { None }; 7]));
            c.CSSetUnorderedAccessViews(0, 2, Some(none.as_ptr()), None);
        }
    }

    /// Envía lo pendiente. En tandas cortas la pantalla no se congela y Windows no cree que la tarjeta se colgó.
    fn flush(&self) {
        unsafe { self.context.Flush() };
    }

    /// Espera a que la tarjeta termine lo que tiene pendiente.
    fn wait(&self) -> Win<()> {
        unsafe {
            self.context.End(&self.query);
            self.context.Flush();
            loop {
                let mut done = 0i32;
                self.context.GetData(&self.query, Some((&raw mut done).cast::<c_void>()), 4, 0)?;
                if done != 0 {
                    return Ok(());
                }
                self.device.GetDeviceRemovedReason()?;
                thread::sleep(Duration::from_millis(1));
            }
        }
    }
}

/// Los pesos de la red, tal como los publica NVIDIA (formato safetensors).
struct Weights {
    index: serde_json::Value,
    data: &'static [u8],
}
impl Weights {
    fn read() -> Option<Self> {
        let size = u64::from_le_bytes(WEIGHTS.get(..8)?.try_into().ok()?) as usize;
        Some(Self { index: serde_json::from_slice(WEIGHTS.get(8..8 + size)?).ok()?, data: WEIGHTS.get(8 + size..)? })
    }
    fn get(&self, name: &str) -> Option<(Vec<usize>, Vec<f32>)> {
        let numbers = |key: &str| -> Option<Vec<usize>> { self.index[name][key].as_array()?.iter().map(|v| Some(v.as_u64()? as usize)).collect() };
        let place = numbers("data_offsets")?;
        let values = self.data.get(*place.first()?..*place.get(1)?)?.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
        Some((numbers("shape")?, values))
    }
}

/// Convolución, InstanceNorm y PReLU.
struct Layer {
    /// Un búfer por cada 64 canales de entrada, ordenado [salida][fila][columna][entrada].
    weights: Vec<Buffer>,
    bias: Buffer,
    channels: (usize, usize),
    kernel: (usize, usize),
    norm: Option<[Buffer; 3]>,
}
struct Decoder {
    dense: Vec<Layer>,
    wider: Layer,
    longer: Layer,
    last: Layer,
}
struct Mamba {
    into_x: Buffer,
    into_z: Buffer,
    conv: [Buffer; 2],
    mix: Buffer,
    step: [Buffer; 2],
    a: Buffer,
    skip: Buffer,
    out: Buffer,
}
struct Both {
    ways: [Mamba; 2],
    join: [Buffer; 2],
    norm: [Buffer; 2],
}
struct Model {
    machine: Machine,
    first: Layer,
    dense: Vec<Layer>,
    shrink: Layer,
    /// Cada bloque mira primero a lo largo del tiempo y luego entre frecuencias.
    blocks: Vec<[Both; 2]>,
    volume: Decoder,
    phase: Decoder,
}

/// Qué convolución hacer. Lo que no se dice es lo normal: sin saltos ni margen.
struct Shape {
    from: (usize, usize),
    to: (usize, usize),
    /// Ancho con el que se guarda: distinto si los canales se reparten a lo ancho.
    stored: usize,
    stride: (usize, usize),
    dilation: usize,
    pad: (usize, usize),
    /// 1 reparte los canales a lo alto y 2 a lo ancho, entre tantos.
    shuffle: (u32, usize),
}
impl Shape {
    fn same(from: (usize, usize)) -> Self {
        Self { from, to: from, stored: from.1, stride: (1, 1), dilation: 1, pad: (0, 0), shuffle: (0, 1) }
    }
}

/// Alto y ancho de cada fase para un sonido de tantas muestras.
struct Sizes {
    frames: usize,
    full: (usize, usize),
    small: (usize, usize),
}
impl Sizes {
    fn of(samples: usize) -> Self {
        let frames = 1 + samples.max(FFT / 2 + 1) / HOP;
        let full = (frames + 2, BINS + 2);
        Self { frames, full, small: ((full.0 - 1) / 4 + 1, (full.1 - 3) / 2 + 1) }
    }
    /// Bytes del búfer más grande.
    fn largest(&self) -> usize {
        let (h, w) = self.small;
        (self.full.0 * self.full.1).max(h * 4 * w * 2).saturating_mul(CHANNELS * 4).max(h * w * INNER * 4)
    }
}

impl Model {
    fn load(software: bool) -> Result<Self> {
        let machine = Machine::new(software).map_err(failed)?;
        let weights = Weights::read().ok_or("El modelo de limpieza máxima está dañado.")?;
        let get = |name: String| weights.get(&name).ok_or_else(|| format!("Al modelo de limpieza máxima le falta {name}."));
        let put = |values: &[f32]| machine.buffer(values.len(), Some(values)).map_err(failed);
        let tensor = |name: String| put(&get(name)?.1);

        // Los pesos se reparten de 64 en 64 canales de entrada. `turned` cambia filas por columnas.
        let layer = |prefix: &str, conv: &str, slice: usize, turned: bool| -> Result<Layer> {
            let (shape, values) = get(format!("{prefix}{conv}weight"))?;
            let [outputs, inputs, h, w] = shape[..] else { return Err(format!("{prefix} no tiene la forma esperada.")) };
            let kernel = if turned { (w, h) } else { (h, w) };
            let parts = (0..inputs / slice).map(|part| {
                let mut ordered = vec![0.0; outputs * h * w * slice];
                for o in 0..outputs {
                    for i in 0..slice {
                        for y in 0..h {
                            for x in 0..w {
                                let (row, column) = if turned { (x, y) } else { (y, x) };
                                ordered[((o * kernel.0 + row) * kernel.1 + column) * slice + i] = values[((o * inputs + part * slice + i) * h + y) * w + x];
                            }
                        }
                    }
                }
                put(&ordered)
            }).collect::<Result<_>>()?;
            let norm = [tensor(format!("{prefix}1.weight"))?, tensor(format!("{prefix}1.bias"))?, tensor(format!("{prefix}2.weight"))?];
            Ok(Layer { weights: parts, bias: tensor(format!("{prefix}{conv}bias"))?, channels: (slice, outputs), kernel, norm: Some(norm) })
        };
        let dense = |prefix: &str| (0..4).map(|n| layer(&format!("{prefix}dense_block.dense_block.{n}."), "0.", CHANNELS, false)).collect::<Result<Vec<_>>>();
        let decoder = |prefix: &str, last: &[&str]| -> Result<Decoder> {
            let (mut weight, mut bias) = (Vec::new(), Vec::new());
            for name in last {
                weight.extend(get(format!("{prefix}{name}.weight"))?.1);
                bias.extend(get(format!("{prefix}{name}.bias"))?.1);
            }
            Ok(Decoder {
                dense: dense(prefix)?,
                wider: layer(&format!("{prefix}up_conv1."), "0.conv.", CHANNELS, false)?,
                longer: layer(&format!("{prefix}up_conv2."), "0.conv.", CHANNELS, true)?,
                last: Layer { weights: vec![put(&weight)?], bias: put(&bias)?, channels: (CHANNELS, last.len()), kernel: (1, 1), norm: None },
            })
        };
        let mamba = |prefix: String| -> Result<Mamba> {
            let t = |name: &str| tensor(format!("{prefix}{name}"));
            let into = get(format!("{prefix}in_proj.weight"))?.1;
            let (x, z) = into.split_at(INNER * CHANNELS);
            let a: Vec<f32> = get(format!("{prefix}A_log"))?.1.iter().map(|v| -v.exp()).collect();
            Ok(Mamba {
                into_x: put(x)?, into_z: put(z)?, conv: [t("conv1d.weight")?, t("conv1d.bias")?], mix: t("x_proj.weight")?,
                step: [t("dt_proj.weight")?, t("dt_proj.bias")?], a: put(&a)?, skip: t("D")?, out: t("out_proj.weight")?,
            })
        };
        let both = |prefix: String| -> Result<Both> {
            let t = |name: &str| tensor(format!("{prefix}{name}"));
            Ok(Both {
                ways: [mamba(format!("{prefix}forward_blocks."))?, mamba(format!("{prefix}backward_blocks."))?],
                join: [t("output_proj.weight")?, t("output_proj.bias")?],
                norm: [t("norm.weight")?, t("norm.bias")?],
            })
        };
        let count = (0..).take_while(|n| !weights.index[format!("TSMamba.{n}.time_mamba.norm.weight")].is_null()).count();
        Ok(Self {
            first: layer("dense_encoder.dense_conv_1.", "0.", 2, false)?,
            dense: dense("dense_encoder.")?,
            shrink: layer("dense_encoder.dense_conv_2.", "0.", CHANNELS, false)?,
            blocks: (0..count).map(|n| Ok([both(format!("TSMamba.{n}.time_mamba."))?, both(format!("TSMamba.{n}.freq_mamba."))?])).collect::<Result<_>>()?,
            volume: decoder("mask_decoder.", &["final_conv"])?,
            phase: decoder("phase_decoder.", &["phase_conv_r", "phase_conv_i"])?,
            machine,
        })
    }

    /// El trozo más largo que cabe: ningún búfer puede pasar del límite de Direct3D ni entre todos llenar la tarjeta.
    fn longest(&self) -> usize {
        const MB: usize = 1 << 20;
        let limit = (self.machine.memory / 12).clamp(128 * MB, 512 * MB);
        (1..=LONGEST / (RATE as usize / 10)).rev().map(|n| n * RATE as usize / 10).find(|n| Sizes::of(*n).largest() <= limit).unwrap_or(RATE as usize)
    }

    fn conv(&self, input: &Buffer, layer: &Layer, slice: usize, output: &Buffer, s: &Shape) {
        let (inputs, outputs) = layer.channels;
        let add = slice > 0;
        let constants = [
            s.from.0, s.from.1, inputs, 0, inputs, s.to.0, s.to.1, outputs, layer.kernel.0, layer.kernel.1, s.stride.0, s.stride.1, s.dilation, 1,
            s.pad.0, s.pad.1, outputs / s.shuffle.1, 0, s.shuffle.0 as usize, s.shuffle.1, s.stored, if add { 2 } else { 1 },
        ].map(|v| v as u32);
        let bias = (!add).then_some(&layer.bias);
        self.machine.run(Shader::Conv, &constants, (groups(outputs, 64), groups(s.to.0 * s.to.1, 64)), &[Some(input), Some(&layer.weights[slice]), bias], [Some(output), None]);
        self.machine.flush();
    }

    fn norm(&self, data: &Buffer, count: usize, layer: &Layer) -> Win<()> {
        let Some([gamma, beta, slope]) = &layer.norm else { return Ok(()) };
        let blocks = groups(count, 8192);
        let sums = self.machine.work("sumas", blocks * CHANNELS * 3)?;
        let (n, c) = (count as u32, CHANNELS as u32);
        self.machine.run(Shader::NormStats, &[n, c, 0, c], (blocks, 1), &[Some(data)], [Some(&sums), None]);
        self.machine.run(Shader::NormApply, &[n, c, 0, c, blocks as u32, EPSILON.to_bits()], (groups(count, 256), 1), &[Some(&sums), Some(gamma), Some(beta), Some(slope)], [Some(data), None]);
        Ok(())
    }

    /// Cada capa recibe la salida de todas las anteriores, la más nueva primero.
    fn dense(&self, layers: &[Layer], input: Rc<Buffer>, size: (usize, usize), name: &str) -> Win<Rc<Buffer>> {
        let mut known = vec![input];
        for (n, layer) in layers.iter().enumerate() {
            let output = self.machine.work(format!("{name}{n}"), size.0 * size.1 * CHANNELS)?;
            for (slice, input) in known.iter().rev().enumerate() {
                self.conv(input, layer, slice, &output, &Shape { dilation: 1 << n, pad: (1 << n, 1), ..Shape::same(size) });
            }
            self.norm(&output, size.0 * size.1, layer)?;
            known.push(output);
        }
        Ok(known.swap_remove(layers.len()))
    }

    fn linear(&self, input: &Buffer, [weight, bias]: [Option<&Buffer>; 2], rest: Option<&Buffer>, (output, width, offset): (&Buffer, usize, usize), rows: usize, (inputs, outputs): (usize, usize)) {
        let flags = usize::from(bias.is_some()) | if rest.is_some() { 4 } else { 0 };
        let constants = [rows, outputs, inputs, flags, inputs, 0, width, offset, CHANNELS, 0].map(|v| v as u32);
        self.machine.run(Shader::Linear, &constants, (groups(outputs, 64), groups(rows, 64)), &[Some(input), weight, bias, rest], [Some(output), None]);
    }

    /// Recorre las filas en los dos sentidos y suma lo que encuentra a `data`.
    /// `lines` secuencias de `length` pasos: la fila es `línea * line_step + paso * step`.
    fn scan(&self, both: &Both, data: &Buffer, (lines, length): (usize, usize), (line_step, step): (usize, usize)) -> Win<()> {
        let m = &self.machine;
        let rows = lines * length;
        let [x, z, conv, found] = ["x", "z", "conv", "recorrido"].map(|name| m.work(name, rows * INNER));
        let (x, z, conv, found) = (x?, z?, conv?, found?);
        let (mixed, pair, joined) = (m.work("mezcla", rows * MIXED)?, m.work("pareja", rows * CHANNELS * 2)?, m.work("unido", rows * CHANNELS)?);
        for (n, way) in both.ways.iter().enumerate() {
            let direction = if n == 0 { 1 } else { u32::MAX }; // -1
            self.linear(data, [Some(&way.into_x), None], None, (&x, INNER, 0), rows, (CHANNELS, INNER));
            self.linear(data, [Some(&way.into_z), None], None, (&z, INNER, 0), rows, (CHANNELS, INNER));
            let [r, w, i, l, s] = [rows, MIXED, INNER, length, step].map(|v| v as u32);
            m.run(
                Shader::LinearConv, &[r, w, i, 0, i, 0, w, 0, 0, 0, l, s, direction], (groups(MIXED, 64), groups(rows, 64)),
                &[Some(&x), Some(&way.mix), None, None, Some(&way.conv[0]), Some(&way.conv[1])], [Some(&mixed), Some(&conv)],
            );
            m.run(
                Shader::Scan, &[lines as u32, l, line_step as u32, s, i, direction, w, RANK as u32, (RANK + STATE) as u32, i, 0], (INNER / 64, lines),
                &[Some(&conv), Some(&mixed), Some(&z), Some(&way.a), Some(&way.skip), Some(&way.step[0]), Some(&way.step[1])], [Some(&found), None],
            );
            self.linear(&found, [Some(&way.out), None], Some(data), (&pair, CHANNELS * 2, n * CHANNELS), rows, (INNER, CHANNELS));
        }
        self.linear(&pair, [Some(&both.join[0]), Some(&both.join[1])], None, (&joined, CHANNELS, 0), rows, (CHANNELS * 2, CHANNELS));
        m.run(Shader::LayerNorm, &[rows as u32, CHANNELS as u32, EPSILON.to_bits()], (groups(rows, 64), 1), &[Some(&joined), Some(&both.norm[0]), Some(&both.norm[1])], [Some(data), None]);
        m.flush();
        Ok(())
    }

    fn decode(&self, decoder: &Decoder, data: &Rc<Buffer>, (h, w): (usize, usize)) -> Win<Vec<f32>> {
        let m = &self.machine;
        let dense = self.dense(&decoder.dense, data.clone(), (h, w), "salida")?;
        let wide = m.work("ancho", h * w * 2 * CHANNELS)?;
        self.conv(&dense, &decoder.wider, 0, &wide, &Shape { stored: w * 2, pad: (0, 1), shuffle: (2, 2), ..Shape::same((h, w)) });
        self.norm(&wide, h * w * 2, &decoder.wider)?;
        let full = (h * 4, w * 2);
        let long = m.work("largo", full.0 * full.1 * CHANNELS)?;
        self.conv(&wide, &decoder.longer, 0, &long, &Shape { pad: (1, 0), shuffle: (1, 4), ..Shape::same((h, w * 2)) });
        self.norm(&long, full.0 * full.1, &decoder.longer)?;
        let count = full.0 * full.1 * decoder.last.channels.1;
        let output = m.work("final", full.0 * full.1 * 2)?;
        self.conv(&long, &decoder.last, 0, &output, &Shape::same(full));
        m.download(&output, count)
    }

    /// Limpia un trozo. `step` recibe lo avanzado y dice si se sigue.
    fn enhance(&self, input: &[f32], step: &dyn Fn(f64) -> bool) -> Result<Vec<f32>> {
        // Un silencio absoluto no tiene nada que limpiar.
        if input.iter().all(|s| s.abs() < 1e-5) {
            return Ok(vec![0.0; input.len()]);
        }
        let m = &self.machine;
        let sizes = Sizes::of(input.len());
        let mut samples = input.to_vec();
        samples.resize(input.len().max(FFT / 2 + 1), 0.0);
        let window: Vec<f64> = (0..FFT).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / FFT as f64).cos()).collect();
        let mut planner = RealFftPlanner::<f64>::new();
        let (forward, inverse) = (planner.plan_fft_forward(FFT), planner.plan_fft_inverse(FFT));
        let (mut time, mut bins) = (vec![0.0f64; FFT], vec![Complex64::default(); BINS]);

        // Volumen y fase de cada frecuencia. La red nota errores minúsculos de fase: por eso va con doble precisión.
        let mut seen = vec![0.0f32; sizes.full.0 * sizes.full.1 * 2];
        for t in 0..sizes.frames {
            for (i, v) in time.iter_mut().enumerate() {
                // Fuera del sonido se refleja lo que hay dentro.
                let at = (t * HOP + i) as i64 - (FFT / 2) as i64;
                let last = samples.len() as i64 - 1;
                let at = if at < 0 { -at } else if at > last { 2 * last - at } else { at };
                *v = samples[at as usize] as f64 * window[i];
            }
            forward.process(&mut time, &mut bins).map_err(|e| e.to_string())?;
            bins[0].im = 0.0;
            bins[BINS - 1].im = 0.0;
            for (pair, bin) in seen[t * sizes.full.1 * 2..].chunks_exact_mut(2).zip(&bins) {
                // Sumar cero quita el signo a los ceros negativos, que darían media vuelta a la fase.
                let (re, im) = (bin.re + 0.0, bin.im + 0.0);
                pair.copy_from_slice(&[re.hypot(im).ln_1p() as f32, im.atan2(re) as f32]);
            }
        }

        let (volume, phase) = {
            let data = m.work("entrada", seen.len()).map_err(failed)?;
            m.upload(&data, &seen);
            let area = sizes.full.0 * sizes.full.1;
            let first = m.work("primera", area * CHANNELS).map_err(failed)?;
            self.conv(&data, &self.first, 0, &first, &Shape::same(sizes.full));
            self.norm(&first, area, &self.first).map_err(failed)?;
            let dense = self.dense(&self.dense, first, sizes.full, "entrada").map_err(failed)?;
            let (h, w) = sizes.small;
            let data = m.work("actividad", h * w * CHANNELS).map_err(failed)?;
            self.conv(&dense, &self.shrink, 0, &data, &Shape { to: (h, w), stored: w, stride: (4, 2), ..Shape::same(sizes.full) });
            self.norm(&data, h * w, &self.shrink).map_err(failed)?;
            let steps = self.blocks.len() as f64 + 4.0;
            let after = |n: usize| -> Result<()> {
                m.wait().map_err(failed)?;
                if step(n as f64 / steps) { Ok(()) } else { Err(CANCELLED.into()) }
            };
            after(2)?;
            for (n, [along, across]) in self.blocks.iter().enumerate() {
                self.scan(along, &data, (w, h), (1, w)).map_err(failed)?;
                self.scan(across, &data, (h, w), (w, 1)).map_err(failed)?;
                after(n + 3)?;
            }
            let volume = self.decode(&self.volume, &data, (h, w)).map_err(failed)?;
            after(self.blocks.len() + 3)?;
            (volume, self.decode(&self.phase, &data, (h, w)).map_err(failed)?)
        };

        let stored = sizes.small.1 * 2;
        let total = FFT + HOP * (sizes.frames - 1);
        let (mut sum, mut weight) = (vec![0.0f64; total], vec![0.0f64; total]);
        for t in 0..sizes.frames {
            let row = &volume[t * stored..][..BINS];
            for (w, v) in weight[t * HOP..].iter_mut().zip(&window) {
                *w += v * v;
            }
            // Un momento en el que la red calla más de la mitad de las frecuencias es silencio; si no, se oiría un silbido.
            if row.iter().filter(|a| **a <= 0.0).count() * 2 > BINS {
                continue;
            }
            for (f, bin) in bins.iter_mut().enumerate() {
                let at = (t * stored + f) * 2;
                let angle = (phase[at + 1] as f64).atan2(phase[at] as f64);
                *bin = Complex64::from_polar((row[f].max(0.0) as f64).exp_m1(), angle);
            }
            bins[0].im = 0.0;
            bins[BINS - 1].im = 0.0;
            inverse.process(&mut bins, &mut time).map_err(|e| e.to_string())?;
            for ((s, v), w) in sum[t * HOP..].iter_mut().zip(&time).zip(&window) {
                *s += v * w / FFT as f64;
            }
        }
        Ok((0..input.len()).map(|i| {
            let at = i + FFT / 2;
            if at + FFT / 2 < total && weight[at] > 1e-11 { (sum[at] / weight[at]) as f32 } else { 0.0 }
        }).collect())
    }
}

/// Cómo repartir el trabajo. Lo normal es `Default`; el resto es para las pruebas.
#[derive(Default)]
pub struct Options {
    /// Sin tarjeta, con el Direct3D por software de Windows.
    pub software: bool,
    /// Muestras de cada trozo; `None` para las que quepan.
    pub piece: Option<usize>,
}

/// Deja solo la voz, sin ruido ni eco, de un sonido de un canal a 48 kHz.
pub fn voice(input: &[f32], options: &Options, cancel: &AtomicBool, progress: &dyn Fn(f64)) -> Result<Vec<f32>> {
    let software = options.software || software();
    if !software && card().is_none() {
        return Err("La limpieza máxima necesita una tarjeta gráfica. Elige «Fuerte» en «Quitar ruido».".into());
    }
    let model = Model::load(software)?;
    let out = pieces(input, options.piece.unwrap_or_else(|| model.longest()), |part, from, to| {
        model.enhance(part, &|done| {
            progress(from + (to - from) * done);
            !cancel.load(Ordering::Relaxed)
        })
    })?;
    if cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(out) }
}

/// Limpia por trozos y los une. `clean` recibe cada trozo y la parte del trabajo que le toca, de 0 a 1.
pub fn pieces(input: &[f32], piece: usize, clean: impl Fn(&[f32], f64, f64) -> Result<Vec<f32>>) -> Result<Vec<f32>> {
    let shared = SHARED.min(piece / 4);
    let step = piece - shared;
    let count = if input.len() <= piece { 1 } else { (input.len() - shared).div_ceil(step) };
    let mut out: Vec<f32> = Vec::with_capacity(input.len());
    for n in 0..count {
        // El último trozo se alinea con el final para que también oiga bastante.
        let from = if n + 1 == count { input.len().saturating_sub(piece) } else { n * step };
        let found = clean(&input[from..(from + piece).min(input.len())], n as f64 / count as f64, (n + 1) as f64 / count as f64)?;
        if n == 0 {
            out = found;
            continue;
        }
        // Se funde en el centro de lo que comparten: ahí los dos trozos oyen lo de antes y lo de después.
        let fade = from + (out.len() - from - shared) / 2;
        out.truncate(fade + shared);
        for (i, s) in out[fade..].iter_mut().enumerate() {
            let part = (i as f32 + 0.5) / shared as f32;
            *s = *s * (1.0 - part) + found[fade - from + i] * part;
        }
        out.extend(&found[fade - from + shared..]);
    }
    Ok(out)
}
