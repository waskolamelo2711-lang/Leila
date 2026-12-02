use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Graphics {
    pub detail_distance: f32,
    pub grass: f32,
    pub small_objects: f32,
    pub decorations: u32,
    pub texture_sharpness: f32,
    pub fog: String,
    pub long_shadows: bool,
    pub particle_shadows: bool,
    pub tinted_shadows: bool,
    pub ambient_occlusion: u32,
    pub water_reflections: String,
    pub screen_reflections: bool,
    pub motion_blur: bool,
    pub motion_blur_strength: f32,
    pub sharpen: bool,
    pub sharpen_strength: f32,
    pub fsr_sharpness: f32,
    pub tree_tessellation: bool,
    pub damage_models: bool,
    pub gamma: u32,
}

impl Graphics {
    pub fn preset(name: &str) -> Graphics {
        let base = Graphics {
            detail_distance: 0.7,
            grass: 0.45,
            small_objects: 1.5,
            decorations: 1,
            texture_sharpness: -0.5,
            fog: "standard".into(),
            long_shadows: false,
            particle_shadows: false,
            tinted_shadows: false,
            ambient_occlusion: 2,
            water_reflections: "medium".into(),
            screen_reflections: false,
            motion_blur: false,
            motion_blur_strength: 1.0,
            sharpen: true,
            sharpen_strength: 1.0,
            fsr_sharpness: 0.2,
            tree_tessellation: false,
            damage_models: true,
            gamma: 15,
        };
        match name {
            "low" => Graphics {
                detail_distance: 0.5,
                grass: 0.2,
                small_objects: 2.0,
                decorations: 2,
                texture_sharpness: 0.0,
                ambient_occlusion: 1,
                water_reflections: "low".into(),
                sharpen: false,
                ..base
            },
            "high" => Graphics {
                detail_distance: 1.0,
                grass: 0.8,
                small_objects: 1.0,
                decorations: 1,
                texture_sharpness: -1.5,
                fog: "high".into(),
                long_shadows: true,
                particle_shadows: true,
                ambient_occlusion: 2,
                water_reflections: "medium".into(),
                screen_reflections: true,
                ..base
            },
            _ => base,
        }
    }
}

impl Default for Graphics {
    fn default() -> Self {
        Graphics::preset("medium")
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub preset: String,
    pub console: String,
    pub resolution: String,
    pub dlss: String,
    pub frame_gen: String,
    pub frame_gen_x: u32,
    pub fps_cap: u32,
    pub water_light: bool,
    pub ambient: f32,
    pub watchdog_off: bool,
    /// Leila's mod menu in the game (F4). Off: nothing of it is in the game.
    pub mod_menu: bool,
    /// The game's own ray-traced light (rooms, shadows) in place of the engine's estimate of it.
    /// Much slower, and it holds about 3 GB more memory: off unless picked.
    pub ray_tracing: bool,
    /// The game's window borderless over the whole screen.
    pub fullscreen: bool,
    /// Play with mouse and keyboard (the mouse is held in the window for looking around); the keys
    /// are in `bindings.ini` in the install folder, changed in the game with F1, Key bindings.
    pub mouse_keyboard: bool,
    /// The US English keyboard layout while the game has the focus, where Windows has it.
    pub english_keyboard: bool,
    /// Which engine starts the game: `foxhound` (the default) or `victory` (the previous engine,
    /// kept installed so a failed Foxhound start can fall back to it).
    pub engine: String,
    pub graphics: Graphics,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            preset: "medium".into(),
            console: "series-s".into(),
            resolution: "1440".into(),
            dlss: "quality".into(),
            frame_gen: "off".into(),
            frame_gen_x: 2,
            fps_cap: 0,
            water_light: true,
            ambient: 0.8,
            watchdog_off: true,
            mod_menu: true,
            ray_tracing: false,
            fullscreen: true,
            mouse_keyboard: true,
            english_keyboard: true,
            engine: "foxhound".into(),
            graphics: Graphics::default(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    pub game_dir: Option<PathBuf>,
    pub install_dir: PathBuf,
    pub options: Options,
    pub preloaded: Option<String>,
    /// What Foxhound's pipeline warm-up last settled: `foxhound-warm:<translator>` once `victory
    /// warm` made the pipelines the book held. Kept apart from `preloaded`, which marks the shader
    /// translation: a run keeps writing pipelines down, so a translated cache says nothing about
    /// them. Cleared as a run starts, since that run adds to the book.
    pub pipelines_warmed: Option<String>,
    /// The engine that started the game last time (`foxhound` or `victory`), for the launcher to
    /// show. Written by the launch itself, not a setting.
    pub engine_last: Option<String>,
    /// Why the previous launch used the older engine instead of Foxhound, if it did.
    pub engine_fallback: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            game_dir: None,
            install_dir: default_install_dir(),
            options: Options::default(),
            preloaded: None,
            pipelines_warmed: None,
            engine_last: None,
            engine_fallback: None,
        }
    }
}

fn default_install_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("Leila")
}

fn config_path() -> PathBuf {
    std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(".")).join("Leila").join("config.json")
}

impl Config {
    pub fn load() -> Config {
        std::fs::read_to_string(config_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())
    }

    pub fn data_dir(&self) -> PathBuf {
        self.install_dir.join("data")
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.install_dir.join("cache")
    }

    pub fn home_dir(&self) -> PathBuf {
        self.install_dir.join("home")
    }

    pub fn logs_dir(&self) -> PathBuf {
        self.install_dir.join("logs")
    }

    pub fn nvidia_dir(&self) -> PathBuf {
        self.install_dir.join("nvidia")
    }
}

pub const GAME_EXE: &str = "game_scarlett_master.exe";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_old_config_without_an_engine_gets_foxhound() {
        let old = r#"{"gameDir":null,"installDir":"C:\\Leila","options":{},"preloaded":null}"#;
        let cfg: Config = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.options.engine, "foxhound");
        assert_eq!(cfg.engine_last, None);
        assert_eq!(cfg.engine_fallback, None);
    }

    #[test]
    fn an_old_config_has_no_pipeline_warm_mark() {
        let old = r#"{"gameDir":null,"installDir":"C:\\Leila","options":{},"preloaded":"translated"}"#;
        let cfg: Config = serde_json::from_str(old).unwrap();
        assert_eq!(cfg.preloaded.as_deref(), Some("translated"));
        assert_eq!(cfg.pipelines_warmed, None);
    }

    #[test]
    fn the_shader_mark_and_the_pipeline_mark_are_kept_apart() {
        let mut cfg = Config::default();
        cfg.preloaded = Some("foxhound:translator".into());
        let back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.preloaded.as_deref(), Some("foxhound:translator"));
        assert_eq!(back.pipelines_warmed, None);
        let mut cfg = back;
        cfg.pipelines_warmed = Some("foxhound-warm:translator".into());
        let back: Config = serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
        assert_eq!(back.preloaded.as_deref(), Some("foxhound:translator"));
        assert_eq!(back.pipelines_warmed.as_deref(), Some("foxhound-warm:translator"));
    }

    #[test]
    fn a_chosen_engine_survives_a_save() {
        let mut cfg = Config::default();
        cfg.options.engine = "victory".into();
        let text = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&text).unwrap();
        assert_eq!(back.options.engine, "victory");
    }

    #[test]
    fn the_install_paths_are_unchanged() {
        let cfg = Config::default();
        assert_eq!(cfg.data_dir(), cfg.install_dir.join("data"));
        assert_eq!(cfg.cache_dir(), cfg.install_dir.join("cache"));
        assert_eq!(cfg.logs_dir(), cfg.install_dir.join("logs"));
        assert_eq!(cfg.nvidia_dir(), cfg.install_dir.join("nvidia"));
    }
}
