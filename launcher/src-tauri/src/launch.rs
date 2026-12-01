use crate::config::{Config, GAME_EXE};
use crate::{download, engine, game_settings, system};
use regex::Regex;
use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const BASE: &[(&str, &str)] = &[
    ("VICTORY_THIN", "1"),
    ("VICTORY_JOIN_PARTS", "8"),
    ("VICTORY_RELAY", "2"),
    ("VICTORY_RELAY_COPY", "1"),
    ("VICTORY_WIDE_BACK", "1"),
    ("VICTORY_CARD_REHASH_RUNS", "1"),
    ("VICTORY_JOIN_COPIES", "1"),
    ("VICTORY_CARD_STEPS", "2"),
    ("VICTORY_CARD_AWAKE", "1"),
    ("VICTORY_CARD_BUFFERS_MIN_KB", "64"),
    ("VICTORY_INDIRECT_WINDOW", "1"),
    ("VICTORY_INDIRECT_BATCH", "2"),
    ("VICTORY_UPLOAD_AHEAD", "1"),
    ("VICTORY_SHOW_AFTER", "1"),
    ("VICTORY_MAP_THREADS", "1"),
    ("VICTORY_WC_NO_BACK", "1"),
    ("VICTORY_WC_NO_BACK_MIN_KB", "1024"),
    ("VICTORY_SOFT_VIEWS", "copies"),
    ("VICTORY_TEXTURE_POOL", "1"),
    // Emit queue/residency accounting every five seconds when texture VRAM is full; this is diagnostic only.
    ("VICTORY_CARD_ACCOUNTING", "1"),
    ("VICTORY_RIPE_BLOCKS", "0"),
    ("VICTORY_TEXTURE_NO_WAIT", "1"),
    // Cap per-frame texture upload staging to limit transient RAM/copy bursts.
    ("VICTORY_TEXTURE_STAGE_MB", "64"),
    ("VICTORY_TEXTURE_STAGE_MS", "16"),
    // Explicitly enable Foxhound's adaptive RAM budgets for this 16 GB PC.
    ("VICTORY_RESIDENCY_LIMITED", "1"),
    // Move PC-memory texture copies back to VRAM when room becomes available.
    ("VICTORY_TEXTURES_BACK", "1"),
    // Preserve texture residency in system RAM when the 8 GB local VRAM budget is full.
    ("VICTORY_TEXTURES_IN_PC", "1"),
    // Keep every texture mip level enabled. On-demand texture loading can leave textures blurry or missing.
    ("VICTORY_LEVELS_ON_DEMAND", "0"),
    ("VICTORY_PRELUDE_UPLOADS", "1"),
    ("VICTORY_SHOW_NEW_LATER", "1"),
    ("VICTORY_POOL_SMALL", "0"),
    ("VICTORY_TABLED_REREAD", "1"),
    ("VICTORY_QUEUE_HOST_TEXTURES", "0"),
    // Ryzen 5 5600: four copy workers leave CPU capacity for the game threads.
    ("VICTORY_WIDE_THREADS", "4"),
    // Restore the 8 ms texture-pass budget; 5 ms starved the backlog.
    ("VICTORY_TEXSPK_PASS_MS", "8"),
    // Disable 3x catch-up bursts on 16 GB RAM; the queue drains at a steady bounded rate.
    ("VICTORY_TEXTURE_CATCHUP", "0"),
    ("VICTORY_PASSES_HOT", "1"),
    // Foxhound v0.8.2 submit and memory synchronization optimizations.
    ("VICTORY_SUBMIT_SPLIT", "1"),
    ("VICTORY_ASK_FIRST", "1"),
    ("VICTORY_OFF_LINE", "1"),
    ("VICTORY_FAULT_UNLOCKED", "1"),
    ("VICTORY_STORE_BESIDE", "1"),
    ("VICTORY_GUARD_HOT", "50"),
    ("VICTORY_HEAP_SYNC_FIRST", "1"),
    ("VICTORY_SYNC_IN_PLACE", "1"),
    ("VICTORY_SPANS_QUICK", "1"),
    ("VICTORY_SYNC_FINE", "1"),
    ("VICTORY_HEAP_SYNC_AT_SUBMIT", "1"),
    ("VICTORY_HELPER_PRIORITY", "1"),
    ("VICTORY_AMBIENT_AIR", "1.5"),
    ("VICTORY_AMBIENT_SPECULAR", "1"),
    ("VICTORY_EARLY_DEPTH", "1"),
    ("VICTORY_LEAVE_OUT", "02384a60fda6f2d0,731a39171b568298"),
    ("VICTORY_PIPELINE_BOOK", "1"),
];

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub stage: String,
    pub label: String,
    pub detail: String,
    pub current: u64,
    pub total: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub state: String,
    pub message: String,
}

#[derive(Default)]
pub struct Shared {
    pub child: Mutex<Option<Child>>,
    pub busy: Mutex<bool>,
}

pub fn emit_progress(app: &AppHandle, stage: &str, label: &str, detail: String, current: u64, total: u64) {
    let _ = app.emit(
        "progress",
        Progress { stage: stage.into(), label: label.into(), detail, current, total },
    );
}

pub fn emit_status(app: &AppHandle, state: &str, message: impl Into<String>) {
    let _ = app.emit("status", Status { state: state.into(), message: message.into() });
}

fn mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

pub fn streamline_dir(cfg: &Config) -> std::path::PathBuf {
    cfg.nvidia_dir()
}

pub fn wants_dlss(cfg: &Config, specs: &system::Specs) -> bool {
    cfg.options.dlss != "off" && specs.gpu.as_ref().is_some_and(|g| g.vendor == "NVIDIA")
}

fn ensure_controls_file(cfg: &Config) -> std::path::PathBuf {
    let path = engine::dir(&cfg.install_dir).join("controls.txt");
    if !path.is_file() {
        const DEFAULT_CONTROLS: &str = concat!(
            "menu 1B 00
view 00 00
a 09 00
b 00 00
x 0D 00
y 20 00
",
            "up 08 00
down 00 00
left 58 00
right 00 00
lb 59 00
rb 00 00
",
            "ls 26 00
rs 00 00
lt 28 00
rt 00 00
move_up 25 00
move_down 27 00
",
            "move_left 51 00
move_right 45 00
look_up 46 00
look_down 10 00
",
            "look_left 48 00
look_right 04 00
mouse 1
sensitivity 1.0
invert_y 0
deadzone 0.2
"
        );
        let _ = std::fs::create_dir_all(path.parent().unwrap_or_else(|| Path::new(".")));
        let _ = std::fs::write(&path, DEFAULT_CONTROLS);
    }
    path
}

pub fn environment(cfg: &Config, specs: &system::Specs) -> Vec<(String, String)> {
    let o = &cfg.options;
    let mut env: Vec<(String, String)> = BASE.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut set = |k: &str, v: String| env.push((k.to_string(), v));

    set("VICTORY_AMBIENT", format!("{:.2}", o.ambient.clamp(0.0, 2.0)));
    set("VICTORY_DISPLAY", if o.fullscreen { "fullscreen".into() } else { "windowed".into() });

    // Let Foxhound query the live WDDM/DXGI budget. A fixed 6 GiB cap can
    // push textures into shared system memory too early on an 8 GiB card.
    // Foxhound keeps full mip chains and falls back to PC memory when VRAM is full.

    // Full-detail texture loading is the default; explicitly keep on-demand mip loading disabled.
    set("VICTORY_LEVELS_ON_DEMAND", "0".into());
    if !o.water_light {
        set("VICTORY_LEAVE_OUT", "02384a60fda6f2d0,731a39171b568298,5dc3b25986622949,6f225b641c5b0708".into());
    }

    if o.ray_tracing {
        set("VICTORY_BVH_BUILDER", "1".into());
    }

    if o.mouse_keyboard {
        set("VICTORY_LAUNCHER_KEYS", "1".into());
        let controls = ensure_controls_file(cfg);
        set("VICTORY_CONTROLS_FILE", controls.to_string_lossy().into_owned());
    }

    if o.console == "series-x" && o.resolution == "1440" {
        set("VICTORY_NATIVE_1440P", "1".into());
    }

    let sl = streamline_dir(cfg);
    let dlss = wants_dlss(cfg, specs) && download::streamline_ready(&sl);
    if dlss {
        set("VICTORY_DLSS", "1".into());
        set("VICTORY_DLSS_MODE", o.dlss.clone());
        set("VICTORY_STREAMLINE_DIR", sl.to_string_lossy().into_owned());
    }

    match o.frame_gen.as_str() {
        "dlss" if dlss => {
            set("VICTORY_FRAMEGEN", "1".into());
            if o.frame_gen_x >= 3 {
                set("VICTORY_FRAMEGEN_FRAMES", o.frame_gen_x.clamp(2, 4).to_string());
            }
        }
        "fsr" => {
            set("VICTORY_FSR_FRAMEGEN", "1".into());
            set("VICTORY_FIDELITYFX_DIR", engine::fsr_dir(&cfg.install_dir).to_string_lossy().into_owned());
            set("VICTORY_FG_RECT", "auto".into());
            set("VICTORY_FG_BARS_CLEAR", "1".into());
        }
        _ => {}
    }

    // Foxhound keeps the title's stable 30 fps default unless the user explicitly selects a higher cap.
    if o.fps_cap > 30 {
        let fps = o.fps_cap.clamp(40, 60);
        set("VICTORY_FRAME_INTERVAL_MS", if fps == 40 { "25".into() } else { "16.667".into() });
    }

    set("VICTORY_DATA_DIR", cfg.data_dir().to_string_lossy().into_owned());
    set("VICTORY_CACHE_DIR", cfg.cache_dir().to_string_lossy().into_owned());
    env
}

fn command(cfg: &Config, specs: &system::Specs, exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.current_dir(engine::dir(&cfg.install_dir));
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("VICTORY_") {
            cmd.env_remove(k);
        }
    }
    for (k, v) in environment(cfg, specs) {
        cmd.env(k, v);
    }
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

fn log_file(cfg: &Config, kind: &str) -> Result<(std::path::PathBuf, std::fs::File), String> {
    let dir = cfg.logs_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let path = dir.join(format!("{kind}-{stamp}.log"));
    let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
    Ok((path, file))
}

fn preload(app: &AppHandle, shared: &Shared, cfg: &Config, specs: &system::Specs, game_dir: &Path) -> Result<(), String> {
    let exe = engine::exe(&cfg.install_dir);
    let (_, mut log) = log_file(cfg, "preload")?;
    let mut cmd = command(cfg, specs, &exe);
    cmd.arg("shaders").arg(game_dir).stdout(Stdio::piped()).stderr(Stdio::null());
    let mut child = cmd.spawn().map_err(|e| format!("could not start the engine: {e}"))?;
    let stdout = child.stdout.take().ok_or("no output from the engine")?;
    *shared.child.lock().unwrap() = Some(child);

    let shaders = Regex::new(r"^(\d+) shaders in the cache").unwrap();
    let to_make = Regex::new(r"; (\d+) to make, \d+ processes").unwrap();
    let made = Regex::new(r"^(\d+) of (\d+), \d+ s$").unwrap();
    let library_total = Regex::new(r"^into the pipeline library: (\d+) pipelines").unwrap();
    let library = Regex::new(r"^(\d+) of (\d+) in the library").unwrap();
    let mut pipelines_total = 0u64;
    emit_progress(app, "preload", "Translating shaders", "Starting".into(), 0, 0);
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let _ = writeln!(log, "{line}");
        let line = line.trim();
        if let Some(c) = shaders.captures(line) {
            let n: u64 = c[1].parse().unwrap_or(0);
            emit_progress(app, "preload", "Translating shaders", format!("{n} shaders precompiled by Foxhound"), n, 0);
        } else if let Some(c) = to_make.captures(line) {
            pipelines_total = c[1].parse().unwrap_or(0);
            emit_progress(app, "preload", "Building pipelines", format!("0 of {pipelines_total}"), 0, pipelines_total);
        } else if let Some(c) = made.captures(line) {
            let (n, t): (u64, u64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(pipelines_total));
            emit_progress(app, "preload", "Building pipelines", format!("{n} of {t}"), n, t);
        } else if let Some(c) = library_total.captures(line) {
            let t: u64 = c[1].parse().unwrap_or(0);
            emit_progress(app, "preload", "Storing loading pipelines", format!("0 of {t}"), 0, t);
        } else if let Some(c) = library.captures(line) {
            let (n, t): (u64, u64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
            emit_progress(app, "preload", "Storing loading pipelines", format!("{n} of {t}"), n, t);
        }
    }
    let status = shared.child.lock().unwrap().take().map(|mut c| c.wait());
    match status {
        Some(Ok(s)) if s.success() => Ok(()),
        Some(Ok(s)) => Err(format!("the shader preload stopped ({s})")),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("the shader preload was stopped".into()),
    }
}

fn play(app: &AppHandle, shared: &Shared, cfg: &Config, specs: &system::Specs, game_dir: &Path) -> Result<(), String> {
    let exe = engine::exe(&cfg.install_dir);
    let (log_path, mut log) = log_file(cfg, "game")?;
    writeln!(
        log,
        "LEILA_PROFILE=foxhound-v0.8.2; interval=5s; metrics=cpu_submission,gpu_wait,buffer_copy,texture_refresh,copy_back,texture_residency,ram_vram_migration,dxgi_budget"
    )
    .map_err(|e| format!("could not write profiling header: {e}"))?;
    writeln!(log, "LEILA_PROFILE_LOG={}", log_path.display())
        .map_err(|e| format!("could not write profiling log path: {e}"))?;
    log.flush().map_err(|e| format!("could not flush profiling header: {e}"))?;
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = command(cfg, specs, &exe);
    cmd.arg("run")
        .arg(game_dir.join(GAME_EXE))
        .arg("--console")
        .arg(&cfg.options.console)
        .arg("--execute")
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err));
    let child = cmd.spawn().map_err(|e| format!("could not start Foxhound: {e}"))?;
    *shared.child.lock().unwrap() = Some(child);
    emit_status(app, "running", "Playing with the Foxhound engine");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let mut slot = shared.child.lock().unwrap();
        match slot.as_mut().map(|c| c.try_wait()) {
            Some(Ok(Some(_))) | Some(Err(_)) => {
                *slot = None;
                break;
            }
            Some(Ok(None)) => continue,
            None => return Ok(()),
        }
    }
    Ok(())
}

pub fn run(app: AppHandle, shared: Arc<Shared>) {
    {
        let mut busy = shared.busy.lock().unwrap();
        if *busy {
            return;
        }
        *busy = true;
    }
    let result = steps(&app, &shared);
    *shared.busy.lock().unwrap() = false;
    match result {
        Ok(()) => emit_status(&app, "idle", "Ready"),
        Err(e) => emit_status(&app, "error", e),
    }
}

fn steps(app: &AppHandle, shared: &Shared) -> Result<(), String> {
    let mut cfg = Config::load();
    let game_dir = cfg.game_dir.clone().ok_or("Add your build first.")?;
    if !game_dir.join(GAME_EXE).is_file() {
        return Err(format!("{GAME_EXE} is no longer in the build folder."));
    }
    let specs = system::specs();
    emit_status(app, "preparing", "Getting ready");

    emit_progress(app, "engine", "Unpacking the engine", String::new(), 0, 0);
    engine::unpack(&cfg.install_dir)?;

    let sl = streamline_dir(&cfg);
    if wants_dlss(&cfg, &specs) && !download::streamline_ready(&sl) {
        emit_progress(app, "download", "Downloading NVIDIA DLSS files", "Connecting".into(), 0, 0);
        let mut report = |got: u64, total: u64| {
            emit_progress(app, "download", "Downloading NVIDIA DLSS files", format!("{} of {}", mb(got), mb(total)), got, total);
        };
        if let Err(e) = download::streamline(&sl, &mut report) {
            emit_progress(app, "download", "DLSS files could not be downloaded", e, 0, 0);
        }
    }

    // Windows 10's own Direct3D 12 refuses the translated shaders (shader model 6.6, descriptor heaps
    // indexed directly): every pipeline fails and the game closes within seconds. The engine fetches
    // Microsoft's newer runtime (the D3D12 Agility SDK, from nuget.org, its hash and signature checked)
    // into D3D12 beside itself; `run` does not ask for it, so it is done here, once.
    let core = engine::dir(&cfg.install_dir).join("D3D12").join("D3D12Core.dll");
    if specs.os_build < 22000 && !core.is_file() {
        emit_progress(app, "download", "Downloading Microsoft's Direct3D 12 runtime (Windows 10)", "About 22 MB, once".into(), 0, 0);
        let exe = engine::exe(&cfg.install_dir);
        let status = command(&cfg, &specs, &exe)
            .arg("get-d3d12")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| format!("could not start the engine: {e}"))?;
        if !status.success() || !core.is_file() {
            return Err("Windows 10 needs Microsoft's Direct3D 12 runtime beside the engine, and it could not be downloaded. Check the internet connection and try again.".into());
        }
    }

    emit_progress(app, "settings", "Applying your settings", String::new(), 0, 0);
    let _ = game_settings::apply(&cfg.data_dir(), &cfg.options);

    let version = engine::version().unwrap_or_default();
    let translator = engine::translator().unwrap_or_default();
    let done = cfg.preloaded.as_deref().is_some_and(|p| p == translator || p == version);
    if !done {
        emit_status(app, "preparing", "Preloading shaders. The first time takes a while.");
        preload(app, shared, &cfg, &specs, &game_dir)?;
        cfg = Config::load();
        cfg.preloaded = Some(translator);
        cfg.save()?;
    } else if cfg.preloaded.as_deref() != Some(translator.as_str()) {
        cfg.preloaded = Some(translator);
        cfg.save()?;
    }

    emit_progress(app, "game", "Starting the game", String::new(), 0, 0);
    play(app, shared, &cfg, &specs, &game_dir)?;
    let _ = game_settings::apply(&cfg.data_dir(), &cfg.options);
    Ok(())
}

pub fn stop(shared: &Shared) {
    if let Some(child) = shared.child.lock().unwrap().take() {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}
