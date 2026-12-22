//! The graphics adapter MailCraft's window is drawn with.
//!
//! On Windows only DirectX 12 starts, and the adapter is picked here: a real GPU first, the one
//! Windows lists first (its Graphics settings' choice for MailCraft, which saves power unless the
//! user chose otherwise), WARP (Windows' own software renderer, which DirectX 12 lists as
//! "Microsoft Basic Render Driver") when there is none. wgpu otherwise starts Vulkan and OpenGL too. On a PC without a GPU those
//! find only leftover or overlay drivers and Windows' OpenGL 1.1 software renderer, and the
//! window never opened: the process stayed in the background holding the data files, so later
//! launches were told another copy had them open. DirectX 12 works there through WARP.
//!
//! Drawing with WARP costs the processor dearly (each frame keeps every core busy for a tenth of a
//! second or more, issue #168), so when DirectX 12 offers nothing else the log names the display
//! drivers Windows has ([`software_why`]): Windows' own basic driver, or a card whose driver has
//! no DirectX 12 wgpu takes (resource binding tier 2 and feature level 11_0 at least). Vulkan
//! isn't tried then: the cards whose makers ship a Vulkan driver for Windows (NVIDIA's from
//! Kepler, AMD's from GCN, Intel's from Skylake) have a DirectX 12 one wgpu takes, and on PCs
//! without one, starting Vulkan (with OpenGL) loaded leftover and overlay drivers and kept the
//! window from opening (above).
//!
//! `WGPU_BACKEND` still chooses the backends (and then wgpu picks the adapter, as before),
//! `WGPU_POWER_PREF=low` puts an integrated GPU before a discrete one (`high` the other way), and
//! `WGPU_FORCE_FALLBACK_ADAPTER=1` draws with WARP, as a PC without a GPU does. The shaders are
//! compiled with FXC, part of Windows (`WGPU_DX12_COMPILER` chooses another): wgpu's default loads
//! whichever `dxcompiler.dll` the DLL search path finds, and one without its `dxil.dll` loses the
//! device before the first frame.
//!
//! Everywhere, what the Craft apps learnt on users' machines:
//! - the device asks for what the adapter has ([`device_limits`]): egui-wgpu asks for fixed limits,
//!   which some GPUs fall short of, and for 8192-pixel textures at most, so a window wider than that
//!   (3440 points at 250%) panicked configuring its surface;
//! - on Intel Macs wgpu's indirect-call validation shaders are left out: Metal's Intel compiler
//!   aborts on them and the window never opens (MailCraft draws nothing indirect);
//! - on Linux and the BSDs the window is drawn on the GPU the desktop runs on, not always the
//!   discrete one, which on a PRIME laptop showed stale or garbled frames;
//! - once the window has drawn its first frames, a wgpu error is logged rather than ending the app
//!   ([`log_errors`]); before that it still ends the start, which then says why.
//!
//! On a Mac whose graphics have no Metal (Macs from before 2012 that OpenCore Legacy Patcher runs a
//! newer macOS on, issue #373), Metal finds no adapter and the window never opened: there it's
//! drawn with OpenGL, through eframe's glow renderer ([`draw_with`]). `MAILCRAFT_RENDERER=gl`
//! draws with OpenGL on any Mac (for a Metal driver that misbehaves), `MAILCRAFT_RENDERER=wgpu`
//! with Metal, as PdfCraft's `PDFCRAFT_RENDERER` does.

use eframe::wgpu::{self, DeviceType, PowerPreference};

/// The order adapters are tried in (lowest first): a real GPU, then one of unknown or virtual
/// kind, then software. Among real GPUs, `prefer` puts the discrete one first (high performance)
/// or the integrated one (low power); with no preference they rank alike, so the order Windows
/// lists them in decides: the GPU its Graphics settings give MailCraft first (issue #246: always
/// the discrete one, it drew a mail client on a laptop's gaming GPU, against Windows' choice).
pub fn rank(device: DeviceType, prefer: PowerPreference) -> u8 {
    match (device, prefer) {
        (DeviceType::DiscreteGpu, PowerPreference::LowPower) | (DeviceType::IntegratedGpu, PowerPreference::HighPerformance) => 2,
        (DeviceType::DiscreteGpu | DeviceType::IntegratedGpu, _) => 1,
        (DeviceType::Other, _) => 3,
        (DeviceType::VirtualGpu, _) => 4,
        (DeviceType::Cpu, _) => 5,
    }
}

/// One adapter as the choice sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub device: DeviceType,
    /// It can present to the window.
    pub draws: bool,
}

/// What DirectX 12 offering nothing at all is said as.
pub const NONE_FOUND: &str = "DirectX 12 found no graphics adapter, not even Windows' software renderer";

/// The first Windows build (Windows 10 version 1709; Windows Server 2019 is later) whose software
/// renderer, WARP, has DirectX 12's feature levels 12_0 and 12_1. wgpu takes no adapter short of
/// what those bring (resource binding tier 2), and on Windows Server 2016 over Remote Desktop,
/// without a graphics card, DirectX 12 offered it none at all (issue #256).
pub const WARP_12_BUILD: u32 = 16299;

/// What the message box advises when the window couldn't open for `why`, on `windows` build
/// `build`: the graphics driver, and on Windows the variable that draws with WARP, unless WARP
/// wasn't found either; then, on a Windows older than [`WARP_12_BUILD`], that it's too old.
pub fn advice(why: &str, windows: bool, build: Option<u32>) -> String {
    let driver = "This is usually the graphics driver. Updating it may help";
    if !windows {
        return format!("{driver}.");
    }
    if !why.contains(NONE_FOUND) {
        return format!(
            "{driver}, or starting MailCraft with the environment variable WGPU_FORCE_FALLBACK_ADAPTER=1, which draws it with Windows' software renderer."
        );
    }
    match build.filter(|b| *b < WARP_12_BUILD) {
        Some(b) => format!(
            "This Windows (build {b}) is older than Windows 10 version 1709 and Windows Server 2019, whose software renderer draws \
             MailCraft where there's no graphics card to draw with, as over Remote Desktop. Here it needs a graphics card whose driver \
             has DirectX 12 (over Remote Desktop, with the policy \"Use hardware graphics adapters for all Remote Desktop Services \
             sessions\" on), or a newer Windows."
        ),
        None => format!("{driver}."),
    }
}

/// This Windows' build number, from the registry: Windows tells a program with no version
/// manifest that it runs on Windows 8.
#[cfg(windows)]
pub fn windows_build() -> Option<u32> {
    use winsafe::{HKEY, RegistryValue, co};
    match HKEY::LOCAL_MACHINE.RegGetValue(Some(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion"), Some("CurrentBuild"), co::RRF::RT_ANY) {
        Ok(RegistryValue::Sz(text)) => text.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(not(windows))]
pub fn windows_build() -> Option<u32> {
    None
}

/// The most display drivers [`display_drivers`] names (Windows' list; elsewhere it names none).
#[cfg(any(windows, test))]
pub const DRIVERS_MAX: usize = 16;

/// The display drivers Windows has installed, by name and version, from the registry's display
/// device class (a card taken out without being uninstalled can still be there). Read only when
/// DirectX 12 offers no graphics card, for the log ([`software_why`]).
#[cfg(windows)]
pub fn display_drivers() -> Vec<(String, String)> {
    use winsafe::{HKEY, RegistryValue, co};
    const DISPLAY_CLASS: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let Ok(class) = HKEY::LOCAL_MACHINE.RegOpenKeyEx(Some(DISPLAY_CLASS), co::REG_OPTION::default(), co::KEY::READ) else { return Vec::new() };
    let Ok(keys) = class.RegEnumKeyEx() else { return Vec::new() };
    let text = |key: &str, value: &str| match class.RegGetValue(Some(key), Some(value), co::RRF::RT_ANY) {
        Ok(RegistryValue::Sz(t)) => Some(t.trim().to_string()).filter(|t| !t.is_empty()),
        _ => None,
    };
    // Each driver's key is numbered (0000, 0001…); the others (Configuration, Properties) name none.
    keys.filter_map(Result::ok)
        .filter_map(|k| text(&k, "DriverDesc").map(|name| (name, text(&k, "DriverVersion").unwrap_or_default())))
        .take(DRIVERS_MAX)
        .collect()
}

#[cfg(not(windows))]
pub fn display_drivers() -> Vec<(String, String)> {
    Vec::new()
}

/// What the log says when DirectX 12 offered WARP alone (not asked for): the window is drawn by
/// the processor, at a cost, and which display drivers Windows has, so the reason can be told:
/// Windows' own basic driver (the card's maker's isn't installed), or a card whose driver has no
/// DirectX 12 that wgpu can draw with (issue #168: a PC with a graphics card of its own drew with
/// WARP, and the log couldn't say why).
pub fn software_why(drivers: &[(String, String)]) -> String {
    let listed: Vec<String> =
        drivers.iter().map(|(name, version)| if version.is_empty() { format!("{name:?}") } else { format!("{name:?} (driver {version})") }).collect();
    let listed = if listed.is_empty() { "none listed".to_string() } else { listed.join(", ") };
    format!(
        "DirectX 12 offered no graphics card, so the processor draws the window, each frame taking it far longer than a graphics card \
         would; Windows' display drivers: {listed}"
    )
}

/// The adapter to draw with, by its place in `found`: the best-ranked one that can draw to the
/// window (with `software_only`, WARP alone). `Err` says what was found, for the message shown
/// when the window can't open.
pub fn choose(found: &[Candidate], prefer: PowerPreference, software_only: bool) -> Result<usize, String> {
    found
        .iter()
        .enumerate()
        .filter(|(_, c)| c.draws && (!software_only || c.device == DeviceType::Cpu))
        .min_by_key(|(at, c)| (rank(c.device, prefer), *at))
        .map(|(at, _)| at)
        .ok_or_else(|| {
            if found.is_empty() {
                NONE_FOUND.to_string()
            } else {
                let names: Vec<String> =
                    found.iter().map(|c| format!("{} ({:?}{})", c.name, c.device, if c.draws { "" } else { ", can't draw to the window" })).collect();
                let what = if software_only { "Windows' software renderer (WARP)" } else { "a graphics adapter" };
                format!("{what} can't draw the window; DirectX 12 found {}", names.join(", "))
            }
        })
}

/// Whether `WGPU_FORCE_FALLBACK_ADAPTER` asks for the software adapter.
fn software_only() -> bool {
    std::env::var("WGPU_FORCE_FALLBACK_ADAPTER").is_ok_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
}

/// What draws the window.
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// wgpu (Metal, on a Mac).
    Wgpu,
    /// OpenGL, through eframe's glow renderer.
    OpenGl,
}

/// What draws a Mac's window: as `chosen` says (`MAILCRAFT_RENDERER`: `gl`, `opengl` or `glow`;
/// `wgpu` or `metal`), else OpenGL when Metal has no adapter (`metal` counts them, `None` when it
/// couldn't tell), else wgpu.
#[cfg(any(target_os = "macos", test))]
pub fn draw_with(chosen: Option<&str>, metal: impl FnOnce() -> Option<usize>) -> Draw {
    match chosen.map(|c| c.trim().to_ascii_lowercase()).as_deref() {
        Some("gl" | "opengl" | "glow") => Draw::OpenGl,
        Some("wgpu" | "metal") => Draw::Wgpu,
        _ if metal() == Some(0) => Draw::OpenGl,
        _ => Draw::Wgpu,
    }
}

/// How many adapters Metal has, or `None` when it couldn't say at once.
#[cfg(target_os = "macos")]
fn metal_adapters() -> Option<usize> {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor { backends: wgpu::Backends::METAL, ..wgpu::InstanceDescriptor::new_without_display_handle() });
    // Native backends list their adapters at once: the future is ready when first asked.
    let listing = std::pin::pin!(instance.enumerate_adapters(wgpu::Backends::METAL));
    match std::future::Future::poll(listing, &mut std::task::Context::from_waker(std::task::Waker::noop())) {
        std::task::Poll::Ready(adapters) => Some(adapters.len()),
        std::task::Poll::Pending => None,
    }
}

/// A Mac's window drawn with OpenGL where [`draw_with`] says so.
#[cfg(target_os = "macos")]
fn mac_renderer(options: &mut eframe::NativeOptions) {
    let chosen = std::env::var("MAILCRAFT_RENDERER").ok().filter(|v| !v.trim().is_empty());
    if draw_with(chosen.as_deref(), metal_adapters) == Draw::OpenGl {
        match &chosen {
            Some(v) => log::info!("graphics: MAILCRAFT_RENDERER={v} asks for OpenGL: drawing with OpenGL (glow)"),
            None => log::warn!("graphics: Metal found no graphics adapter: drawing with OpenGL (glow)"),
        }
        options.renderer = eframe::Renderer::Glow;
    } else {
        options.renderer = eframe::Renderer::Wgpu;
    }
}

/// Sets up the window's graphics as the module says.
pub fn configure(options: &mut eframe::NativeOptions) {
    #[cfg(target_os = "macos")]
    mac_renderer(options);
    if cfg!(windows) {
        windows_setup(options, wgpu::Backends::from_env(), wgpu::Dx12Compiler::from_env(), software_only());
    }
    common_setup(options, cfg!(target_os = "macos") && cfg!(target_arch = "x86_64"), cfg!(all(unix, not(target_os = "macos"))));
}

/// The limits to ask the device for: egui-wgpu's `required`, no more than the adapter has
/// (`supported`), and the adapter's whole texture size, so a window as large as the GPU can draw
/// can be drawn (egui-wgpu asks for 8192 pixels).
pub fn device_limits(required: wgpu::Limits, supported: &wgpu::Limits) -> wgpu::Limits {
    let mut limits = required.or_worse_values_from(supported);
    limits.max_texture_dimension_2d = supported.max_texture_dimension_2d;
    limits
}

/// The device MailCraft asks for: with what the adapter has ([`device_limits`]), and its memory
/// taken in small blocks. wgpu's own choice sets 128 MB of the card's memory and 64 MB of the
/// computer's aside at a time, for games; mail draws with a few.
fn device(mut asked: wgpu::DeviceDescriptor<'static>, supported: &wgpu::Limits) -> wgpu::DeviceDescriptor<'static> {
    asked.required_limits = device_limits(asked.required_limits, supported);
    asked.memory_hints = wgpu::MemoryHints::MemoryUsage;
    asked
}

/// Every platform: the device's limits from the adapter; with `intel_mac`, no indirect-call
/// validation (`WGPU_VALIDATION_INDIRECT_CALL=1` turns it back on); with `desktop_gpu`, no power
/// preference, so wgpu takes the GPU the desktop runs on (`WGPU_POWER_PREF` still chooses).
fn common_setup(options: &mut eframe::NativeOptions, intel_mac: bool, desktop_gpu: bool) {
    let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup else { return };
    let asked = std::sync::Arc::clone(&setup.device_descriptor);
    setup.device_descriptor = std::sync::Arc::new(move |adapter: &wgpu::Adapter| {
        // Which adapter, and through which API, is in the log (Windows names its own as it
        // picks): typing that lagged in a second window on Linux (issue #287) depends on whether
        // the windows are drawn with Vulkan or OpenGL, and the log didn't say.
        if !cfg!(windows) {
            let i = adapter.get_info();
            log::info!("graphics: drawing with {:?} on {:?} ({:?}), driver {} {}", i.backend, i.name, i.device_type, i.driver, i.driver_info);
        }
        device(asked(adapter), &adapter.limits())
    });
    if intel_mac {
        setup.instance_descriptor.flags = setup.instance_descriptor.flags.difference(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL).with_env();
    }
    if desktop_gpu {
        setup.power_preference = PowerPreference::from_env().unwrap_or(PowerPreference::None);
    }
}

/// How many frames the window draws before a wgpu error is only logged (see [`log_errors`]).
pub const STARTUP_FRAMES: u32 = 3;

/// From now on, a wgpu error on `device` (a validation error, running out of memory) is written to
/// mailcraft.log instead of ending the app: wgpu's own handler panics. Called once the window is
/// past its first frames, so a GPU that can't start still ends the start with its reason.
pub fn log_errors(device: &wgpu::Device) {
    device.on_uncaptured_error(std::sync::Arc::new(|e: wgpu::Error| log::error!("graphics: {e}")));
}

/// The window's GPU device, watched for its loss: a driver reset (after the computer slept, a
/// driver update) takes it away, and egui-wgpu can't draw another frame with it: one with
/// anything to draw panics making its buffers, and the window froze with MailCraft's unsaved
/// messages in it (as PhotoCraft found).
pub struct LostWatch {
    lost: std::sync::Arc<std::sync::atomic::AtomicBool>,
    device: wgpu::Device,
}

impl LostWatch {
    /// Watch the device `state` draws with: wgpu says when it's lost. Through egui-wgpu, never
    /// wgpu's own `set_device_lost_callback`: a device has one callback, and egui-wgpu's is how
    /// it knows not to drop a closed window's surface then, which panics on Vulkan
    /// (gfx-rs/wgpu#9277; a message's own window closes before MailCraft does).
    pub fn new(state: &eframe::egui_wgpu::RenderState) -> LostWatch {
        let lost = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let told = std::sync::Arc::clone(&lost);
        state.set_device_lost_callback(move |reason, message| {
            log::error!("graphics: the GPU device was lost ({reason:?}): {message}");
            told.store(true, std::sync::atomic::Ordering::SeqCst);
        });
        LostWatch { lost, device: state.device.clone() }
    }

    /// Whether the device is lost. It's asked first, without waiting, so a loss while MailCraft
    /// sat idle is seen before a frame is drawn with it; wgpu panics when asked about a device
    /// it found lost, which counts as lost too.
    pub fn lost(&self) -> bool {
        use std::sync::atomic::Ordering;
        if !self.lost.load(Ordering::SeqCst)
            && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.device.poll(wgpu::PollType::Poll))).is_err()
        {
            log::error!("graphics: the GPU device stopped answering");
            self.lost.store(true, Ordering::SeqCst);
        }
        self.lost.load(Ordering::SeqCst)
    }
}

/// Whether this is a 32-bit build (the Windows x86 release).
fn thirty_two_bit() -> bool {
    cfg!(target_pointer_width = "32")
}

/// DirectX 12 alone (unless `backends` overrides it; OpenGL for a 32-bit build), shaders compiled with `compiler` or FXC,
/// and the adapter chosen by [`choose`].
fn windows_setup(options: &mut eframe::NativeOptions, backends: Option<wgpu::Backends>, compiler: Option<wgpu::Dx12Compiler>, software: bool) {
    let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup else { return };
    setup.instance_descriptor.backend_options.dx12.shader_compiler = compiler.unwrap_or(wgpu::Dx12Compiler::Fxc);
    if let Some(b) = backends {
        log::info!("graphics: WGPU_BACKEND asks for {b:?}; wgpu picks the adapter");
        setup.instance_descriptor.backends = b;
        return;
    }
    // A 32-bit MailCraft: DirectX 12 can't make its pipelines in a 32-bit process ("The
    // parameter is incorrect", the window never opened), so OpenGL draws it, wgpu picking.
    if thirty_two_bit() {
        log::info!("graphics: a 32-bit process draws with OpenGL");
        setup.instance_descriptor.backends = wgpu::Backends::GL;
        return;
    }
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    // Only a preference asked for: eframe's own (high performance) would override Windows'.
    let prefer = PowerPreference::from_env().unwrap_or(PowerPreference::None);
    setup.native_adapter_selector = Some(std::sync::Arc::new(move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
        let found: Vec<Candidate> = adapters
            .iter()
            .map(|a| {
                let info = a.get_info();
                Candidate { name: info.name, device: info.device_type, draws: surface.is_none_or(|s| a.is_surface_supported(s)) }
            })
            .collect();
        for c in &found {
            log::info!("graphics: DirectX 12 adapter {:?} ({:?}){}", c.name, c.device, if c.draws { "" } else { ", can't draw to the window" });
        }
        let at = choose(&found, prefer, software).inspect_err(|e| log::error!("graphics: {e} (Windows build {:?})", windows_build()))?;
        let chosen = adapters.get(at).cloned().ok_or_else(|| "the chosen graphics adapter went away".to_string())?;
        if let Some(c) = found.get(at) {
            let how = if c.device == DeviceType::Cpu { " (software: drawn by the processor)" } else { "" };
            log::info!("graphics: drawing with {:?}{how}", c.name);
            if c.device == DeviceType::Cpu && !software {
                log::warn!("graphics: {}", software_why(&display_drivers()));
            }
        }
        Ok(chosen)
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Issue #373: a Mac whose graphics have no Metal (an iMac from 2011 under OpenCore Legacy
    /// Patcher) said "metal found no adapters" and opened no window: drawn with OpenGL. A Mac with
    /// Metal keeps wgpu, and the variable chooses either way, Metal not asked then.
    #[test]
    fn a_mac_without_metal_is_drawn_with_opengl() {
        assert_eq!(draw_with(None, || Some(0)), Draw::OpenGl, "no Metal adapter");
        assert_eq!(draw_with(None, || Some(1)), Draw::Wgpu, "Metal");
        assert_eq!(draw_with(None, || None), Draw::Wgpu, "couldn't tell: as before");
        for gl in ["gl", " OpenGL ", "glow"] {
            assert_eq!(draw_with(Some(gl), || panic!("not asked")), Draw::OpenGl, "{gl}");
        }
        assert_eq!(draw_with(Some("wgpu"), || panic!("not asked")), Draw::Wgpu);
        assert_eq!(draw_with(Some("vulkan"), || Some(0)), Draw::OpenGl, "anything else: as the GPU says");
    }

    /// A future run to its end on this thread (wgpu's adapter and device requests).
    fn wait<F: std::future::Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            std::thread::yield_now();
        }
    }

    /// A real device, destroyed as a driver reset takes it: the watch sees it lost, asking again
    /// is safe, and egui-wgpu is told too. Skipped on a machine with no adapter at all.
    #[test]
    fn a_lost_device_is_seen() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let state = wait(eframe::egui_wgpu::RenderState::create(&Default::default(), &instance, None, Default::default()));
        let state = match state {
            Ok(state) => state,
            Err(e) => {
                eprintln!("no graphics device here: skipped ({e})");
                return;
            }
        };
        let watch = LostWatch::new(&state);
        assert!(!watch.lost(), "a working device isn't lost");
        state.device.destroy();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !watch.lost() {
            assert!(std::time::Instant::now() < end, "the loss was never seen");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(watch.lost());
        assert!(state.is_device_lost(), "egui-wgpu keeps a closed window's surface then");
    }

    fn found(list: &[(&str, DeviceType)]) -> Vec<Candidate> {
        list.iter().map(|(n, d)| Candidate { name: (*n).to_string(), device: *d, draws: true }).collect()
    }

    /// A PC without a GPU: DirectX 12 offers WARP alone, and the window is drawn with it rather
    /// than not opening.
    #[test]
    fn without_a_gpu_the_software_renderer_draws() {
        let warp = found(&[("Microsoft Basic Render Driver", DeviceType::Cpu)]);
        assert_eq!(choose(&warp, PowerPreference::None, false), Ok(0));
    }

    /// A real GPU comes before WARP, whatever the order DirectX lists them in; of two GPUs, the
    /// one Windows lists first (its Graphics settings' choice), unless a preference is asked for.
    #[test]
    fn a_real_gpu_comes_first() {
        let three = found(&[
            ("Microsoft Basic Render Driver", DeviceType::Cpu),
            ("AMD Radeon(TM) Graphics", DeviceType::IntegratedGpu),
            ("NVIDIA GeForce RTX 4070 Ti SUPER", DeviceType::DiscreteGpu),
        ]);
        // Windows lists the integrated GPU first (saving power, a laptop's default): it draws
        // (issue #246: the discrete one did, whatever Windows chose).
        assert_eq!(choose(&three, PowerPreference::None, false), Ok(1));
        // Windows lists the discrete one first (chosen for MailCraft, or the monitor's on it).
        let mut discrete_first = three.clone();
        discrete_first.swap(1, 2);
        assert_eq!(choose(&discrete_first, PowerPreference::None, false), Ok(1));
        assert_eq!(discrete_first[1].device, DeviceType::DiscreteGpu);
        // WGPU_POWER_PREF asks: high takes the discrete one, low the integrated one, either way.
        assert_eq!(choose(&three, PowerPreference::HighPerformance, false), Ok(2));
        assert_eq!(choose(&discrete_first, PowerPreference::LowPower, false), Ok(2));
        // Asked for software (WGPU_FORCE_FALLBACK_ADAPTER), WARP even next to a GPU.
        assert_eq!(choose(&three, PowerPreference::None, true), Ok(0));
        // A GPU that can't draw to the window is passed over for one that can.
        let mut weak = three.clone();
        if let Some(n) = weak.get_mut(1) {
            n.draws = false;
        }
        assert_eq!(choose(&weak, PowerPreference::None, false), Ok(2));
    }

    /// DirectX 12 offering WARP alone, the log names the display drivers Windows has (issue
    /// #168: a PC with a graphics card of its own drew with WARP, and the log couldn't say why).
    #[test]
    fn drawing_in_software_names_the_display_drivers() {
        let drivers =
            [("NVIDIA GeForce GTX 580".to_string(), "23.21.13.9135".to_string()), ("Microsoft Basic Display Adapter".to_string(), String::new())];
        let said = software_why(&drivers);
        assert!(said.contains("processor draws"), "{said}");
        assert!(said.contains("\"NVIDIA GeForce GTX 580\" (driver 23.21.13.9135)"), "{said}");
        assert!(said.contains("\"Microsoft Basic Display Adapter\"") && !said.contains("(driver )"), "{said}");
        assert!(software_why(&[]).contains("none listed"));
        // Read from this computer's registry: at most a few, each named.
        let here = display_drivers();
        assert!(here.len() <= DRIVERS_MAX && here.iter().all(|(name, _)| !name.is_empty()), "{here:?}");
    }

    /// Nothing that can draw: an error naming what was found, for the message box.
    #[test]
    fn nothing_to_draw_with_says_what_was_found() {
        let e = choose(&[], PowerPreference::None, false).unwrap_err();
        assert!(e.contains("no graphics adapter"), "{e}");
        let only_gpu = found(&[("Intel(R) UHD Graphics", DeviceType::IntegratedGpu)]);
        let e = choose(&only_gpu, PowerPreference::None, true).unwrap_err();
        assert!(e.contains("software renderer") && e.contains("Intel(R) UHD Graphics"), "{e}");
    }

    /// The device asks for no more than the adapter has, and for its whole texture size (a 3440-point
    /// window at 250% needs 8600 pixels; egui-wgpu asked for 8192).
    #[test]
    fn the_device_asks_for_what_the_adapter_has() {
        let required = wgpu::Limits { max_texture_dimension_2d: 8192, ..wgpu::Limits::default() };
        let big = wgpu::Limits { max_texture_dimension_2d: 16384, ..wgpu::Limits::default() };
        assert_eq!(device_limits(required.clone(), &big).max_texture_dimension_2d, 16384);
        // A GPU short of the defaults (Raspberry Pi's V3D: 15 inter-stage variables, 4096 pixels).
        let small = wgpu::Limits { max_texture_dimension_2d: 4096, max_inter_stage_shader_variables: 15, ..wgpu::Limits::default() };
        let got = device_limits(required, &small);
        assert!(got.check_limits(&small), "{got:?}");
        assert_eq!((got.max_texture_dimension_2d, got.max_inter_stage_shader_variables), (4096, 15));
    }

    /// Intel Macs leave the indirect-call validation out; other platforms keep wgpu's flags. Linux
    /// and the BSDs ask for no power preference unless told one.
    #[test]
    fn intel_macs_and_linux_get_their_own_setup() {
        let setup_of = |intel_mac: bool, desktop_gpu: bool| {
            let mut o = eframe::NativeOptions::default();
            common_setup(&mut o, intel_mac, desktop_gpu);
            match o.wgpu_options.wgpu_setup {
                eframe::egui_wgpu::WgpuSetup::CreateNew(s) => Some(s),
                _ => None,
            }
        };
        let plain = setup_of(false, false).unwrap();
        if std::env::var_os("WGPU_VALIDATION_INDIRECT_CALL").is_none() {
            let mac = setup_of(true, false).unwrap();
            assert!(!mac.instance_descriptor.flags.contains(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL));
        }
        assert_eq!(plain.power_preference, PowerPreference::from_env().unwrap_or(PowerPreference::HighPerformance));
        let linux = setup_of(false, true).unwrap();
        assert_eq!(linux.power_preference, PowerPreference::from_env().unwrap_or(PowerPreference::None));
    }

    /// DirectX 12 only, never Vulkan or OpenGL (eframe's default starts both), shaders with FXC,
    /// and the adapter picked here; `WGPU_BACKEND` and `WGPU_DX12_COMPILER` still win.
    #[test]
    fn windows_starts_directx_12_alone() {
        let setup_of = |o: eframe::NativeOptions| match o.wgpu_options.wgpu_setup {
            eframe::egui_wgpu::WgpuSetup::CreateNew(s) => Some(s),
            _ => None,
        };
        let mut o = eframe::NativeOptions::default();
        windows_setup(&mut o, None, None, false);
        let s = setup_of(o).unwrap();
        if thirty_two_bit() {
            assert_eq!(s.instance_descriptor.backends, wgpu::Backends::GL, "a 32-bit build never asks DirectX 12");
            return;
        }
        assert_eq!(s.instance_descriptor.backends, wgpu::Backends::DX12);
        assert!(matches!(s.instance_descriptor.backend_options.dx12.shader_compiler, wgpu::Dx12Compiler::Fxc));
        assert!(s.native_adapter_selector.is_some());

        let mut o = eframe::NativeOptions::default();
        windows_setup(&mut o, Some(wgpu::Backends::VULKAN), Some(wgpu::Dx12Compiler::Auto), false);
        let s = setup_of(o).unwrap();
        assert_eq!(s.instance_descriptor.backends, wgpu::Backends::VULKAN);
        assert!(matches!(s.instance_descriptor.backend_options.dx12.shader_compiler, wgpu::Dx12Compiler::Auto));
        assert!(s.native_adapter_selector.is_none(), "wgpu picks the adapter for backends asked for by name");
    }
}
