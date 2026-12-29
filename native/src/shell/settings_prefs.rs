// typed access to AppSettings and its shared prefs json, so saved settings keep the same shape they always had

use crate::audio::eq::{Band, BandKind, EqSettings};
use crate::gfx::BlurQuality;
use mochy_core::library::AppSettings;
use serde_json::{json, Value};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Category {
    AudioLab,
    Playback,
    NowPlaying,
    Behavior,
    Appearance,
    Storage,
    Devices,
    Integrations,
    Modules,
    Profiles,
    Local,
    Advanced,
    Experimental,
}

impl Category {
    pub(crate) const ALL: [Category; 13] = [
        Category::AudioLab,
        Category::Playback,
        Category::NowPlaying,
        Category::Behavior,
        Category::Appearance,
        Category::Integrations,
        Category::Modules,
        Category::Storage,
        Category::Devices,
        Category::Profiles,
        Category::Local,
        Category::Advanced,
        Category::Experimental,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::AudioLab => "Audio Lab",
            Self::Playback => "Playback",
            Self::NowPlaying => "Now playing",
            Self::Behavior => "App behaviour",
            Self::Appearance => "Customisation",
            Self::Storage => "Storage",
            Self::Devices => "Device integration",
            Self::Integrations => "Integrations",
            Self::Modules => "Modules",
            Self::Profiles => "Profiles",
            Self::Local => "Local music",
            Self::Advanced => "Advanced",
            Self::Experimental => "Experimental",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::AudioLab => "volume",
            Self::Playback => "play",
            Self::NowPlaying => "lyrics",
            Self::Behavior => "pointer",
            Self::Appearance => "sparkles",
            Self::Storage => "download",
            Self::Devices => "swap",
            Self::Integrations => "share",
            Self::Modules => "flask",
            Self::Profiles => "artist",
            Self::Local => "music",
            Self::Advanced => "settings",
            Self::Experimental => "flask",
        }
    }

    pub(crate) fn from_str(s: &str) -> Option<Self> {
        match s {
            "audiolab" | "audio" => Some(Self::AudioLab),
            "playback" => Some(Self::Playback),
            "nowplaying" | "lyrics" => Some(Self::NowPlaying),
            "behavior" | "behaviour" => Some(Self::Behavior),
            "appearance" | "customisation" => Some(Self::Appearance),
            "storage" => Some(Self::Storage),
            "devices" | "link" => Some(Self::Devices),
            "integrations" | "discord" | "scrobble" | "lastfm" => Some(Self::Integrations),
            "modules" | "module" => Some(Self::Modules),
            "profiles" | "profile" => Some(Self::Profiles),
            "local" => Some(Self::Local),
            "advanced" => Some(Self::Advanced),
            "experimental" | "exp" | "labs" => Some(Self::Experimental),
            _ => None,
        }
    }
}

pub(crate) struct SearchEntry {
    pub title: &'static str,
    pub keywords: &'static str,
    pub cat: Category,
    pub sub: Option<&'static str>,
}

pub(crate) const SEARCH_INDEX: &[SearchEntry] = &[
    SearchEntry { title: "Equalizer", keywords: "eq bands presets preamp", cat: Category::AudioLab, sub: Some("eq") },
    SearchEntry { title: "Audio Effects", keywords: "mono reverb reverberación effects efectos", cat: Category::AudioLab, sub: Some("effects") },
    SearchEntry { title: "8D Audio", keywords: "spatial rotation speed depth audio 8d espacial rotación profundidad", cat: Category::AudioLab, sub: Some("effects") },
    SearchEntry { title: "Audio normalization", keywords: "normalize loudness volume even out songs normalización nivelar canciones", cat: Category::AudioLab, sub: Some("effects") },
    SearchEntry { title: "Audio Quality", keywords: "bitrate auto high low stream", cat: Category::AudioLab, sub: Some("quality") },
    SearchEntry { title: "Pause when muted", keywords: "mute pause", cat: Category::Playback, sub: None },
    SearchEntry { title: "Save last state", keywords: "remember queue restart", cat: Category::Playback, sub: None },
    SearchEntry { title: "Keep shuffle on", keywords: "persistent shuffle", cat: Category::Playback, sub: None },
    SearchEntry { title: "Skip silence", keywords: "trim quiet", cat: Category::Playback, sub: None },
    SearchEntry { title: "Autoplay", keywords: "endless radio infinite continue", cat: Category::Playback, sub: None },
    SearchEntry { title: "Crossfade", keywords: "transition gapless fade blend mix audio lab", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "CrossMix", keywords: "beat tempo dj energy ritmo mezcla", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "Keep gapless albums", keywords: "same album gapless continuous álbumes sin pausas", cat: Category::AudioLab, sub: Some("transition") },
    SearchEntry { title: "Lyrics source", keywords: "provider auto apple musixmatch lrclib", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Player style", keywords: "square cover edge full player look lyrics fade estilo del reproductor cuadrado de borde a borde", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Monochrome", keywords: "conductor streamer proveedores music providers", cat: Category::Integrations, sub: None },
    SearchEntry { title: "Discord", keywords: "rich presence status rpc", cat: Category::Integrations, sub: Some("discord") },
    SearchEntry { title: "Last.fm", keywords: "scrobble lastfm audioscrobbler", cat: Category::Integrations, sub: Some("lastfm") },
    SearchEntry { title: "ListenBrainz", keywords: "scrobble listenbrainz", cat: Category::Integrations, sub: Some("listenbrainz") },
    SearchEntry { title: "Modules", keywords: "addon plugin extension source lyrics", cat: Category::Modules, sub: None },
    SearchEntry { title: "Profiles", keywords: "account people passcode password lock switch", cat: Category::Profiles, sub: None },
    SearchEntry { title: "Updates", keywords: "update version github release", cat: Category::Advanced, sub: None },
    SearchEntry { title: "Lyrics text size", keywords: "scale size font", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Romanise lyrics", keywords: "romaji korean hangul pinyin", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Readings in Hangul (Japanese, Chinese)", keywords: "korean hangul pronunciation japanese chinese 한글 발음", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Apple Music animated covers", keywords: "animated covers apple music tidal motion canvas moving background mirror", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality animated covers", keywords: "sharpest best quality hd animated covers motion canvas", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "YouTube video background", keywords: "youtube video music video cover mv", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Distance blur", keywords: "lyrics blur", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "High quality bloom", keywords: "glow bloom lyrics", cat: Category::NowPlaying, sub: None },
    SearchEntry { title: "Data saver", keywords: "bandwidth low", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Language", keywords: "language idioma langue sistema korean english spanish french portuguese 한국어 언어 español français português", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Background restriction", keywords: "background ram memory battery sleep light low power", cat: Category::Behavior, sub: None },
    SearchEntry { title: "Hide explicit songs", keywords: "explicit filter home", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Keep playing in tray when closed", keywords: "tray close background minimize indicator", cat: Category::Behavior, sub: None },
    #[cfg(target_os = "linux")]
    SearchEntry { title: "Show playback buttons in top bar", keywords: "tray panel gnome top bar pill buttons controls", cat: Category::Behavior, sub: None },
    //some olaceholder for corner sadius
    SearchEntry { title: "Cover rounding", keywords: "corner radius artwork", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Auto-advance Home hero", keywords: "hero carousel", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animated ambient backdrop", keywords: "background colors", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur", keywords: "glass frosted", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Graphics settings", keywords: "performance low resources gpu light lag fps balanced compatibility rendimiento equilibrado compatibilidad", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Blur quality", keywords: "blur ultra low high gpu smooth blocky", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Animations", keywords: "motion springs", cat: Category::Appearance, sub: None },
    SearchEntry { title: "Storage & backups", keywords: "cache export import json", cat: Category::Storage, sub: None },
    SearchEntry { title: "Device integration", keywords: "phone pair remote sync", cat: Category::Devices, sub: None },
    SearchEntry { title: "Local music folders", keywords: "flac mp3 m4a local", cat: Category::Local, sub: None },
    SearchEntry { title: "Use my source order", keywords: "lyrics provider order priority custom sort override", cat: Category::Advanced, sub: None },
    SearchEntry { title: "First-user onboarding", keywords: "welcome setup intro wizard", cat: Category::Experimental, sub: None },
];

#[derive(Clone, Copy)]
pub(crate) struct EqPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub gains: [f32; 6],
}

// the default 6 band equalizer layout
pub(crate) const EQ_FREQS: [f32; 6] = [60.0, 230.0, 910.0, 3600.0, 7500.0, 14000.0];
pub(crate) const EQ_LABELS: [&str; 6] = ["60", "230", "910", "3.6k", "7.5k", "14k"];
pub(crate) const EQ_TYPES: [&str; 6] = ["LSC", "PK", "PK", "PK", "PK", "HSC"];

pub(crate) const EQ_PRESETS: &[EqPreset] = &[
    EqPreset { id: "flat", name: "Flat", gains: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
    EqPreset { id: "bass", name: "Bass nya mendat mendut", gains: [5.5, 3.0, 0.0, -0.5, 0.5, 1.0] },
    EqPreset { id: "vocal", name: "Vocal", gains: [-1.5, 0.5, 3.5, 4.0, 1.5, -0.5] },
    EqPreset { id: "warm", name: "Warm", gains: [3.0, 2.5, 0.5, -1.5, -2.0, -2.5] },
    EqPreset { id: "bright", name: "Bright", gains: [-1.0, 0.0, 1.0, 2.5, 4.0, 4.5] },
    EqPreset { id: "vshape", name: "V-Shape", gains: [4.5, 1.5, -2.5, -1.0, 2.5, 4.5] },
    EqPreset { id: "late", name: "Late Night", gains: [-3.5, 1.0, 2.0, 1.5, -1.0, -3.0] },
];

pub(crate) fn bento(settings: &AppSettings) -> bool {
    pref_bool(settings, &["appearance", "bento"], true)
}

pub(crate) fn pref_bool(settings: &AppSettings, path: &[&str], default: bool) -> bool {
    dig(&settings.prefs, path).and_then(Value::as_bool).unwrap_or(default)
}

pub(crate) fn pref_f32(settings: &AppSettings, path: &[&str], default: f32) -> f32 {
    dig(&settings.prefs, path).and_then(Value::as_f64).map(|v| v as f32).unwrap_or(default)
}

pub(crate) fn pref_str<'a>(settings: &'a AppSettings, path: &[&str], default: &'a str) -> &'a str {
    dig(&settings.prefs, path).and_then(Value::as_str).unwrap_or(default)
}

pub(crate) fn set_pref(settings: &mut AppSettings, path: &[&str], val: Value) {
    if !settings.prefs.is_object() {
        settings.prefs = json!({});
    }
    let mut cur = &mut settings.prefs;
    for &key in &path[..path.len().saturating_sub(1)] {
        if !cur.get(key).is_some_and(Value::is_object) {
            cur[key] = json!({});
        }
        cur = &mut cur[key];
    }
    if let Some(&last) = path.last() {
        cur[last] = val;
    }
}

fn dig<'a>(root: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = root;
    for &key in path {
        cur = cur.get(key)?;
    }
    Some(cur)
}

// reads the 6-band EQ gains from settings.prefs.audioLab.eq.nodes (falling back to flat)
pub(crate) fn eq_gains(settings: &AppSettings) -> [f32; 6] {
    let mut gains = [0.0f32; 6];
    if let Some(arr) = dig(&settings.prefs, &["audioLab", "eq", "nodes"]).and_then(Value::as_array) {
        for (i, slot) in gains.iter_mut().enumerate() {
            if let Some(g) = arr.get(i).and_then(|n| n.get("gain")).and_then(Value::as_f64) {
                *slot = (g as f32).clamp(-12.0, 12.0);
            }
        }
    }
    gains
}

pub(crate) fn set_eq_gains(settings: &mut AppSettings, gains: [f32; 6], preset_id: &str) {
    let nodes: Vec<Value> = (0..6)
        .map(|i| {
            json!({
                "id": format!("b{i}"),
                "type": EQ_TYPES[i],
                "freq": EQ_FREQS[i],
                "gain": (gains[i] * 10.0).round() / 10.0,
                "q": if i == 0 || i == 5 { 0.71 } else { 1.41 },
                "enabled": true,
            })
        })
        .collect();
    set_pref(settings, &["audioLab", "eq", "nodes"], Value::Array(nodes));
    set_pref(settings, &["audioLab", "eq", "presetId"], Value::String(preset_id.to_string()));
}

const SAVED_EQ_PRESETS: &[&str] = &["audioLab", "eq", "savedPresets"];
const EQ_PRESET_ID: &[&str] = &["audioLab", "eq", "presetId"];
pub(crate) const EQ_USER_PRESET_PREFIX: &str = "user:";

pub(crate) fn saved_eq_presets(settings: &AppSettings) -> impl Iterator<Item = &str> {
    dig(&settings.prefs, SAVED_EQ_PRESETS)
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|presets| presets.keys().map(String::as_str))
}

pub(crate) fn save_eq_preset(settings: &mut AppSettings, name: &str) {
    let preset = json!({
        "gains": eq_gains(settings),
        "preamp": pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0),
        "autoPreamp": pref_bool(settings, &["audioLab", "eq", "autoPreamp"], true),
    });
    set_pref(settings, &["audioLab", "eq", "savedPresets", name], preset);
    set_pref(settings, EQ_PRESET_ID, json!(format!("{EQ_USER_PRESET_PREFIX}{name}")));
}

pub(crate) fn apply_eq_preset(settings: &mut AppSettings, name: &str) {
    let Some(preset) = dig(&settings.prefs, &["audioLab", "eq", "savedPresets", name]) else { return };
    let Ok(gains) = serde_json::from_value::<[f32; 6]>(preset["gains"].clone()) else { return };
    let preamp = preset["preamp"].as_f64().unwrap_or(0.0).clamp(-12.0, 12.0);
    let auto_preamp = preset["autoPreamp"].as_bool().unwrap_or(true);
    set_eq_gains(settings, gains.map(|gain| gain.clamp(-12.0, 12.0)), &format!("{EQ_USER_PRESET_PREFIX}{name}"));
    set_pref(settings, &["audioLab", "eq", "preamp"], json!(preamp));
    set_pref(settings, &["audioLab", "eq", "autoPreamp"], json!(auto_preamp));
    set_pref(settings, &["audioLab", "eq", "enabled"], json!(true));
}

pub(crate) fn clear_saved_eq_selection(settings: &mut AppSettings) {
    if pref_str(settings, EQ_PRESET_ID, "").starts_with(EQ_USER_PRESET_PREFIX) {
        set_pref(settings, EQ_PRESET_ID, json!("custom"));
    }
}

pub(crate) fn delete_eq_preset(settings: &mut AppSettings, name: &str) {
    if let Some(presets) = settings.prefs.pointer_mut("/audioLab/eq/savedPresets").and_then(Value::as_object_mut) {
        presets.remove(name);
    }
    if pref_str(settings, EQ_PRESET_ID, "").strip_prefix(EQ_USER_PRESET_PREFIX) == Some(name) {
        clear_saved_eq_selection(settings);
    }
}

// builds the live biquad EqSettings sent straight to the audio player
pub(crate) fn build_eq_settings(settings: &AppSettings) -> EqSettings {
    let enabled = pref_bool(settings, &["audioLab", "eq", "enabled"], false);
    let auto_preamp = pref_bool(settings, &["audioLab", "eq", "autoPreamp"], true);
    let user_preamp = pref_f32(settings, &["audioLab", "eq", "preamp"], 0.0).clamp(-12.0, 12.0);
    let gains = eq_gains(settings);
    let bands: Vec<Band> = (0..6)
        .map(|i| Band {
            kind: BandKind::parse(EQ_TYPES[i]),
            freq: EQ_FREQS[i],
            gain_db: gains[i],
            q: if i == 0 || i == 5 { 0.71 } else { 1.41 },
            enabled: true,
        })
        .collect();
    let mut eq = EqSettings { enabled, preamp_db: user_preamp, bands };
    if auto_preamp {
        // drop headroom by peak boost across audible frequencies so loud boosts never clip
        let mut max_boost = 0.0f32;
        for step in 0..32 {
            let f = 20.0 * (1000.0f32).powf(step as f32 / 31.0);
            let db = crate::audio::eq::curve_db(&EqSettings { preamp_db: 0.0, ..eq.clone() }, f, 48_000.0);
            max_boost = max_boost.max(db);
        }
        eq.preamp_db = (user_preamp - max_boost).clamp(-18.0, 12.0);
    }
    eq
}

// The hardware default is process-local; the user's saved profile remains portable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum GraphicsProfile { Auto, Light, Full }

impl GraphicsProfile {
    fn from_probe(code: Option<i32>) -> Self {
        match code {
            Some(11) => Self::Full,
            Some(12) => Self::Light,
            _ => Self::Auto,
        }
    }

    fn parse(value: &str) -> Self {
        match value {
            "light" => Self::Light,
            "full" => Self::Full,
            _ => Self::Auto,
        }
    }

    fn is_light(self, weak_gpu: bool) -> bool {
        match self {
            Self::Auto => weak_gpu,
            Self::Light => true,
            Self::Full => false,
        }
    }
}

static GRAPHICS: std::sync::OnceLock<(bool, Option<GraphicsProfile>)> = std::sync::OnceLock::new();

// Windows reports installed usable RAM without a new dependency or subprocess.
#[cfg(windows)]
fn low_system_memory() -> bool {
    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status: MemoryStatus = unsafe { std::mem::zeroed() };
    status.length = std::mem::size_of::<MemoryStatus>() as u32;
    // SAFETY: status has the documented MEMORYSTATUSEX layout and its size is set above.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) } != 0;
    ok && status.total_phys > 0 && status.total_phys <= 8 * 1024 * 1024 * 1024
}

#[cfg(not(windows))]
fn low_system_memory() -> bool { false }

// Run the installer's isolated probe only when the graphics settings are viewed.
// Never write its result to the user's selected profile.
#[cfg(windows)]
pub(crate) fn suggested_profile(wake: &crate::backend::Wake) -> Option<GraphicsProfile> {
    use std::sync::{Once, OnceLock};
    static START: Once = Once::new();
    static RESULT: OnceLock<GraphicsProfile> = OnceLock::new();
    START.call_once(|| {
        let wake = wake.clone();
        let worker = std::thread::Builder::new().name("graphics-check".into()).spawn(move || {
            let _ = RESULT.set(GraphicsProfile::from_probe(run_probe()));
            wake();
        });
        if worker.is_err() { let _ = RESULT.set(GraphicsProfile::Auto); }
    });
    RESULT.get().copied()
}

#[cfg(windows)]
fn run_probe() -> Option<i32> {
    use std::os::windows::process::CommandExt;
    use std::time::{Instant, Duration};
    let mut child = std::process::Command::new(std::env::current_exe().ok()?)
        .arg("--graphics-probe").creation_flags(0x08000000).spawn().ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.code(),
            Ok(None) if start.elapsed() < Duration::from_secs(6) =>
                std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(not(windows))]
pub(crate) fn suggested_profile(_: &crate::backend::Wake) -> Option<GraphicsProfile> {
    Some(GraphicsProfile::Auto)
}

// Installer exit codes. Unknown hardware stays adaptive.
#[cfg(any(windows, test))]
fn recommendation(device: wgpu::DeviceType, threads: usize, limited_memory: bool, p90: Option<std::time::Duration>) -> i32 {
    use wgpu::DeviceType::*;
    match device {
        Cpu | VirtualGpu => 12,
        _ if threads <= 2 || (threads <= 4 && limited_memory) => 12,
        _ if p90.is_some_and(|t| t.as_secs_f64() > 1.0 / 30.0) => 12,
        IntegratedGpu | DiscreteGpu if threads >= 8 && !limited_memory
            && p90.is_some_and(|t| t.as_secs_f64() <= 1.0 / 60.0) => 11,
        _ => 10,
    }
}

#[cfg(windows)]
pub(crate) fn recommended_graphics(gpu: &crate::gfx::Gpu) -> i32 {
    let device = gpu.adapter.get_info().device_type;
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let limited = low_system_memory();
    if recommendation(device, threads, limited, None) == 12 { return 12; }
    recommendation(device, threads, limited, crate::gfx::probe_frame_time(gpu))
}

#[test]
fn installer_recommendations() {
    assert_eq!(GraphicsProfile::from_probe(Some(10)), GraphicsProfile::Auto);
    assert_eq!(GraphicsProfile::from_probe(Some(11)), GraphicsProfile::Full);
    assert_eq!(GraphicsProfile::from_probe(Some(12)), GraphicsProfile::Light);
    assert_eq!(GraphicsProfile::from_probe(None), GraphicsProfile::Auto);
    use wgpu::DeviceType::*;
    let ms = |n| Some(std::time::Duration::from_millis(n));
    for gpu in [IntegratedGpu, DiscreteGpu] {
        assert_eq!(recommendation(gpu, 16, false, ms(16)), 11);
        assert_eq!(recommendation(gpu, 16, false, ms(17)), 10);
        assert_eq!(recommendation(gpu, 16, false, ms(34)), 12);
        assert_eq!(recommendation(gpu, 16, false, None), 10);
        assert_eq!(recommendation(gpu, 8, true, ms(8)), 10);
        assert_eq!(recommendation(gpu, 4, true, ms(8)), 12);
    }
    assert_eq!(recommendation(Cpu, 16, false, ms(8)), 12);
    assert_eq!(recommendation(Other, 8, false, ms(8)), 10);
}

pub(crate) fn init_graphics_profile(device: wgpu::DeviceType) {
    let weak_gpu = matches!(device,
        wgpu::DeviceType::IntegratedGpu | wgpu::DeviceType::Cpu | wgpu::DeviceType::VirtualGpu);
    let low_cpu = std::thread::available_parallelism().is_ok_and(|n| n.get() <= 4);
    let weak = !crate::system::MOBILE && (weak_gpu || low_cpu || low_system_memory());
    let override_mode = std::env::var("MOCHY_GRAPHICS_PROFILE").ok().and_then(|v| match v.as_str() {
        "light" => Some(GraphicsProfile::Light),
        "full" => Some(GraphicsProfile::Full),
        _ => None,
    });
    let fallback = (device == wgpu::DeviceType::Cpu).then_some(GraphicsProfile::Light);
    let _ = GRAPHICS.set((weak, override_mode.or(fallback)));
}

pub(crate) fn graphics_profile(s: &AppSettings) -> GraphicsProfile {
    GraphicsProfile::parse(pref_str(s, &["appearance", "graphicsProfile"], "auto"))
}

pub(crate) fn light_graphics(s: &AppSettings) -> bool {
    let (weak, forced) = GRAPHICS.get().copied().unwrap_or((false, None));
    forced.unwrap_or_else(|| graphics_profile(s)).is_light(weak)
}

pub(crate) fn ambient_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && s.animated_backgrounds
}

pub(crate) fn hero_auto_turn_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && s.hero_auto_turn
}

// convenience getters for settings read every frame by Shell / Lyrics / Home
pub(crate) fn blur_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["appearance", "blur"], true)
}

pub(crate) fn element_blur_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["appearance", "elementBlur"], true)
}

// ultra low stays the default since it's what the intel macs can afford every frame
pub(crate) fn blur_quality(s: &AppSettings) -> BlurQuality {
    if light_graphics(s) { return BlurQuality::UltraLow; }
    match pref_str(s, &["appearance", "blurQuality"], "ultraLow") {
        "high" => BlurQuality::High,
        "low" => BlurQuality::Low,
        _ => BlurQuality::UltraLow,
    }
}

pub(crate) fn animations_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["appearance", "animations"], true)
}

pub(crate) fn high_bloom_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["nowPlaying", "lyricsHighBloom"], s.lyrics_glow)
}

// japanese and chinese readings in hangul, on by default when the app speaks korean, the way the phone does it
pub(crate) fn hangul_readings(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "hangulReadings"], crate::i18n::korean())
}

// "system", "en", "ko", "es", "fr", "pt-BR"
pub(crate) fn language(s: &AppSettings) -> &str {
    pref_str(s, &["behavior", "language"], "system")
}

pub(crate) fn romanize_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["nowPlaying", "romanizeLyrics"], true)
}

// the full player's cover as a square card with softly fading lyrics, hardcoded default unless toggled off
pub(crate) fn square_player(s: &AppSettings) -> bool {
    match pref_str(s, &["nowPlaying", "playerStyle"], "") {
        "edge" => false,
        "square" => true,
        _ => pref_bool(s, &["nowPlaying", "squarePlayer"], false),
    }
}

// covers move unless they're switched off or data saver is on, the way the phone keeps them still to save data
pub(crate) fn animated_covers_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["nowPlaying", "animatedCovers"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// sharpest animated cover quality is on by default unless turned off or data saver is active
pub(crate) fn canvas_high_quality(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["nowPlaying", "canvasBestQuality"], true) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

// youtube music video playback in the player cover, toggled from the player sheet or settings
pub(crate) fn yt_video_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["nowPlaying", "ytVideoBackground"], false) && !pref_bool(s, &["behavior", "dataSaver"], false)
}

pub(crate) fn onboarding_completed(s: &AppSettings) -> bool {
    pref_bool(s, &["onboarding", "completed"], false)
}

pub(crate) fn profile_name(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "name"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    whoami::realname()
        .ok()
        .and_then(|n| n.split_whitespace().next().map(str::to_string))
        .unwrap_or_default()
}

pub(crate) fn profile_avatar_path(s: &AppSettings) -> Option<String> {
    let p = pref_str(s, &["profile", "avatarPath"], "").trim();
    if p.is_empty() { None } else { Some(p.to_string()) }
}

pub(crate) fn profile_card_number(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "cardNumber"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let seed_name = profile_name(s);
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in seed_name.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    let num = (hash % 89_999_999_999) + 10_000_000_000;
    format!("{num:011}")
}

fn format_date_from_unix_days(days: i64) -> String {
    // Howard Hinnant's Gregorian civil-from-days conversion
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let mon = MONTHS.get((m - 1).clamp(0, 11) as usize).copied().unwrap_or("Jan");
    format!("{mon} {d}, {year}")
}

pub(crate) fn profile_joined_label(s: &AppSettings) -> String {
    let saved = pref_str(s, &["profile", "joinedLabel"], "").trim();
    if !saved.is_empty() {
        return saved.to_string();
    }
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| (d.as_secs() / 86_400) as i64)
        .unwrap_or(0);
    format_date_from_unix_days(days)
}

pub(crate) fn ensure_profile_card_meta(s: &mut AppSettings) -> bool {
    let mut changed = false;
    if pref_str(s, &["profile", "cardNumber"], "").trim().is_empty() {
        let num = profile_card_number(s);
        set_pref(s, &["profile", "cardNumber"], json!(num));
        changed = true;
    }
    if pref_str(s, &["profile", "joinedLabel"], "").trim().is_empty() {
        let joined = profile_joined_label(s);
        set_pref(s, &["profile", "joinedLabel"], json!(joined));
        changed = true;
    }
    changed
}

pub(crate) fn high_quality_stream(s: &AppSettings) -> bool {
    if pref_bool(s, &["behavior", "dataSaver"], false) {
        return false;
    }
    s.audio_quality != "low" && s.high_quality_audio
}

pub(crate) fn autoplay_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["playback", "autoplay"], true)
}

pub(crate) const KEEP_GAPLESS_ALBUMS: &[&str] = &["playback", "keepGaplessAlbums"];
pub(crate) const TRANSITION_MODE: &[&str] = &["playback", "transition"];
pub(crate) const CROSSFADE_SECS: &[&str] = &["playback", "crossfadeSecs"];
pub(crate) const CROSSMIX_SECS: &[&str] = &["playback", "crossmixSecs"];
pub(crate) const CROSSMIX_STYLE: &[&str] = &["playback", "crossmixStyle"];
pub(crate) const CROSSMIX_LENGTH: &[&str] = &["playback", "crossmixLength"];
pub(crate) const CROSSMIX_TEMPO: &[&str] = &["playback", "crossmixTempoMatch"];
pub(crate) const CROSSMIX_ALWAYS: &[&str] = &["playback", "crossmixAlwaysMix"];
pub(crate) const CROSSMIX_STUNTS: &[&str] = &["playback", "crossmixStunts"];

pub(crate) fn crossmix_options(settings: &AppSettings) -> crate::audio::CrossmixOptions {
    use crate::audio::CrossmixOptions;
    CrossmixOptions {
        length: match pref_str(settings, CROSSMIX_LENGTH, "MEDIUM") {
            "SHORT" => 0, "LONG" => 2, _ => 1,
        },
        tempo: match pref_str(settings, CROSSMIX_TEMPO, "FULL") {
            "OFF" => 0, "GENTLE" => 1, _ => 2,
        },
        always_mix: pref_bool(settings, CROSSMIX_ALWAYS, true),
        stunts: pref_bool(settings, CROSSMIX_STUNTS, true),
    }
}
pub(crate) const AUTO_CROSSFADE_SECS: f32 = 5.0;
pub(crate) const MAX_CROSSFADE_SECS: f32 = 20.0;

// 0 means songs join with no gap and no fade
pub(crate) fn crossfade_secs(s: &AppSettings) -> f32 {
    let manual = pref_f32(s, CROSSFADE_SECS, 6.0);
    match pref_str(s, TRANSITION_MODE, "gapless") {
        "autoCrossfade" => AUTO_CROSSFADE_SECS,
        "crossfade" => manual.clamp(1.0, MAX_CROSSFADE_SECS),
        "crossmix" => pref_f32(s, CROSSMIX_SECS, manual).clamp(1.0, MAX_CROSSFADE_SECS),
        _ => 0.0,
    }
}

pub(crate) fn crossmix_enabled(settings: &AppSettings) -> bool {
    pref_str(settings, TRANSITION_MODE, "gapless") == "crossmix"
}

// the canvas also moves behind the player as its background, not only in the cover's square
pub(crate) fn canvas_background_enabled(s: &AppSettings) -> bool {
    !light_graphics(s) && pref_bool(s, &["nowPlaying", "canvasBackground"], true)
}

#[cfg(any(target_os = "linux", windows))]
pub(crate) fn close_to_tray_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "closeToTray"], true)
}

#[cfg(target_os = "linux")]
pub(crate) fn top_bar_controls_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "topBarControls"], false)
}

pub(crate) fn auto_update_check(s: &AppSettings) -> bool {
    pref_bool(s, &["updates", "autoCheck"], true)
}

// frees gpu and memory while the window sits hidden or unfocused in the background
pub(crate) fn background_restriction_enabled(s: &AppSettings) -> bool {
    pref_bool(s, &["behavior", "backgroundRestriction"], true)
}

pub(crate) fn search_matches(query: &str) -> Vec<&'static SearchEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    SEARCH_INDEX
        .iter()
        .filter(|e| {
            let translated = |s: &str| crate::i18n::tr_exact(s).is_some_and(|t| t.to_lowercase().contains(&q));
            let ko = |s: &str| crate::i18n::ko(s).is_some_and(|k| k.contains(&q));
            e.title.to_lowercase().contains(&q) || e.keywords.to_lowercase().contains(&q) || e.cat.label().to_lowercase().contains(&q) || translated(e.title) || translated(e.cat.label()) || ko(e.title) || ko(e.cat.label())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_default_preserves_explicit_languages_and_player_style() {
        let mut s = AppSettings::default();
        assert_eq!(language(&s), "system");
        assert!(!square_player(&s));
        set_pref(&mut s, &["nowPlaying", "playerStyle"], json!("square"));
        for code in ["es", "en", "ko", "fr", "pt-BR", "system"] {
            set_pref(&mut s, &["behavior", "language"], json!(code));
            assert_eq!(language(&s), code);
            assert!(square_player(&s));
        }
        assert!(search_matches("cuadrado").iter().any(|e| e.title == "Player style"));
        assert!(search_matches("idioma").iter().any(|e| e.title == "Language"));
    }

    #[test]
    fn search_finds_settings_across_categories() {
        assert!(search_matches("equalizer").iter().any(|e| e.cat == Category::AudioLab));
        assert!(search_matches("phone").iter().any(|e| e.cat == Category::Devices));
        assert!(search_matches("bloom").iter().any(|e| e.cat == Category::NowPlaying));
        assert!(search_matches("onboarding").iter().any(|e| e.cat == Category::Experimental));
        assert!(search_matches("descriptions").is_empty());
        assert!(search_matches("한글").iter().any(|e| e.cat == Category::NowPlaying));
    }

    #[test]
    fn eq_auto_preamp_prevents_clipping() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["audioLab", "eq", "enabled"], json!(true));
        set_pref(&mut s, &["audioLab", "eq", "autoPreamp"], json!(true));
        set_eq_gains(&mut s, [6.0, 0.0, 0.0, 0.0, 0.0, 0.0], "custom");
        let built = build_eq_settings(&s);
        assert!(built.enabled);
        assert!(built.preamp_db <= -5.5, "expected negative preamp headroom, got {}", built.preamp_db);
    }

    #[test]
    fn named_eq_presets_survive_settings_reload_and_keep_headroom() {
        let mut settings = AppSettings::default();
        assert_eq!(saved_eq_presets(&settings).count(), 0);

        let gains = [3.5, 2.0, -1.0, 0.0, 3.5, -0.5];
        set_eq_gains(&mut settings, gains, "custom");
        set_pref(&mut settings, &["audioLab", "eq", "preamp"], json!(-4.0));
        set_pref(&mut settings, &["audioLab", "eq", "autoPreamp"], json!(false));
        save_eq_preset(&mut settings, "Auriculares");

        let mut restored: AppSettings = serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
        set_eq_gains(&mut restored, [0.0; 6], "flat");
        set_pref(&mut restored, &["audioLab", "eq", "preamp"], json!(0.0));
        set_pref(&mut restored, &["audioLab", "eq", "autoPreamp"], json!(true));
        apply_eq_preset(&mut restored, "Auriculares");
        let eq = build_eq_settings(&restored);
        assert!(eq.enabled);
        assert_eq!(eq.preamp_db, -4.0);
        assert_eq!(eq_gains(&restored), gains);
        assert_eq!(pref_str(&restored, EQ_PRESET_ID, ""), "user:Auriculares");

        set_pref(&mut restored, &["audioLab", "eq", "preamp"], json!(-2.0));
        save_eq_preset(&mut restored, "Auriculares");
        apply_eq_preset(&mut restored, "Auriculares");
        assert_eq!(saved_eq_presets(&restored).collect::<Vec<_>>(), ["Auriculares"]);
        assert_eq!(build_eq_settings(&restored).preamp_db, -2.0);
        delete_eq_preset(&mut restored, "Auriculares");
        assert_eq!(saved_eq_presets(&restored).count(), 0);
        assert_eq!(pref_str(&restored, EQ_PRESET_ID, ""), "custom");
        assert_eq!(eq_gains(&restored), gains);
    }

    #[test]
    fn profile_card_metadata_initializes_and_formats_dates() {
        assert_eq!(format_date_from_unix_days(0), "Jan 1, 1970");
        assert_eq!(format_date_from_unix_days(20_426), "Dec 4, 2025");
        let mut s = AppSettings::default();
        set_pref(&mut s, &["profile", "name"], json!("Kuldip"));
        assert!(ensure_profile_card_meta(&mut s));
        let num = profile_card_number(&s);
        assert_eq!(num.len(), 11);
        assert!(num.chars().all(|c| c.is_ascii_digit()));
        assert!(!ensure_profile_card_meta(&mut s));
    }

    #[test]
    fn graphics_profile_auto_and_manual_overrides() {
        assert!(GraphicsProfile::Auto.is_light(true));
        assert!(!GraphicsProfile::Auto.is_light(false));
        assert!(GraphicsProfile::Light.is_light(false));
        assert!(!GraphicsProfile::Full.is_light(true));
        assert_eq!(GraphicsProfile::parse("invalid"), GraphicsProfile::Auto);
    }

    #[test]
    fn light_graphics_disables_effects_without_overwriting_preferences() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["appearance", "graphicsProfile"], json!("light"));
        set_pref(&mut s, &["appearance", "blurQuality"], json!("high"));
        set_pref(&mut s, &["nowPlaying", "ytVideoBackground"], json!(true));
        assert!(!blur_enabled(&s));
        assert!(!element_blur_enabled(&s));
        assert!(!animations_enabled(&s));
        assert!(!ambient_enabled(&s));
        assert!(!high_bloom_enabled(&s));
        assert!(!animated_covers_enabled(&s));
        assert!(!yt_video_enabled(&s));
        assert!(!hero_auto_turn_enabled(&s));
        assert_eq!(blur_quality(&s), BlurQuality::UltraLow);
        set_pref(&mut s, &["appearance", "graphicsProfile"], json!("full"));
        assert!(blur_enabled(&s));
        assert!(animations_enabled(&s));
        assert!(ambient_enabled(&s));
        assert!(yt_video_enabled(&s));
        assert_eq!(blur_quality(&s), BlurQuality::High);
    }

    #[test]
    fn explicit_style_takes_priority_over_imported_bento_preference() {
        let mut s = AppSettings::default();
        set_pref(&mut s, &["nowPlaying", "squarePlayer"], json!(true));
        assert!(square_player(&s));
        set_pref(&mut s, &["nowPlaying", "playerStyle"], json!("edge"));
        assert!(!square_player(&s));
        set_pref(&mut s, &["nowPlaying", "playerStyle"], json!("square"));
        assert!(square_player(&s));
    }
}
