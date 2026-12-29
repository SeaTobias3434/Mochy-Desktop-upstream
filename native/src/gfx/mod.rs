// the drawing engine, a gpu canvas with layers, backdrop glass, blur, progressive blur, glow and agsl shaders

// the screens only reach part of the engine so far, so unused warnings stay quiet until the rest is used
#![allow(dead_code)]

mod agsl;
mod arena;
mod blur;
mod geom;
mod pipelines;
mod pool;
mod progressive;
mod renderer;
mod runtime;
mod scene;
mod software;
#[cfg(windows)]
pub(crate) mod gdi;
mod schedule;
mod text;

pub use blur::BlurQuality;
#[allow(unused_imports)]
pub use geom::{Color, Rect};
#[allow(unused_imports)]
pub use renderer::{ImageId, Renderer};
#[cfg(test)]
pub(crate) use renderer::present_needs_linear;
#[allow(unused_imports)]
pub use runtime::{RuntimeShader, ShaderEffect};
#[allow(unused_imports)]
pub use scene::{Backdrop, BackdropBlur, Edge, Fill, Glow, GlowMode, GlyphAt, GlyphLook, Layer, Mask, Scene};
#[allow(unused_imports)]
pub use text::{Align, TextStyle, TextSystem, Weight};
pub(crate) use text::{Laid, INTER_BOLD};

pub(crate) fn agsl_check(source: &str) -> Result<(), String> {
    let t = agsl::transpile(source)?;
    let module = wgpu::naga::front::glsl::Frontend::default()
        .parse(&wgpu::naga::front::glsl::Options::from(wgpu::naga::ShaderStage::Fragment), &t.glsl)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    wgpu::naga::valid::Validator::new(wgpu::naga::valid::ValidationFlags::all(), wgpu::naga::valid::Capabilities::all())
        .validate(&module)
        .map_err(|e| e.emit_to_string(&t.glsl))?;
    Ok(())
}

use std::sync::Arc;

// every offscreen picture is 8 bit premultiplied rgba, blended in srgb the way css and android do rather than in linear light
pub(crate) const LAYER_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

pub struct Gpu {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

// optional gpu overrides read from launch flags or environment variables
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuPrefs {
    pub backends: Option<wgpu::Backends>,
    pub software: bool,
}

impl GpuPrefs {
    pub fn from_args(args: &[String]) -> Self {
        let backends = args
            .iter()
            .position(|a| a == "--backend")
            .and_then(|i| args.get(i + 1))
            .map(|s| wgpu::Backends::from_comma_list(s))
            .filter(|b| !b.is_empty());
        let env_sw = std::env::var("MOCHY_SOFTWARE").ok().is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
        let software = env_sw || args.iter().any(|a| a == "--software");
        Self { backends, software }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GpuAttempt {
    backends: wgpu::Backends,
    power: wgpu::PowerPreference,
    fallback: bool,
}

// picks a safe backend order per platform, preferring dx12 on windows so buggy legacy intel vulkan drivers are never loaded
fn gpu_attempts(windows: bool, requested: Option<wgpu::Backends>, env_power: Option<wgpu::PowerPreference>, force_software: bool) -> Vec<GpuAttempt> {
    let pref = env_power.unwrap_or(wgpu::PowerPreference::HighPerformance);
    let alt = match pref {
        wgpu::PowerPreference::LowPower => wgpu::PowerPreference::HighPerformance,
        _ => wgpu::PowerPreference::LowPower,
    };
    if let Some(backends) = requested {
        if force_software {
            return vec![GpuAttempt { backends, power: wgpu::PowerPreference::None, fallback: true }];
        }
        return vec![
            GpuAttempt { backends, power: pref, fallback: false },
            GpuAttempt { backends, power: alt, fallback: false },
            GpuAttempt { backends, power: wgpu::PowerPreference::None, fallback: true },
        ];
    }
    if windows {
        if force_software {
            return vec![GpuAttempt { backends: wgpu::Backends::DX12, power: wgpu::PowerPreference::None, fallback: true }];
        }
        // On Win32 DX12 may accept the adapter but fail creating every pipeline.
        // Try both Vulkan power preferences first. Keep explicit overrides intact.
        if cfg!(target_arch = "x86") {
            return vec![
                GpuAttempt { backends: wgpu::Backends::VULKAN, power: pref, fallback: false },
                GpuAttempt { backends: wgpu::Backends::VULKAN, power: alt, fallback: false },
                GpuAttempt { backends: wgpu::Backends::DX12, power: pref, fallback: false },
                GpuAttempt { backends: wgpu::Backends::DX12, power: wgpu::PowerPreference::None, fallback: true },
            ];
        }
        return vec![
            GpuAttempt { backends: wgpu::Backends::DX12, power: pref, fallback: false },
            GpuAttempt { backends: wgpu::Backends::DX12, power: alt, fallback: false },
            GpuAttempt { backends: wgpu::Backends::VULKAN, power: pref, fallback: false },
            GpuAttempt { backends: wgpu::Backends::DX12, power: wgpu::PowerPreference::None, fallback: true },
        ];
    }
    if force_software {
        return vec![GpuAttempt { backends: wgpu::Backends::PRIMARY, power: wgpu::PowerPreference::None, fallback: true }];
    }
    // opengl before software so gpus without vulkan (intel hd 2000/3000 and similar) still draw on the gpu instead of llvmpipe
    vec![
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: pref, fallback: false },
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: alt, fallback: false },
        GpuAttempt { backends: wgpu::Backends::GL, power: pref, fallback: false },
        GpuAttempt { backends: wgpu::Backends::PRIMARY, power: wgpu::PowerPreference::None, fallback: true },
    ]
}

// the gl backend needs the window's display connection up front or it refuses the surface
fn instance_with_display<D>(backends: wgpu::Backends, display: D) -> wgpu::Instance
where
    D: winit::raw_window_handle::HasDisplayHandle + std::fmt::Debug + Send + Sync + 'static,
{
    configure_instance(wgpu::InstanceDescriptor::new_with_display_handle_from_env(Box::new(display)), backends)
}

fn instance_for(backends: wgpu::Backends) -> wgpu::Instance {
    configure_instance(wgpu::InstanceDescriptor::new_without_display_handle_from_env(), backends)
}

// builds one isolated backend instance and defaults dx12 to windows builtin fxc so stray dxcompiler dlls on path never break startup
fn configure_instance(mut desc: wgpu::InstanceDescriptor, backends: wgpu::Backends) -> wgpu::Instance {
    desc.backends = backends;
    desc.backend_options.dx12.shader_compiler = wgpu::Dx12Compiler::Fxc.with_env();
    wgpu::Instance::new(desc)
}

fn device_for(adapter: &wgpu::Adapter, on_error: Arc<dyn Fn(String) + Send + Sync>) -> Result<(wgpu::Device, wgpu::Queue), String> {
    // the ui uses no compute, so gl 3.3 / gles 3.0 gpus without compute shaders get the webgl2 limits instead of failing
    let base_limits = if adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::COMPUTE_SHADERS) {
        wgpu::Limits::downlevel_defaults()
    } else {
        wgpu::Limits::downlevel_webgl2_defaults()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("mochy"),
        required_features: wgpu::Features::empty(),
        required_limits: base_limits.using_resolution(adapter.limits()),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        trace: wgpu::Trace::Off,
    }))
    .map_err(|e| format!("Couldn't start the graphics card ({e})."))?;
    // a bad frame should log what went wrong, not take the whole app down
    device.on_uncaptured_error(Arc::new(move |e| on_error(format!("gpu error: {e}"))));
    Ok((device, queue))
}

// Installer-only workload. Exercise our compositing path without opening the user's
// library, creating a window, playing audio or waiting for network artwork.
#[cfg(windows)]
pub(crate) fn probe_frame_time(gpu: &Gpu) -> Option<std::time::Duration> {
    use std::time::{Duration, Instant};
    let mut text = TextSystem::new();
    let mut renderer = Renderer::new(gpu, &text);
    let mut scene = Scene::new();
    let (w, h) = (1280, 720);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("installer graphics probe"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Bgra8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut samples = [Duration::ZERO; 20];
    let start = Instant::now();
    for frame in 0..24 {
        let begin = Instant::now();
        scene.begin(w as f32, h as f32, 1.0);
        let phase = frame as f32 * 0.1;
        let bounds = Rect::new(0.0, 0.0, w as f32, h as f32);
        scene.push_layer(Layer::new(bounds).blur(24.0));
        for i in 0..6 {
            let a = i as f32 + phase;
            scene.fill(Rect::new(420.0 + a.cos()*400.0, 160.0 + a.sin()*200.0, 440.0, 420.0),
                150.0, Color::rgba(0.4, 0.3, 0.7, 0.6));
        }
        scene.pop_layer();
        for i in 0..24 {
            let x = 24.0 + (i % 8) as f32 * 158.0 + phase.sin()*8.0;
            let y = 20.0 + (i / 8) as f32 * 210.0;
            scene.fill(Rect::new(x,y,138.0,138.0),12.0,Color::rgba(0.2,0.2,0.4,0.9));
            for row in 0..2 {
                scene.fill(Rect::new(x,y+150.0+row as f32*18.0,110.0,9.0),4.0,Color::rgba(0.8,0.8,0.8,0.8));
            }
        }
        scene.backdrop(Backdrop::blur(Rect::new(0.0,610.0,1280.0,110.0),16.0));
        renderer.render_to(gpu, &mut scene, &mut text, w, h, &surface, wgpu::SurfaceColorSpace::Srgb);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        // Exclude pipeline warmup and wait for actual GPU completion on every sample.
        if frame >= 4 { samples[frame-4] = begin.elapsed(); }
        if start.elapsed() > Duration::from_secs(3) { return None; }
    }
    samples.sort_unstable();
    Some(samples[17])
}

impl Gpu {
    // opens a window surface and gpu together, falling through backends cleanly when a driver or virtual display adapter refuses
    pub fn open_window<W>(window: W, prefs: &GpuPrefs, log: Arc<dyn Fn(&str) + Send + Sync>) -> Result<(Self, wgpu::Surface<'static>), String>
    where
        W: Into<wgpu::SurfaceTarget<'static>> + winit::raw_window_handle::HasDisplayHandle + std::fmt::Debug + Send + Sync + Clone + 'static,
    {
        let requested = prefs.backends.or_else(|| wgpu::Backends::from_env().filter(|b| !b.is_empty()));
        let attempts = gpu_attempts(cfg!(target_os = "windows"), requested, wgpu::PowerPreference::from_env(), prefs.software);
        let mut last_err = String::from("No compatible graphics adapter found.");
        for attempt in attempts {
            let instance = instance_with_display(attempt.backends, window.clone());
            let surface = match instance.create_surface(window.clone()) {
                Ok(s) => s,
                Err(e) => {
                    last_err = format!("Couldn't draw into the window ({e}).");
                    log(&format!("gpu try {:?} (fallback={}) surface failed: {e}", attempt.backends, attempt.fallback));
                    continue;
                }
            };
            let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: attempt.power,
                force_fallback_adapter: attempt.fallback,
                compatible_surface: Some(&surface),
                apply_limit_buckets: false,
            })) {
                Ok(a) => a,
                Err(e) => {
                    last_err = format!("Couldn't find a graphics card to draw with ({e}).");
                    log(&format!("gpu try {:?} (fallback={}) adapter failed: {e}", attempt.backends, attempt.fallback));
                    continue;
                }
            };
            if !attempt.fallback && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                last_err = String::from("Only a software renderer was found.");
                log(&format!("gpu try {:?} skipped software adapter {}", attempt.backends, adapter.get_info().name));
                continue;
            }
            if surface.get_capabilities(&adapter).formats.is_empty() {
                last_err = String::from("This graphics adapter has no supported window formats.");
                log(&format!("gpu try {:?} (fallback={}) had no surface formats", attempt.backends, attempt.fallback));
                continue;
            }
            let err_log = log.clone();
            match device_for(&adapter, Arc::new(move |msg| {
                eprintln!("{msg}");
                err_log(&msg);
            })) {
                Ok((device, queue)) => {
                    let info = adapter.get_info();
                    log(&format!("gpu ready: {} ({:?}, {:?}, fallback={})", info.name, info.device_type, info.backend, attempt.fallback));
                    return Ok((Self { instance, adapter, device, queue }, surface));
                }
                Err(e) => {
                    last_err = e.clone();
                    log(&format!("gpu try {:?} (fallback={}) device failed: {e}", attempt.backends, attempt.fallback));
                }
            }
        }
        Err(last_err)
    }

    // opens a gpu without a window for headless snapshots, benchmarks and audio checks
    pub fn open_headless(prefs: &GpuPrefs) -> Result<Self, String> {
        let requested = prefs.backends.or_else(|| wgpu::Backends::from_env().filter(|b| !b.is_empty()));
        let attempts = gpu_attempts(cfg!(target_os = "windows"), requested, wgpu::PowerPreference::from_env(), prefs.software);
        let mut last_err = String::from("No compatible graphics adapter found.");
        for attempt in attempts {
            let instance = instance_for(attempt.backends);
            let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: attempt.power,
                force_fallback_adapter: attempt.fallback,
                compatible_surface: None,
                apply_limit_buckets: false,
            })) {
                Ok(a) => a,
                Err(e) => {
                    last_err = format!("Couldn't find a graphics card to draw with ({e}).");
                    continue;
                }
            };
            if !attempt.fallback && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
                last_err = String::from("Only a software renderer was found.");
                continue;
            }
            match device_for(&adapter, Arc::new(|msg| eprintln!("{msg}"))) {
                Ok((device, queue)) => return Ok(Self { instance, adapter, device, queue }),
                Err(e) => last_err = e,
            }
        }
        Err(last_err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_arch = "x86")]
    fn win32_prefers_vulkan() {
        assert_eq!(gpu_attempts(true, None, None, false)[0].backends, wgpu::Backends::VULKAN);
    }

    #[test]
    #[cfg(not(target_arch = "x86"))]
    fn windows_defaults_to_dx12_before_vulkan_and_warp_fallback() {
        let plan = gpu_attempts(true, None, None, false);
        assert_eq!(plan.len(), 4);
        assert_eq!(plan[0].backends, wgpu::Backends::DX12);
        assert!(!plan[0].fallback);
        assert!(!plan[0].backends.contains(wgpu::Backends::VULKAN));
        assert_eq!(plan[1].backends, wgpu::Backends::DX12);
        assert_eq!(plan[2].backends, wgpu::Backends::VULKAN);
        assert!(!plan[2].fallback);
        assert_eq!(plan[3].backends, wgpu::Backends::DX12);
        assert!(plan[3].fallback);
    }

    #[test]
    fn explicit_backend_and_software_overrides_are_honored() {
        let vk = gpu_attempts(true, Some(wgpu::Backends::VULKAN), None, false);
        assert!(vk.iter().all(|a| a.backends == wgpu::Backends::VULKAN));
        assert!(!vk[0].fallback);
        assert!(vk.last().unwrap().fallback);

        let sw = gpu_attempts(true, None, None, true);
        assert_eq!(sw.len(), 1);
        assert_eq!(sw[0].backends, wgpu::Backends::DX12);
        assert!(sw[0].fallback);
    }

    #[test]
    fn non_windows_keeps_primary_backends_with_fallback() {
        let plan = gpu_attempts(false, None, None, false);
        assert_eq!(plan.len(), 4);
        assert_eq!(plan[0].backends, wgpu::Backends::PRIMARY);
        assert!(!plan[0].fallback);
        assert_eq!(plan[2].backends, wgpu::Backends::GL);
        assert!(!plan[2].fallback);
        assert_eq!(plan[3].backends, wgpu::Backends::PRIMARY);
        assert!(plan[3].fallback);
    }

    #[test]
    fn all_builtin_wgsl_and_agsl_shaders_validate_with_downlevel_capabilities() {
        let wgsl_sources = [
            ("quad", include_str!("shaders/quad.wgsl")),
            ("blur", include_str!("shaders/blur.wgsl")),
            ("progressive", include_str!("shaders/progressive.wgsl")),
            ("composite", include_str!("shaders/composite.wgsl")),
            ("runtime_vs", include_str!("shaders/runtime_vs.wgsl")),
        ];
        for (name, src) in wgsl_sources {
            let module = wgpu::naga::front::wgsl::parse_str(src).unwrap_or_else(|e| panic!("{name} parse: {}", e.emit_to_string(src)));
            let info = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} validate: {e}"));
            #[cfg(target_os = "windows")]
            {
                let mut out = String::new();
                let mut opts = wgpu::naga::back::hlsl::Options::default();
                opts.shader_model = wgpu::naga::back::hlsl::ShaderModel::V5_1;
                let pipeline_opts = Default::default();
                let mut w = wgpu::naga::back::hlsl::Writer::new(&mut out, &opts, &pipeline_opts);
                w.write(&module, &info, None).unwrap_or_else(|e| panic!("{name} hlsl 5.1: {e}"));
            }
            let _ = info;
        }
        let agsl_sources = [
            ("ambient", include_str!("../shaders/ambient.agsl")),
            ("lyrics_bloom", include_str!("../shaders/lyrics_bloom.agsl")),
            ("ripple", include_str!("../shaders/ripple.agsl")),
            ("warp", include_str!("../shaders/warp.agsl")),
        ];
        for (name, src) in agsl_sources {
            let t = agsl::transpile(src).unwrap_or_else(|e| panic!("{name} transpile: {e}"));
            let module = wgpu::naga::front::glsl::Frontend::default()
                .parse(&wgpu::naga::front::glsl::Options::from(wgpu::naga::ShaderStage::Fragment), &t.glsl)
                .unwrap_or_else(|e| panic!("{name} glsl: {}", e.emit_to_string(&t.glsl)));
            let info = wgpu::naga::valid::Validator::new(
                wgpu::naga::valid::ValidationFlags::all(),
                wgpu::naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .unwrap_or_else(|e| panic!("{name} validate: {e}"));
            #[cfg(target_os = "windows")]
            {
                let mut out = String::new();
                let mut opts = wgpu::naga::back::hlsl::Options::default();
                opts.shader_model = wgpu::naga::back::hlsl::ShaderModel::V5_1;
                let pipeline_opts = Default::default();
                let mut w = wgpu::naga::back::hlsl::Writer::new(&mut out, &opts, &pipeline_opts);
                w.write(&module, &info, None).unwrap_or_else(|e| panic!("{name} hlsl 5.1: {e}"));
            }
            let _ = info;
        }
    }
}
