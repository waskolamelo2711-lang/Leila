use crate::config::{Config, GAME_EXE};
use crate::{download, engine, foxhound, game_settings, system};
use regex::Regex;
use serde::Serialize;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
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
    ("VICTORY_RIPE_BLOCKS", "0"),
    ("VICTORY_TEXTURE_NO_WAIT", "1"),
    ("VICTORY_TEXTURE_CATCHUP", "0"),
    ("VICTORY_TEXTURE_STAGE_MS", "16"),
    ("VICTORY_LEVELS_ON_DEMAND", "0"),
    ("VICTORY_PRELUDE_UPLOADS", "1"),
    ("VICTORY_SHOW_NEW_LATER", "1"),
    ("VICTORY_POOL_SMALL", "0"),
    ("VICTORY_TABLED_REREAD", "1"),
    ("VICTORY_QUEUE_HOST_TEXTURES", "0"),
    ("VICTORY_HEAP_SYNC_FIRST", "1"),
    ("VICTORY_SYNC_IN_PLACE", "1"),
    ("VICTORY_SPANS_QUICK", "1"),
    ("VICTORY_SYNC_FINE", "1"),
    ("VICTORY_HEAP_SYNC_AT_SUBMIT", "1"),
    ("VICTORY_AMBIENT_AIR", "1.5"),
    ("VICTORY_AMBIENT_SPECULAR", "1"),
    ("VICTORY_EARLY_DEPTH", "1"),
    ("VICTORY_LEAVE_OUT", "02384a60fda6f2d0,731a39171b568298"),
    ("VICTORY_PIPELINE_BOOK", "1"),
    ("VICTORY_DYNAMIC_WAIT", "1"),
    ("VICTORY_HELPER_PRIORITY", "1"),
    ("VICTORY_TEXSPK_PASS_MS", "8"),
    ("VICTORY_PASSES_HOT", "1"),
    // A small fill of upload memory the title wrote itself, and a small copy at its place into bytes no
    // shader wrote lately, go on without the submitting thread waiting for every flight to land. The
    // first mission on an RTX 2060 SUPER waited 30 to 52 ms a frame there ("title memory read: a fill of
    // upload memory").
    ("VICTORY_FILL_TITLE", "1"),
    ("VICTORY_PLACED_TITLE", "1"),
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
    /// The player pressed Stop. A run ended that way is not a failure: nothing falls back to the
    /// other engine, and the game is not started again.
    pub stopped: AtomicBool,
}

impl Shared {
    /// Whether the player pressed Stop since this launch began (`prepare_and_play` clears it when
    /// a launch starts, so the flag only ever speaks for the run it was set in).
    pub fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }
}

/// The engine that starts the game. `Foxhound` is the one Leila now builds; `Victory` is the
/// previous engine, kept installed beside it so a failed Foxhound start can still play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    Foxhound,
    Victory,
}

impl Backend {
    pub fn name(self) -> &'static str {
        match self {
            Backend::Foxhound => "foxhound",
            Backend::Victory => "victory",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Backend::Foxhound => "Foxhound",
            Backend::Victory => "Victory (previous engine)",
        }
    }
}

/// Foxhound is chosen unless the user asked for the previous engine or this Leila build does not
/// carry Foxhound. The second value says why the older engine is used, when it is.
pub fn select_backend(cfg: &Config) -> (Backend, Option<String>) {
    select_backend_with(&cfg.options.engine, foxhound::bundled(), engine::bundled())
}

pub fn select_backend_with(requested: &str, foxhound_bundled: bool, victory_bundled: bool) -> (Backend, Option<String>) {
    if requested.eq_ignore_ascii_case("victory") {
        return (Backend::Victory, None);
    }
    if foxhound_bundled {
        return (Backend::Foxhound, None);
    }
    if victory_bundled {
        return (Backend::Victory, Some("This Leila build has no Foxhound engine; the previous engine is used.".into()));
    }
    (Backend::Victory, Some("No engine is bundled with this Leila build.".into()))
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

/// The previous engine's switches: unchanged, so a fallback to it behaves exactly as before.
pub fn environment(cfg: &Config, specs: &system::Specs) -> Vec<(String, String)> {
    let o = &cfg.options;
    let mut env: Vec<(String, String)> = BASE.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut set = |k: &str, v: String| env.push((k.to_string(), v));
    set("VICTORY_AMBIENT", format!("{:.2}", o.ambient.clamp(0.0, 2.0)));
    set("VICTORY_WATER_LIGHT", if o.water_light { "1".into() } else { "0".into() });
    if o.watchdog_off {
        set("VICTORY_TITLE_WATCHDOG", "0".into());
    }
    // Leila's mod menu (F4): only when on; off, the engine puts nothing of it in the game.
    if o.mod_menu {
        set("VICTORY_LEILA_MENU", "1".into());
    }
    // The game's own ray tracing: its structure builder runs, and the engine's estimate of the
    // indirect light steps aside by itself. The shader translator does not read this switch, so
    // turning it on or off needs no new preload.
    if o.ray_tracing {
        set("VICTORY_BVH_BUILDER", "1".into());
    }
    // The engine's F1 menu then shows only what works from it (saves, key bindings, the lines
    // that change at once): the rest is set here.
    set("VICTORY_LEILA_LAUNCHER", "1".into());
    if o.fullscreen {
        set("VICTORY_FULLSCREEN", "1".into());
    }
    if o.mouse_keyboard {
        set("VICTORY_MNK", "1".into());
        // Written with the default keys by the engine the first time.
        set("VICTORY_MNK_BINDINGS", cfg.install_dir.join("bindings.ini").to_string_lossy().into_owned());
        set("VICTORY_MOUSE_CAPTURE", "1".into());
    }
    if o.english_keyboard {
        set("VICTORY_IME_ENGLISH", "1".into());
    }
    // Story saves written out as readable JSON as the game loads and writes them.
    set("VICTORY_SAVE_CAPTURE", cfg.install_dir.join("saves-json").to_string_lossy().into_owned());
    if o.console == "series-x" {
        match o.resolution.as_str() {
            "1440" => set("VICTORY_NATIVE_1440P", "1".into()),
            "1080to1440" => set("VICTORY_RENDER_1080P", "1".into()),
            _ => {}
        }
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
            set("VICTORY_FRAMEGEN_X", o.frame_gen_x.clamp(2, 4).to_string());
            set("VICTORY_TEXTURE_ROOM_PERCENT", "80".into());
        }
        "fsr" if dlss => {
            set("VICTORY_FSR_FRAMEGEN", "1".into());
            set("VICTORY_FIDELITYFX_DIR", engine::fsr_dir(&cfg.install_dir).to_string_lossy().into_owned());
            set("VICTORY_FRAMEGEN_X", "2".into());
            set("VICTORY_TEXTURE_ROOM_PERCENT", "80".into());
        }
        _ => {}
    }
    let fps = if o.fps_cap == 0 { 1000 } else { o.fps_cap.clamp(20, 240) };
    set("VICTORY_FRAME_INTERVAL_US", (1_000_000 / fps).to_string());
    set("VICTORY_DATA_DIR", cfg.data_dir().to_string_lossy().into_owned());
    set("VICTORY_CACHE_DIR", cfg.cache_dir().to_string_lossy().into_owned());
    set("VICTORY_HOME", cfg.home_dir().to_string_lossy().into_owned());
    env
}

/// Whether Foxhound carries Leila's F4 overlay in this build. `capabilities.txt` is written by
/// `engine/build-foxhound.ps1`; upstream Foxhound itself has no such switch.
pub fn has_f4_overlay(cfg: &Config) -> bool {
    foxhound::has_capability(&cfg.install_dir, "f4-overlay")
}

/// The frame interval Foxhound reads (`VICTORY_FRAME_INTERVAL_MS`, checked in `victory-gpu`).
pub fn frame_interval_ms(fps_cap: u32) -> u64 {
    let fps = if fps_cap == 0 { 1000 } else { fps_cap.clamp(20, 240) };
    ((1000.0 / f64::from(fps)).round() as u64).max(1)
}

/// The switches Foxhound actually reads at the pinned commit. Anything in `Options` that has no
/// equivalent there is named in `notes`, never sent as an invented variable.
pub fn foxhound_environment(
    cfg: &Config,
    specs: &system::Specs,
    f4_overlay: bool,
    title_profile: bool,
) -> (Vec<(String, String)>, Vec<String>) {
    let o = &cfg.options;
    let mut env: Vec<(String, String)> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut set = |k: &str, v: String| env.push((k.to_string(), v));

    if let Some(game) = &cfg.game_dir {
        set("VICTORY_GAME_DIR", game.to_string_lossy().into_owned());
    }
    set("VICTORY_CACHE_DIR", cfg.cache_dir().to_string_lossy().into_owned());
    set("VICTORY_DATA_DIR", cfg.data_dir().to_string_lossy().into_owned());
    set("VICTORY_AMBIENT", format!("{:.2}", o.ambient.clamp(0.0, 2.0)));
    if o.ray_tracing {
        set("VICTORY_BVH_BUILDER", "1".into());
    }
    if f4_overlay {
        if o.mod_menu {
            set("VICTORY_LEILA_MENU", "1".into());
        }
    } else if o.mod_menu {
        notes.push("F4 menu: this Foxhound build does not carry Leila's overlay".into());
    }

    // A 1440p-tall output and the upscaler route need a title profile with the matching groups
    // (`run` reads them). Without one Foxhound keeps the program's own output, so nothing is asked.
    if o.console == "series-x" {
        match o.resolution.as_str() {
            "4k" => notes.push("4K output: the Foxhound command line has no 4K route at the pinned commit".into()),
            "1440" if title_profile => set("VICTORY_NATIVE_1440P", "1".into()),
            "1080to1440" if title_profile => set("VICTORY_RENDER_1080P", "1".into()),
            "1440" | "1080to1440" => {
                notes.push("1440p output: needs a title profile for your build; the game's own output is used".into())
            }
            _ => {}
        }
    }

    let sl = streamline_dir(cfg);
    let dlss = wants_dlss(cfg, specs) && download::streamline_ready(&sl);
    if dlss {
        set("VICTORY_DLSS", "1".into());
        set("VICTORY_DLSS_MODE", o.dlss.clone());
        set("VICTORY_STREAMLINE_DIR", sl.to_string_lossy().into_owned());
    } else if o.dlss != "off" || o.frame_gen != "off" {
        notes.push("DLSS and frame generation need an NVIDIA RTX card and the Streamline files; left off".into());
    }
    match o.frame_gen.as_str() {
        "dlss" if dlss => {
            // Foxhound's frame generation is 2x (`VICTORY_FRAMEGEN=1`); there is no 3x/4x switch.
            set("VICTORY_FRAMEGEN", "1".into());
            set("VICTORY_TEXTURE_ROOM_PERCENT", "80".into());
            if o.frame_gen_x > 2 {
                notes.push(format!("{}x generated frames: Foxhound generates 2x only", o.frame_gen_x));
            }
        }
        "fsr" if dlss => {
            set("VICTORY_FSR_FRAMEGEN", "1".into());
            set("VICTORY_FIDELITYFX_DIR", engine::fsr_dir(&cfg.install_dir).to_string_lossy().into_owned());
            set("VICTORY_TEXTURE_ROOM_PERCENT", "80".into());
        }
        _ => {}
    }
    set("VICTORY_FRAME_INTERVAL_MS", frame_interval_ms(o.fps_cap).to_string());

    // Leila options Foxhound does not read at the pinned commit. They stay in the config, ready
    // for the port, and are named here so nothing looks enabled that is not.
    if o.fullscreen {
        notes.push("Fullscreen: Foxhound has no switch for it yet".into());
    }
    if o.mouse_keyboard {
        notes.push("Mouse and keyboard: Foxhound has no switch for it yet".into());
    }
    if o.english_keyboard {
        notes.push("English keyboard layout: Foxhound has no switch for it yet".into());
    }
    if o.watchdog_off {
        notes.push("Slow-load watchdog: Foxhound has no switch for it yet (its own load handling is used)".into());
    }
    if o.water_light {
        notes.push("Water lighting: Foxhound has no switch for it yet".into());
    }
    (env, notes)
}

fn victory_dir(install: &Path) -> PathBuf {
    engine::dir(install)
}

fn backend_exe(cfg: &Config, backend: Backend) -> PathBuf {
    match backend {
        Backend::Foxhound => foxhound::exe(&cfg.install_dir),
        Backend::Victory => engine::exe(&cfg.install_dir),
    }
}

fn backend_dir(cfg: &Config, backend: Backend) -> PathBuf {
    match backend {
        Backend::Foxhound => foxhound::dir(&cfg.install_dir),
        Backend::Victory => victory_dir(&cfg.install_dir),
    }
}

fn command(cfg: &Config, backend: Backend, env: Vec<(String, String)>) -> Command {
    let mut cmd = Command::new(backend_exe(cfg, backend));
    cmd.current_dir(backend_dir(cfg, backend));
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().starts_with("VICTORY_") {
            cmd.env_remove(k);
        }
    }
    for (k, v) in env {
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

fn note_block(log: &mut std::fs::File, backend: Backend, notes: &[String]) {
    let _ = writeln!(
        log,
        "engine: {} ({})",
        backend.label(),
        match backend {
            Backend::Foxhound => foxhound::commit().unwrap_or_else(|| "no commit".into()),
            Backend::Victory => engine::version().unwrap_or_else(|| "no version".into()),
        }
    );
    for note in notes {
        let _ = writeln!(log, "not available in this engine: {note}");
    }
}

/// Runs a child whose output is read line by line into the log, and hands its own lines to
/// `on_line`. Standard error is drained on a thread of its own, prefixed, into the same log: a
/// preload that fails says why there instead of into nothing, and a full error pipe can never
/// block the child.
///
/// The child stays in `Shared` so Stop can kill it.
fn run_logged(
    shared: &Shared,
    mut cmd: Command,
    log: &mut std::fs::File,
    mut on_line: impl FnMut(&str),
) -> Result<(), String> {
    let errors = log.try_clone().map_err(|e| format!("could not write to the log: {e}"))?;
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("could not start the engine: {e}"))?;
    let stdout = child.stdout.take().ok_or("no output from the engine")?;
    let stderr = child.stderr.take();
    let drain = stderr.map(|stderr| {
        let mut sink = errors;
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                // Not `error:`: the engine writes its own tracing lines there too, and a line that
                // is not a failure must not read as one.
                let _ = writeln!(sink, "stderr: {line}");
            }
            let _ = sink.flush();
        })
    });
    *shared.child.lock().unwrap() = Some(child);
    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let _ = writeln!(log, "{line}");
        on_line(line.trim());
    }
    let status = shared.child.lock().unwrap().take().map(|mut c| c.wait());
    if let Some(drain) = drain {
        let _ = drain.join();
    }
    match status {
        Some(Ok(s)) if s.success() => Ok(()),
        Some(Ok(s)) => Err(format!("the engine stopped ({s})")),
        Some(Err(e)) => Err(e.to_string()),
        None => Err("the engine was stopped".into()),
    }
}

fn preload(app: &AppHandle, shared: &Shared, cfg: &Config, specs: &system::Specs, game_dir: &Path) -> Result<(), String> {
    let (_, mut log) = log_file(cfg, "preload")?;
    let mut cmd = command(cfg, Backend::Victory, environment(cfg, specs));
    cmd.arg("preload").arg(game_dir);
    let shaders = Regex::new(r"^(\d+) shaders in the cache").unwrap();
    let to_make = Regex::new(r"; (\d+) to make, \d+ processes").unwrap();
    let made = Regex::new(r"^(\d+) of (\d+), \d+ s$").unwrap();
    let library_total = Regex::new(r"^into the pipeline library: (\d+) pipelines").unwrap();
    let library = Regex::new(r"^(\d+) of (\d+) in the library").unwrap();
    let mut pipelines_total = 0u64;
    emit_progress(app, "preload", "Translating shaders", "Starting".into(), 0, 0);
    run_logged(shared, cmd, &mut log, |line| {
        if let Some(c) = shaders.captures(line) {
            let n: u64 = c[1].parse().unwrap_or(0);
            emit_progress(app, "preload", "Translating shaders", format!("{n} shaders translated so far (about 25,800 in all)"), n, 0);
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
    })
}

/// What a launch still has to do before Foxhound starts the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PreloadPlan {
    /// `victory shaders`: the translation cache is for another engine or another translator.
    shaders: bool,
    /// `victory warm`: pipelines earlier runs wrote down have not been made yet.
    warm: bool,
}

impl PreloadPlan {
    fn any(self) -> bool {
        self.shaders || self.warm
    }
}

/// What `preload_foxhound` did, so `prepare_and_play` writes the mark of each step that finished.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct PreloadDone {
    shaders: bool,
    warm: bool,
}

/// The shader translation and the pipeline warm-up have a mark each. `victory run` keeps writing
/// the pipelines it makes into the book (`VICTORY_PIPELINE_BOOK=1`), after the translation was
/// done, so a translated cache says nothing about them: the warm belongs to the launch after the
/// run that wrote them, not to the translation's mark.
fn preload_plan(shaders_done: bool, warmed: Option<&str>, warm_key: &str) -> PreloadPlan {
    PreloadPlan { shaders: !shaders_done, warm: warmed != Some(warm_key) }
}

/// Whether a warm that ended well settles its mark. With no pipeline in the book yet (the first
/// run has not written any down), there was nothing to warm: the next launch must try again.
fn warm_is_done(ended_well: bool, in_book: u64) -> bool {
    ended_well && in_book > 0
}

/// `victory shaders <folder>` and `victory warm`: the two commands Foxhound's CLI has for the
/// work Leila's old `preload` did. The output lines parsed here are the ones printed by
/// `translate::precompile` and `warm::run` at the pinned commit.
///
/// `warm` resumes: what it made is kept in `warm-done.txt` under a fingerprint of the translator,
/// the driver and the program, and a later warm makes nothing again that is listed there (and
/// skips what `warm-bad.txt` names as refused). Running it again after a run is therefore cheap
/// and completes what the run added.
fn preload_foxhound(
    app: &AppHandle,
    shared: &Shared,
    cfg: &Config,
    specs: &system::Specs,
    game_dir: &Path,
    notes: &[String],
    title_profile: bool,
    plan: PreloadPlan,
) -> Result<PreloadDone, String> {
    let (env, _) = foxhound_environment(cfg, specs, has_f4_overlay(cfg), title_profile);
    let (_, mut log) = log_file(cfg, "preload")?;
    note_block(&mut log, Backend::Foxhound, notes);
    let _ = writeln!(
        log,
        "preload: shaders {}, pipelines {}",
        if plan.shaders { "to translate" } else { "already translated" },
        if plan.warm { "to warm" } else { "already warm" }
    );
    let mut done = PreloadDone::default();

    if plan.shaders {
        let cached = Regex::new(r"^(\d+) shaders in the cache, (\d+) do not translate").unwrap();
        emit_progress(app, "preload", "Translating shaders", "Starting".into(), 0, 0);
        let mut cmd = command(cfg, Backend::Foxhound, env.clone());
        cmd.arg("shaders").arg(game_dir);
        run_logged(shared, cmd, &mut log, |line| {
            if let Some(c) = cached.captures(line) {
                let n: u64 = c[1].parse().unwrap_or(0);
                emit_progress(app, "preload", "Translating shaders", format!("{n} shaders in the cache"), n, 0);
            }
        })?;
        done.shaders = true;
    }

    if plan.warm {
        // Failing to warm them is not fatal: a run makes the ones it needs itself. It is written
        // to the log, and the mark stays clear so the next launch tries again.
        let known = Regex::new(r"^(\d+) pipelines known, \d+ made before .*; (\d+) to make").unwrap();
        let made = Regex::new(r"^(\d+) of (\d+), [\d.]+ s$").unwrap();
        let mut in_book = 0u64;
        emit_progress(app, "preload", "Building pipelines", "Starting".into(), 0, 0);
        let mut cmd = command(cfg, Backend::Foxhound, env);
        cmd.arg("warm");
        let ended = run_logged(shared, cmd, &mut log, |line| {
            if let Some(c) = known.captures(line) {
                in_book = c[1].parse().unwrap_or(0);
                let t: u64 = c[2].parse().unwrap_or(0);
                emit_progress(app, "preload", "Building pipelines", format!("0 of {t}"), 0, t);
            } else if let Some(c) = made.captures(line) {
                let (n, t): (u64, u64) = (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0));
                emit_progress(app, "preload", "Building pipelines", format!("{n} of {t}"), n, t);
            }
        });
        let ended_well = match ended {
            Ok(()) => true,
            Err(e) => {
                let _ = writeln!(log, "pipeline warm-up did not finish: {e}");
                false
            }
        };
        done.warm = warm_is_done(ended_well, in_book);
        if !done.warm && ended_well {
            let _ = writeln!(
                log,
                "no pipeline written down yet: the first run writes them and the next launch warms them"
            );
        }
    }
    let _ = writeln!(log, "preload done: shaders {}, pipelines {}", done.shaders, done.warm);
    Ok(done)
}

fn play(app: &AppHandle, shared: &Shared, cfg: &Config, specs: &system::Specs, game_dir: &Path) -> Result<(), String> {
    let version = engine::version().unwrap_or_default();
    let mark = cfg.home_dir().join("warmed").join(format!("{}.txt", &version[..version.len().min(16)]));
    let mut restarted = false;
    loop {
        let first = !mark.exists();
        let (_, log) = log_file(cfg, "game")?;
        let err = log.try_clone().map_err(|e| e.to_string())?;
        let mut cmd = command(cfg, Backend::Victory, environment(cfg, specs));
        if first && !restarted {
            cmd.env("VICTORY_WARMUP_RESTART", "10");
            cmd.env("VICTORY_WARMUP_MARK", &mark);
            cmd.env("VICTORY_MENU_PLAY", "cmd.exe");
            cmd.env("VICTORY_MENU_ARGS", "/c exit");
        }
        cmd.arg("run")
            .arg(game_dir.join(GAME_EXE))
            .arg("--console")
            .arg(&cfg.options.console)
            .arg("--execute")
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(err));
        let child = cmd.spawn().map_err(|e| format!("could not start the game: {e}"))?;
        *shared.child.lock().unwrap() = Some(child);
        emit_status(
            app,
            "running",
            if first && !restarted { "Playing. The first start of a new version restarts once after it loads." } else { "Playing" },
        );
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
        if first && !restarted && mark.exists() {
            restarted = true;
            let _ = game_settings::apply(&cfg.data_dir(), &cfg.options);
            emit_status(app, "preparing", "Restarting once after the first start");
            std::thread::sleep(std::time::Duration::from_secs(3));
            continue;
        }
        return Ok(());
    }
}

/// What the end of a Foxhound run means. Zero is the player leaving the game. Another code is a
/// start that failed, which `steps` may replay on the previous engine — but a run the player
/// ended with Stop is neither a failure nor something to start again.
fn exit_outcome(stopped: bool, status: Result<std::process::ExitStatus, std::io::Error>) -> Result<(), String> {
    if stopped {
        return Ok(());
    }
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(match s.code() {
            Some(code) => format!("the game ended with code {code}"),
            None => format!("the game ended ({s})"),
        }),
        Err(e) => Err(format!("could not read how the game ended: {e}")),
    }
}

/// Foxhound's own run command: `victory run <exe> --console <profile> --execute`. There is no
/// first-start restart with this engine: its preload is the `shaders`/`warm` pair above.
///
/// A non-zero end is returned as an error, so `steps` can start the previous engine instead of
/// leaving the player with a closed game and no word of why.
fn play_foxhound(
    app: &AppHandle,
    shared: &Shared,
    cfg: &Config,
    specs: &system::Specs,
    game_dir: &Path,
    notes: &[String],
    title_profile: bool,
) -> Result<(), String> {
    let (mut env, _) = foxhound_environment(cfg, specs, has_f4_overlay(cfg), title_profile);
    // A run writes down the pipelines it made, so the next preload can build them ahead.
    env.push(("VICTORY_PIPELINE_BOOK".into(), "1".into()));
    let (_, mut log) = log_file(cfg, "game")?;
    note_block(&mut log, Backend::Foxhound, notes);
    let err = log.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = command(cfg, Backend::Foxhound, env);
    cmd.arg("run")
        .arg(game_dir.join(GAME_EXE))
        .arg("--console")
        .arg(&cfg.options.console)
        .arg("--execute")
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(err));
    let child = cmd.spawn().map_err(|e| format!("could not start the game: {e}"))?;
    *shared.child.lock().unwrap() = Some(child);
    emit_status(app, "running", "Playing");
    loop {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let mut slot = shared.child.lock().unwrap();
        match slot.as_mut().map(|c| c.try_wait()) {
            Some(Ok(Some(status))) => {
                *slot = None;
                return exit_outcome(shared.stopped(), Ok(status));
            }
            Some(Err(e)) => {
                *slot = None;
                return exit_outcome(shared.stopped(), Err(e));
            }
            Some(Ok(None)) => continue,
            // Stop took the child out of the slot: the player ended the game.
            None => return Ok(()),
        }
    }
}

/// `victory title-profile status <exe>`: one line, `loaded <folder>` when a profile matches this
/// executable. Without one, Foxhound keeps the program's own output and ignores the 1440p route.
fn title_profile_loaded(cfg: &Config, _specs: &system::Specs) -> bool {
    let Some(game_dir) = &cfg.game_dir else { return false };
    let mut env: Vec<(String, String)> = Vec::new();
    env.push(("VICTORY_CACHE_DIR".into(), cfg.cache_dir().to_string_lossy().into_owned()));
    env.push(("VICTORY_DATA_DIR".into(), cfg.data_dir().to_string_lossy().into_owned()));
    if let Some(game) = &cfg.game_dir {
        env.push(("VICTORY_GAME_DIR".into(), game.to_string_lossy().into_owned()));
    }
    let mut cmd = command(cfg, Backend::Foxhound, env);
    cmd.arg("title-profile").arg("status").arg(game_dir.join(GAME_EXE));
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    let output = match cmd.output() {
        Ok(o) => o,
        Err(_) => return false,
    };
    String::from_utf8_lossy(&output.stdout).lines().next().is_some_and(|l| l.trim().starts_with("loaded "))
}

fn prepare_and_play(app: &AppHandle, shared: &Shared, backend: Backend) -> Result<(), String> {
    // A launch of its own: a Stop pressed for an earlier run says nothing about this one.
    shared.stopped.store(false, Ordering::SeqCst);
    let mut cfg = Config::load();
    let game_dir = cfg.game_dir.clone().ok_or("Add your build first.")?;
    if !game_dir.join(GAME_EXE).is_file() {
        return Err(format!("{GAME_EXE} is no longer in the build folder."));
    }
    let specs = system::specs();
    emit_status(app, "preparing", "Getting ready");

    match backend {
        Backend::Foxhound => {
            emit_progress(app, "engine", "Installing Foxhound", String::new(), 0, 0);
            foxhound::unpack(&cfg.install_dir)?;
        }
        Backend::Victory => {
            emit_progress(app, "engine", "Unpacking the engine", String::new(), 0, 0);
            engine::unpack(&cfg.install_dir)?;
        }
    }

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
    // indexed directly): every pipeline fails and the game closes within seconds. Both engines fetch
    // Microsoft's newer runtime (the D3D12 Agility SDK, from nuget.org, its hash and signature checked)
    // into D3D12 beside themselves; `run` does not ask for it, so it is done here, once.
    let core = backend_dir(&cfg, backend).join("D3D12").join("D3D12Core.dll");
    if specs.os_build < 22000 && !core.is_file() {
        emit_progress(app, "download", "Downloading Microsoft's Direct3D 12 runtime (Windows 10)", "About 22 MB, once".into(), 0, 0);
        let env = match backend {
            Backend::Foxhound => foxhound_environment(&cfg, &specs, has_f4_overlay(&cfg), title_profile_loaded(&cfg, &specs)).0,
            Backend::Victory => environment(&cfg, &specs),
        };
        let status = command(&cfg, backend, env)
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

    let title_profile = match backend {
        Backend::Foxhound => title_profile_loaded(&cfg, &specs),
        Backend::Victory => false,
    };
    let (mut notes, shader_key, warm_key, version) = match backend {
        Backend::Foxhound => {
            let (_, notes) = foxhound_environment(&cfg, &specs, has_f4_overlay(&cfg), title_profile);
            let translator = foxhound::translator().unwrap_or_default();
            let key = format!("foxhound:{translator}");
            let warm = format!("foxhound-warm:{translator}");
            (notes, key, Some(warm), foxhound::version().unwrap_or_default())
        }
        Backend::Victory => {
            let translator = engine::translator().unwrap_or_default();
            (Vec::new(), translator.clone(), None, engine::version().unwrap_or_default())
        }
    };
    notes.sort();
    notes.dedup();

    // The translation's mark, and only it: the pipelines a run writes down have their own.
    let shaders_done = cfg.preloaded.as_deref().is_some_and(|p| p == shader_key || p == version);
    let plan = match warm_key.as_deref() {
        Some(warm) => preload_plan(shaders_done, cfg.pipelines_warmed.as_deref(), warm),
        None => PreloadPlan { shaders: !shaders_done, warm: false },
    };
    if plan.any() {
        emit_status(
            app,
            "preparing",
            match backend {
                Backend::Foxhound if plan.shaders => "Preparing Foxhound's shaders. The first time takes a while.",
                Backend::Foxhound => "Making the pipelines earlier runs wrote down.",
                Backend::Victory => "Preloading shaders. The first time takes a while.",
            },
        );
        match backend {
            Backend::Foxhound => {
                let done = preload_foxhound(app, shared, &cfg, &specs, &game_dir, &notes, title_profile, plan)?;
                cfg = Config::load();
                if done.shaders {
                    cfg.preloaded = Some(shader_key.clone());
                }
                if done.warm {
                    cfg.pipelines_warmed = warm_key.clone();
                }
                if done.shaders || done.warm {
                    cfg.save()?;
                }
            }
            Backend::Victory => {
                preload(app, shared, &cfg, &specs, &game_dir)?;
                cfg = Config::load();
                cfg.preloaded = Some(shader_key.clone());
                cfg.save()?;
            }
        }
    } else if cfg.preloaded.as_deref() != Some(shader_key.as_str()) {
        // An older Leila wrote the engine's version there; the mark is the translator's now.
        cfg.preloaded = Some(shader_key);
        cfg.save()?;
    }

    emit_progress(app, "game", "Starting the game", String::new(), 0, 0);
    match backend {
        Backend::Foxhound => {
            // The run keeps writing the pipelines it makes into the book, so the next launch has
            // something new to warm: the mark says nothing about what this run will add.
            if cfg.pipelines_warmed.is_some() {
                cfg.pipelines_warmed = None;
                cfg.save()?;
            }
            play_foxhound(app, shared, &cfg, &specs, &game_dir, &notes, title_profile)?
        }
        Backend::Victory => play(app, shared, &cfg, &specs, &game_dir)?,
    }
    let _ = game_settings::apply(&cfg.data_dir(), &cfg.options);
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

/// Whether a failed start may be replayed on the previous engine. The engine the user asked for
/// is not second-guessed, and a run the player stopped is never started again.
fn may_fall_back(backend: Backend, requested: &str, victory_bundled: bool, stopped: bool) -> bool {
    backend == Backend::Foxhound && !requested.eq_ignore_ascii_case("victory") && victory_bundled && !stopped
}

fn steps(app: &AppHandle, shared: &Shared) -> Result<(), String> {
    let cfg = Config::load();
    let requested = cfg.options.engine.clone();
    let (backend, why) = select_backend(&cfg);
    if let Some(why) = &why {
        emit_progress(app, "engine", "Choosing the engine", why.clone(), 0, 0);
    }
    let result = prepare_and_play(app, shared, backend);
    let mut cfg = Config::load();
    match result {
        Ok(()) => {
            cfg.engine_last = Some(backend.name().into());
            cfg.engine_fallback = None;
            cfg.save()?;
            Ok(())
        }
        Err(e) if may_fall_back(backend, &requested, engine::bundled(), shared.stopped()) => {
            // Foxhound failed. The previous engine is still installed untouched beside it: say
            // what happened, then play with it rather than leaving the player with nothing.
            stop(shared);
            emit_status(app, "preparing", format!("Foxhound failed ({e}). The previous engine is used."));
            cfg = Config::load();
            cfg.engine_last = Some(Backend::Victory.name().into());
            cfg.engine_fallback = Some(e.clone());
            cfg.save()?;
            prepare_and_play(app, shared, Backend::Victory)
                .map_err(|fallback| format!("Foxhound failed ({e}), and the previous engine failed too ({fallback})"))?;
            let mut cfg = Config::load();
            cfg.engine_last = Some(Backend::Victory.name().into());
            cfg.save()?;
            Ok(())
        }
        Err(e) => Err(e),
    }
}

pub fn stop(shared: &Shared) {
    // Read by `play_foxhound` when the run ends: the player ended it, so it is not a failure and
    // the game is not started again on the other engine.
    shared.stopped.store(true, Ordering::SeqCst);
    if let Some(child) = shared.child.lock().unwrap().take() {
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &child.id().to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn specs() -> system::Specs {
        system::Specs {
            cpu: "test".into(),
            threads: 8,
            ram_mb: 16_000,
            gpu: Some(system::Gpu { name: "NVIDIA GeForce RTX 2060".into(), vram_mb: 8_000, vendor: "NVIDIA".into() }),
            os: "Windows 11".into(),
            os_build: 26200,
        }
    }

    fn config() -> Config {
        let mut cfg = Config::default();
        cfg.game_dir = Some(PathBuf::from(r"C:\game"));
        cfg.install_dir = PathBuf::from(r"C:\Leila");
        cfg
    }

    #[test]
    fn foxhound_is_the_default_and_the_previous_engine_is_a_fallback() {
        assert_eq!(select_backend_with("foxhound", true, true).0, Backend::Foxhound);
        assert_eq!(select_backend_with("foxhound", false, true).0, Backend::Victory);
        assert!(select_backend_with("foxhound", false, true).1.is_some());
        assert_eq!(select_backend_with("victory", true, true).0, Backend::Victory);
        assert_eq!(select_backend_with("victory", true, true).1, None);
    }

    #[test]
    fn the_frame_interval_is_in_milliseconds() {
        assert_eq!(frame_interval_ms(0), 1);
        assert_eq!(frame_interval_ms(30), 33);
        assert_eq!(frame_interval_ms(60), 17);
        assert_eq!(frame_interval_ms(240), 4);
        assert_eq!(frame_interval_ms(1), 50);
    }

    #[test]
    fn foxhound_gets_only_the_switches_it_reads() {
        let cfg = config();
        let (env, notes) = foxhound_environment(&cfg, &specs(), false, false);
        let get = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        assert_eq!(get("VICTORY_CACHE_DIR").as_deref(), Some(r"C:\Leila\cache"));
        assert_eq!(get("VICTORY_DATA_DIR").as_deref(), Some(r"C:\Leila\data"));
        assert_eq!(get("VICTORY_GAME_DIR").as_deref(), Some(r"C:\game"));
        assert_eq!(get("VICTORY_FRAME_INTERVAL_MS").as_deref(), Some("1"));
        // No profile: no 1440p switch. The old engine's switches are not forwarded.
        assert_eq!(get("VICTORY_NATIVE_1440P"), None);
        assert_eq!(get("VICTORY_HOME"), None);
        assert_eq!(get("VICTORY_FULLSCREEN"), None);
        assert_eq!(get("VICTORY_MNK"), None);
        assert_eq!(get("VICTORY_SAVE_CAPTURE"), None);
        assert_eq!(get("VICTORY_LEILA_LAUNCHER"), None);
        assert_eq!(get("VICTORY_FRAME_INTERVAL_US"), None);
        assert!(notes.iter().any(|n| n.contains("Fullscreen")));
        assert!(notes.iter().any(|n| n.contains("F4 menu")));
    }

    #[test]
    fn a_title_profile_allows_the_1440p_switches() {
        let mut cfg = config();
        cfg.options.console = "series-x".into();
        cfg.options.resolution = "1440".into();
        let (env, _) = foxhound_environment(&cfg, &specs(), false, true);
        assert!(env.iter().any(|(k, v)| k == "VICTORY_NATIVE_1440P" && v == "1"));
        cfg.options.resolution = "1080to1440".into();
        let (env, _) = foxhound_environment(&cfg, &specs(), false, true);
        assert!(env.iter().any(|(k, v)| k == "VICTORY_RENDER_1080P" && v == "1"));
    }

    #[test]
    fn the_mod_menu_is_asked_for_only_when_the_build_carries_it() {
        let cfg = config();
        let (env, notes) = foxhound_environment(&cfg, &specs(), true, false);
        assert!(env.iter().any(|(k, v)| k == "VICTORY_LEILA_MENU" && v == "1"));
        assert!(!notes.iter().any(|n| n.contains("F4 menu")));
        let (env, _) = foxhound_environment(&cfg, &specs(), false, false);
        assert!(!env.iter().any(|(k, _)| k == "VICTORY_LEILA_MENU"));
    }

    #[test]
    fn the_previous_engine_environment_is_still_complete() {
        let cfg = config();
        let env = environment(&cfg, &specs());
        let get = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        assert_eq!(get("VICTORY_LEILA_LAUNCHER").as_deref(), Some("1"));
        assert_eq!(get("VICTORY_SAVE_CAPTURE").as_deref(), Some(r"C:\Leila\saves-json"));
        assert_eq!(get("VICTORY_HOME").as_deref(), Some(r"C:\Leila\home"));
        assert_eq!(get("VICTORY_FRAME_INTERVAL_US").as_deref(), Some("1000"));
    }

    fn status(code: u32) -> std::process::ExitStatus {
        use std::os::windows::process::ExitStatusExt;
        std::process::ExitStatus::from_raw(code)
    }

    #[test]
    fn a_failed_start_is_an_error_but_a_stopped_game_is_not() {
        // A game left normally is not a failure.
        assert_eq!(exit_outcome(false, Ok(status(0))), Ok(()));
        // Another code is: it reaches `steps`, which may start the previous engine.
        let failed = exit_outcome(false, Ok(status(3))).unwrap_err();
        assert!(failed.contains("code 3"), "{failed}");
        // Stop: the run the player ended is neither a failure nor a reason to start again.
        assert_eq!(exit_outcome(true, Ok(status(3))), Ok(()));
        assert_eq!(exit_outcome(true, Ok(status(0))), Ok(()));
    }

    #[test]
    fn a_failed_foxhound_start_falls_back_to_the_previous_engine() {
        assert!(may_fall_back(Backend::Foxhound, "foxhound", true, false));
        // The user asked for the previous engine: nothing to fall back to.
        assert!(!may_fall_back(Backend::Foxhound, "victory", true, false));
        // No previous engine in this build: there is nothing to play with.
        assert!(!may_fall_back(Backend::Foxhound, "foxhound", false, false));
        // Victory itself failing is not a Foxhound start failure.
        assert!(!may_fall_back(Backend::Victory, "foxhound", true, false));
    }

    #[test]
    fn a_run_the_player_stopped_never_falls_back() {
        assert!(!may_fall_back(Backend::Foxhound, "foxhound", true, true));
        // The same failure, had the player not stopped it, would have fallen back.
        assert!(may_fall_back(Backend::Foxhound, "foxhound", true, false));
    }

    #[test]
    fn a_translated_cache_does_not_mean_the_pipelines_are_warm() {
        let warm = "foxhound-warm:t1";
        // Translated before, and the pipelines a run wrote down were never warmed: the warm runs.
        assert_eq!(preload_plan(true, None, warm), PreloadPlan { shaders: false, warm: true });
        assert!(preload_plan(true, None, warm).any());
        // Both marks settled: nothing to do.
        assert_eq!(preload_plan(true, Some(warm), warm), PreloadPlan { shaders: false, warm: false });
        assert!(!preload_plan(true, Some(warm), warm).any());
        // A new translator: the translation runs again, the warm was already settled for it.
        assert_eq!(preload_plan(false, Some(warm), warm), PreloadPlan { shaders: true, warm: false });
        // The warm of another translator says nothing about this one's book.
        assert!(preload_plan(true, Some("foxhound-warm:t0"), warm).warm);
    }

    #[test]
    fn an_empty_pipeline_book_is_not_warmed_for_good() {
        // Warm ended well but no run has written any pipeline down: try again next launch.
        assert!(!warm_is_done(true, 0));
        assert!(warm_is_done(true, 1));
        assert!(warm_is_done(true, 84_000));
        // A warm that failed settles nothing, whatever the book holds.
        assert!(!warm_is_done(false, 84_000));
    }

    #[test]
    fn a_preload_that_fails_says_why_in_the_log() {
        let path = std::env::temp_dir().join(format!("leila-preload-log-{}.log", std::process::id()));
        let mut log = std::fs::File::create(&path).unwrap();
        let shared = Shared::default();
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", "echo translating & echo shader 12 did not translate 1>&2 & exit /b 3"]);
        cmd.creation_flags(CREATE_NO_WINDOW);
        let mut seen = Vec::new();
        let ended = run_logged(&shared, cmd, &mut log, |line| seen.push(line.to_string()));
        let written = std::fs::read_to_string(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert!(ended.is_err(), "exit code 3 is a failure");
        assert_eq!(seen, vec!["translating".to_string()]);
        assert!(written.contains("translating"), "{written}");
        // Standard error is no longer thrown away: it is in the log, marked as such.
        assert!(written.contains("stderr: shader 12 did not translate"), "{written}");
    }
}
