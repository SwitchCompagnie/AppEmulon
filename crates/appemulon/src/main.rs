use appemulon::load;
use appemulon_runtime::Machine;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Parser, Debug)]
#[command(name = "appemulon", about = "AppEmulon: high-level emulator for 32-bit iPhone OS apps")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(clap::Args, Debug)]
struct RunArgs {
    input: PathBuf,
    #[arg(long, default_value = ".appemulon-work")]
    work: PathBuf,
    #[arg(long)]
    trace: bool,
    #[arg(long)]
    stats: bool,
    #[arg(long)]
    profile: bool,
    #[arg(long)]
    screenshot: Option<PathBuf>,
    #[arg(long, default_value_t = 120)]
    screenshot_frame: u64,
    #[arg(long = "tap", value_parser = appemulon::compat::catalog::parse_tap)]
    taps: Vec<(f32, f32, f64)>,
    #[arg(long = "center-tap")]
    center_taps: Vec<f64>,
    #[arg(long = "swipe", value_parser = appemulon::compat::catalog::parse_swipe)]
    swipes: Vec<Vec<(f64, appemulon_host::TouchPhase, f32, f32)>>,
    #[arg(long)]
    phone: bool,
    #[arg(long, default_value_t = 30.0)]
    tilt_angle: f64,
    #[arg(long = "pad", hide = true, value_parser = parse_pad)]
    pad: Vec<Vec<(f64, appemulon_host::PadInput)>>,
    #[arg(long, hide = true)]
    controls: Option<PathBuf>,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=appemulon_runtime::MAX_RENDER_SCALE as i64))]
    render_scale: u32,
    #[arg(long)]
    network: bool,
    #[arg(long, default_value = "en", value_parser = parse_language)]
    language: String,
    #[arg(long, default_value = "auto", value_parser = parse_device)]
    device: DeviceArg,
    #[arg(long = "timezone", default_value = "auto", value_parser = parse_time_zone)]
    time_zone: String,
    #[arg(long = "state-dir", hide = true)]
    state_dir: Option<PathBuf>,
    #[arg(long = "state-save", hide = true, value_parser = parse_state_save)]
    state_saves: Vec<(f64, appemulon_host::StateRequest)>,
    #[arg(long = "state-load", hide = true, value_parser = parse_state_load)]
    state_loads: Vec<(f64, appemulon_host::StateRequest)>,
    #[arg(long = "shot", hide = true, value_parser = parse_shot)]
    shots: Vec<(f64, PathBuf)>,
    #[arg(long = "window-shot", hide = true, value_parser = parse_shot)]
    window_shots: Vec<(f64, PathBuf)>,
    #[arg(long = "extract-on-demand", hide = true)]
    extract_on_demand: bool,
    #[arg(long = "first-content-shot", hide = true)]
    first_content_shot: Option<PathBuf>,
    #[arg(long = "confirm-change-shot", hide = true)]
    confirm_change_shot: Option<PathBuf>,
    #[arg(long = "confirm-change-after", hide = true, default_value_t = 0.0)]
    confirm_change_after: f64,
    #[arg(long = "key", hide = true, value_parser = parse_key)]
    keys: Vec<Vec<(f64, String, bool)>>,
    #[arg(long)]
    turbo: bool,
    #[arg(long = "exit-after", hide = true)]
    exit_after: Option<f64>,
    #[arg(long = "recent-calls", hide = true, default_value_t = 0)]
    recent_calls: usize,
    #[arg(long)]
    skip_unimplemented: bool,
    #[arg(long)]
    photos: Option<PathBuf>,
    #[arg(long)]
    cpu: Option<appemulon::CpuBackend>,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    Info {
        input: PathBuf,
        #[arg(long, default_value = ".appemulon-work")]
        work: PathBuf,
    },
    Check {
        input: PathBuf,
        #[arg(long, default_value = ".appemulon-work")]
        work: PathBuf,
    },
    Run(Box<RunArgs>),
    Diagnose(appemulon::diagnose::Args),
    Compat {
        #[command(subcommand)]
        cmd: appemulon::compat::Command,
    },
}

fn main() -> ExitCode {
    std::panic::set_hook(Box::new(|info| {
        let msg = if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else if let Some(s) = info.payload().downcast_ref::<&str>() {
            s.to_string()
        } else {
            "unknown panic".to_string()
        };
        let loc = info
            .location()
            .map(|l| format!(" ({}:{})", l.file(), l.line()))
            .unwrap_or_default();
        eprintln!("appemulon: {msg}{loc}");
        let bt = std::backtrace::Backtrace::capture();
        if bt.status() == std::backtrace::BacktraceStatus::Captured {
            eprintln!("{bt}");
        }
    }));
    let cli = Cli::parse();
    let res = match cli.cmd {
        Cmd::Info { input, work } => do_info(&input, &work),
        Cmd::Check { input, work } => do_check(&input, &work),
        Cmd::Run(args) => do_run(*args),
        Cmd::Compat { cmd } => return appemulon::compat::main(cmd),
        Cmd::Diagnose(a) => return appemulon::diagnose::main(a),
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn parse_state(s: &str) -> Result<(u32, f64), String> {
    let (slot, at) = s.split_once('@').ok_or("expected SLOT@SECONDS")?;
    let slot: u32 = slot.parse().map_err(|_| "the slot must be a number")?;
    let at: f64 = at.parse().map_err(|_| "the time must be a number of seconds")?;
    Ok((slot, at))
}

fn parse_state_save(s: &str) -> Result<(f64, appemulon_host::StateRequest), String> {
    parse_state(s).map(|(slot, at)| (at, appemulon_host::StateRequest::Save(slot)))
}

fn parse_state_load(s: &str) -> Result<(f64, appemulon_host::StateRequest), String> {
    parse_state(s).map(|(slot, at)| (at, appemulon_host::StateRequest::Load(slot)))
}

fn parse_shot(s: &str) -> Result<(f64, PathBuf), String> {
    let (at, path) = s.split_once(':').ok_or("expected SECONDS:PATH")?;
    let at: f64 = at.parse().map_err(|_| "the time must be a number of seconds")?;
    Ok((at, PathBuf::from(path)))
}

#[derive(Clone, Copy, Debug)]
struct DeviceArg(Option<appemulon_runtime::Device>);

fn parse_device(s: &str) -> Result<DeviceArg, String> {
    match s.trim().to_ascii_lowercase().as_str() {
        "auto" => Ok(DeviceArg(None)),
        "iphone" => Ok(DeviceArg(Some(appemulon_runtime::Device::IPhone4S))),
        "ipad" => Ok(DeviceArg(Some(appemulon_runtime::Device::IPad))),
        _ => Err(format!("{s:?} is not auto, iphone or ipad")),
    }
}

fn parse_time_zone(s: &str) -> Result<String, String> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("auto") {
        return Ok(appemulon_runtime::host_time_zone().unwrap_or_else(|| {
            eprintln!("the time zone of this computer could not be read, so the app uses UTC");
            "UTC".to_string()
        }));
    }
    match appemulon_runtime::time_zone_offset(s) {
        Some(_) => Ok(s.to_string()),
        None => Err(format!("{s:?} is not auto, UTC or a time zone name like Asia/Tokyo or Europe/Paris")),
    }
}

fn parse_language(s: &str) -> Result<String, String> {
    let ok = !s.is_empty() && s.len() <= 16 && s.split('-').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()));
    if ok {
        Ok(s.to_string())
    } else {
        Err(format!("{s:?} is not a language tag like en, ja or zh-Hans"))
    }
}

fn parse_pad(s: &str) -> Result<Vec<(f64, appemulon_host::PadInput)>, String> {
    appemulon_host::parse_pad_script(s)
}

fn parse_key(s: &str) -> Result<Vec<(f64, String, bool)>, String> {
    appemulon_host::parse_key_script(s)
}

fn do_info(input: &Path, work: &Path) -> Result<(), String> {
    let (bundle, image) = load(input, work)?;
    println!("bundle: {}", bundle.root.display());
    println!("identifier: {}", bundle.identifier());
    println!(
        "version: {}",
        bundle.string("CFBundleVersion").unwrap_or("")
    );
    println!(
        "minimum os: {}",
        bundle.string("MinimumOSVersion").unwrap_or("")
    );
    println!("executable: {}", bundle.executable.display());
    println!("cpu: {:?}", image.cpu);
    println!("entry: {:#x}", image.entry_pc);
    for s in &image.segments {
        println!("segment {:<16} {:#010x} size {:#x}", s.name, s.vmaddr, s.vmsize);
    }
    for d in &image.dylibs {
        println!("dylib {}", d.name);
    }
    let undefined = image.symbols.iter().filter(|s| s.is_undefined()).count();
    println!(
        "symbols: {} ({} imported), binds {}, lazy binds {}",
        image.symbols.len(),
        undefined,
        image.binds.len(),
        image.lazy_binds.len()
    );
    match image.ensure_decrypted() {
        Ok(()) => println!("encryption: none"),
        Err(e) => println!("encryption: {e}"),
    }
    Ok(())
}

fn do_check(input: &Path, work: &Path) -> Result<(), String> {
    let (bundle, image) = load(input, work)?;
    let machine = Machine::new(bundle, image).map_err(|e| e.to_string())?;
    for name in machine.unimplemented_imports() {
        println!("not implemented: {name}");
    }
    for sel in machine.unimplemented_selectors() {
        println!("not implemented method: {sel}");
    }
    println!("ok: the app loads");
    Ok(())
}

fn do_run(args: RunArgs) -> Result<(), String> {
    let RunArgs {
        input,
        work,
        trace,
        stats,
        profile,
        screenshot,
        screenshot_frame,
        taps,
        center_taps,
        swipes,
        phone,
        tilt_angle,
        pad,
        controls,
        render_scale,
        network,
        language,
        device,
        time_zone,
        state_dir,
        state_saves,
        state_loads,
        shots,
        window_shots,
        extract_on_demand,
        first_content_shot,
        confirm_change_shot,
        confirm_change_after,
        keys,
        turbo,
        exit_after,
        recent_calls,
        skip_unimplemented,
        photos,
        cpu,
    } = args;
    appemulon::select_cpu(cpu);
    appemulon::bundle::extract_on_demand(extract_on_demand);
    let state_script: Vec<_> = state_saves.into_iter().chain(state_loads).collect();
    let watch = appemulon_runtime::ScreenWatch::new(first_content_shot, confirm_change_shot, confirm_change_after);
    appemulon_runtime::set_render_scale(render_scale);
    appemulon_runtime::prefer_device(device.0);
    let (bundle, image) = load(&input, &work)?;
    let controls = controls.unwrap_or_else(|| appemulon::controls_file(bundle.identifier()));
    let states_dir = state_dir.unwrap_or_else(|| appemulon::states_dir(bundle.identifier()));
    let mut machine = Machine::new(bundle, image).map_err(|e| e.to_string())?;
    machine.fw.uikit.tilt_angle = tilt_angle.clamp(1.0, 90.0);
    if phone {
        use std::io::Write;
        match machine.enable_phone(&work.join(".phone")) {
            Ok(url) => {
                println!("[phone] {url}");
                let _ = std::io::stdout().flush();
                while !machine.phone_connected() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            Err(e) => {
                println!("[phone] unavailable: {e}");
                let _ = std::io::stdout().flush();
            }
        }
    }
    machine.open_window();
    machine.set_turbo(turbo);
    machine.set_controls_file(&controls);
    machine.options.network = network;
    machine.options.trace = trace;
    machine.options.skip_unimplemented = skip_unimplemented;
    machine.options.stats = stats || profile;
    if profile {
        machine.cpu.enable_profile();
    }
    machine.options.screenshot = screenshot;
    machine.options.screenshot_after_frames = screenshot_frame;
    machine.options.taps = taps;
    machine.options.center_taps = center_taps;
    machine.options.touch_script = swipes.concat();
    machine.options.pad_script = pad.concat();
    machine.options.states_dir = Some(states_dir);
    let photos = photos.unwrap_or_else(appemulon::photos_dir);
    let _ = std::fs::create_dir_all(&photos);
    machine.options.photos_dir = Some(photos);
    machine.options.state_script = state_script;
    machine.options.shots = shots;
    machine.options.window_shots = window_shots;
    machine.options.watch = watch;
    machine.options.key_script = keys.concat();
    machine.options.exit_after = exit_after;
    machine.options.recent_calls = recent_calls;
    machine.options.language = language;
    machine.options.time_zone = time_zone;
    machine.options.clock = Some(machine.now_seconds());
    machine.run()
}
