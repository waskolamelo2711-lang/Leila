mod config;
mod download;
mod engine;
mod foxhound;
mod game_settings;
mod launch;
mod prereqs;
mod system;
mod update;

use config::{Config, Graphics, Options, GAME_EXE};
use launch::Shared;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct View {
    config: Config,
    engine_bundled: bool,
    engine_ready: bool,
    engine_version: Option<String>,
    foxhound_bundled: bool,
    foxhound_ready: bool,
    foxhound_version: Option<String>,
    foxhound_commit: Option<String>,
    foxhound_capabilities: Vec<String>,
    engine_backups: usize,
    /// The engine the next launch will use, after the fallback rules: `foxhound` or `victory`.
    engine_active: String,
    engine_last: Option<String>,
    engine_fallback: Option<String>,
    dlss_ready: bool,
    busy: bool,
    settings_found: bool,
    app_version: &'static str,
}

fn view(shared: &Shared) -> View {
    let config = Config::load();
    let (backend, _) = launch::select_backend(&config);
    View {
        engine_bundled: engine::bundled(),
        engine_ready: engine::ready(&config.install_dir),
        engine_version: engine::version().map(|v| v.chars().take(12).collect()),
        foxhound_bundled: foxhound::bundled(),
        foxhound_ready: foxhound::ready(&config.install_dir),
        foxhound_version: foxhound::version().map(|v| v.chars().take(12).collect()),
        foxhound_commit: foxhound::commit().map(|v| v.chars().take(12).collect()),
        foxhound_capabilities: foxhound::capabilities(&config.install_dir),
        engine_backups: foxhound::backups(&config.install_dir).len(),
        engine_active: backend.name().into(),
        engine_last: config.engine_last.clone(),
        engine_fallback: config.engine_fallback.clone(),
        dlss_ready: download::streamline_ready(&launch::streamline_dir(&config)),
        busy: *shared.busy.lock().unwrap(),
        settings_found: !game_settings::files(&config.data_dir()).is_empty(),
        app_version: update::current(),
        config,
    }
}

fn specs() -> &'static system::Specs {
    static SPECS: OnceLock<system::Specs> = OnceLock::new();
    SPECS.get_or_init(system::specs)
}

fn report() -> system::Report {
    system::report(specs(), Config::load().logs_dir())
}

#[tauri::command]
fn state(shared: State<Arc<Shared>>) -> View {
    view(&shared)
}

#[tauri::command]
fn set_game_dir(path: String, shared: State<Arc<Shared>>) -> Result<View, String> {
    let dir = PathBuf::from(path);
    if !dir.join(GAME_EXE).is_file() {
        return Err(format!("That folder does not have {GAME_EXE} in it. Pick the folder with the game files and the exe."));
    }
    let mut cfg = Config::load();
    cfg.game_dir = Some(dir);
    cfg.save()?;
    Ok(view(&shared))
}

#[tauri::command]
fn set_install_dir(path: String, shared: State<Arc<Shared>>) -> Result<View, String> {
    if *shared.busy.lock().unwrap() {
        return Err("Wait for the game to close first.".into());
    }
    let mut cfg = Config::load();
    let dir = PathBuf::from(path);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    cfg.install_dir = if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("leila")) { dir } else { dir.join("Leila") };
    cfg.preloaded = None;
    cfg.pipelines_warmed = None;
    cfg.save()?;
    Ok(view(&shared))
}

#[tauri::command]
fn save_options(options: Options, shared: State<Arc<Shared>>) -> Result<View, String> {
    let mut cfg = Config::load();
    cfg.options = options;
    cfg.save()?;
    let _ = game_settings::apply(&cfg.data_dir(), &cfg.options);
    Ok(view(&shared))
}

#[tauri::command]
fn preset(name: String) -> Graphics {
    Graphics::preset(&name)
}

#[tauri::command]
fn recommended() -> Options {
    let e = report().estimate;
    let mut o = Config::load().options;
    o.preset = e.preset.clone();
    o.graphics = Graphics::preset(&e.preset);
    o.console = e.console.clone();
    o.dlss = e.dlss.clone();
    o
}

#[tauri::command]
async fn system_report() -> system::Report {
    report()
}

#[tauri::command]
fn prerequisites() -> Vec<prereqs::Check> {
    prereqs::checks()
}

#[tauri::command]
async fn fix(id: String, app: AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || prereqs::fix(&app, &id)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn launch(app: AppHandle, shared: State<Arc<Shared>>) -> Result<(), String> {
    if *shared.busy.lock().unwrap() {
        return Err("Already running.".into());
    }
    let shared = shared.inner().clone();
    std::thread::spawn(move || launch::run(app, shared));
    Ok(())
}

#[tauri::command]
fn stop(shared: State<Arc<Shared>>) {
    launch::stop(&shared);
}

#[tauri::command]
fn preload_again(shared: State<Arc<Shared>>) -> Result<View, String> {
    let mut cfg = Config::load();
    cfg.preloaded = None;
    cfg.pipelines_warmed = None;
    cfg.save()?;
    Ok(view(&shared))
}

/// Puts back the Foxhound copy kept from before the last install. The previous engine
/// (`<install>/engine`) was never touched, so this is only needed when a Foxhound update itself
/// was the problem.
#[tauri::command]
fn engine_rollback(shared: State<Arc<Shared>>) -> Result<View, String> {
    if *shared.busy.lock().unwrap() {
        return Err("Wait for the game to close first.".into());
    }
    let mut cfg = Config::load();
    let restored = foxhound::restore_previous(&cfg.install_dir)?;
    if restored.is_none() {
        return Err("No previous Foxhound engine to restore.".into());
    }
    cfg.preloaded = None;
    cfg.pipelines_warmed = None;
    cfg.engine_last = None;
    cfg.engine_fallback = None;
    cfg.save()?;
    Ok(view(&shared))
}

#[tauri::command]
async fn check_update() -> Option<update::Update> {
    tauri::async_runtime::spawn_blocking(update::check).await.ok().flatten()
}

#[tauri::command]
async fn install_update(app: AppHandle, shared: State<'_, Arc<Shared>>) -> Result<(), String> {
    {
        // Taken for the whole update: no game start and no second update while the exe is swapped.
        let mut busy = shared.busy.lock().unwrap();
        if *busy {
            return Err("Close the game, or wait for what is running, before updating.".into());
        }
        *busy = true;
    }
    let handle = app.clone();
    let done = tauri::async_runtime::spawn_blocking(move || update::install(&handle)).await.map_err(|e| e.to_string());
    let exe = match done.and_then(|r| r) {
        Ok(exe) => exe,
        Err(e) => {
            *shared.busy.lock().unwrap() = false;
            return Err(e);
        }
    };
    std::process::Command::new(&exe).spawn().map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

#[tauri::command]
fn open_folder(which: String) -> Result<(), String> {
    let cfg = Config::load();
    let path = match which.as_str() {
        "logs" => cfg.logs_dir(),
        "build" => cfg.game_dir.clone().ok_or("No build added yet")?,
        "engine" => engine::dir(&cfg.install_dir),
        "foxhound" => foxhound::dir(&cfg.install_dir),
        "backups" => foxhound::backups_dir(&cfg.install_dir),
        _ => cfg.install_dir.clone(),
    };
    std::fs::create_dir_all(&path).ok();
    tauri_plugin_opener::open_path(&path, None::<&str>).map_err(|e| e.to_string())
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            app.manage(Arc::new(Shared::default()));
            std::thread::spawn(|| {
                update::clean_up();
                specs();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            state,
            set_game_dir,
            set_install_dir,
            save_options,
            preset,
            recommended,
            system_report,
            prerequisites,
            fix,
            launch,
            stop,
            preload_again,
            engine_rollback,
            open_folder,
            check_update,
            install_update
        ])
        .run(tauri::generate_context!())
        .expect("error while running Leila");
}
