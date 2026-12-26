//! Configuration persistence for TIF to AVI Converter.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

const VALID_CODECS: [&str; 5] = ["AUTO", "MJPG", "DIVX", "IYUV", "XVID"];
const VALID_MP4_MODES: [&str; 3] = ["visual_lossless", "math_lossless", "remux_copy"];
const VALID_MP4_PRESETS: [&str; 3] = ["fast", "medium", "slow"];

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AppConfig {
    pub input_folder: String,
    pub output_folder: String,
    pub batch_root: String,
    pub batch_output_dir: String,
    pub fps: f64,
    pub codec: String,
    pub resize_to_first: bool,
    pub verify_output: bool,
    pub dark_mode: bool,
    pub ffmpeg_path: String,
    pub auto_export_mp4: bool,
    pub mp4_mode: String,
    pub mp4_preset: String,
    pub mp4_faststart: bool,
    pub mp4_keep_audio: bool,
    pub mp4_keep_source_avi: bool,
    pub mp4_output_dir: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            input_folder: String::new(),
            output_folder: String::new(),
            batch_root: String::new(),
            batch_output_dir: String::new(),
            fps: 30.0,
            codec: "AUTO".to_string(),
            resize_to_first: true,
            verify_output: true,
            dark_mode: false,
            ffmpeg_path: String::new(),
            auto_export_mp4: false,
            mp4_mode: "visual_lossless".to_string(),
            mp4_preset: "medium".to_string(),
            mp4_faststart: true,
            mp4_keep_audio: true,
            mp4_keep_source_avi: true,
            mp4_output_dir: String::new(),
        }
    }
}

/// Return the platform-appropriate configuration file path.
pub fn get_config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let trimmed = appdata.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed)
                .join("TifToAviConverter")
                .join("config.json");
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".tif_to_avi_converter").join("config.json")
}

fn coerce_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        _ => default,
    }
}

fn coerce_fps(value: Option<&Value>, default: f64) -> f64 {
    let parsed = match value {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match parsed {
        Some(v) if v.is_finite() && v > 0.0 => v,
        _ => default,
    }
}

fn coerce_string(value: Option<&Value>, default: &str) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => default.to_string(),
        Some(other) => other.to_string(),
    }
}

/// Load persisted configuration, falling back to defaults on errors.
pub fn load_config(config_path: Option<&Path>) -> AppConfig {
    let default_path = get_config_path();
    let path = config_path.unwrap_or(&default_path);
    if !path.is_file() {
        return AppConfig::default();
    }

    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(_) => return AppConfig::default(),
    };
    let parsed: Result<Value, _> = serde_json::from_str(&text);
    let raw = match parsed {
        Ok(v) if v.is_object() => v,
        _ => return AppConfig::default(),
    };

    let defaults = AppConfig::default();
    let codec = raw
        .get("codec")
        .map(|v| match v {
            Value::String(s) => s.trim().to_uppercase(),
            other => other.to_string().trim().to_uppercase(),
        })
        .filter(|c| VALID_CODECS.contains(&c.as_str()))
        .unwrap_or_else(|| defaults.codec.clone());

    let mp4_mode = raw
        .get("mp4_mode")
        .map(|v| match v {
            Value::String(s) => s.trim().to_lowercase(),
            other => other.to_string().trim().to_lowercase(),
        })
        .filter(|m| VALID_MP4_MODES.contains(&m.as_str()))
        .unwrap_or_else(|| defaults.mp4_mode.clone());

    let mp4_preset = raw
        .get("mp4_preset")
        .map(|v| match v {
            Value::String(s) => s.trim().to_lowercase(),
            other => other.to_string().trim().to_lowercase(),
        })
        .filter(|p| VALID_MP4_PRESETS.contains(&p.as_str()))
        .unwrap_or_else(|| defaults.mp4_preset.clone());

    AppConfig {
        input_folder: coerce_string(raw.get("input_folder"), &defaults.input_folder),
        output_folder: coerce_string(raw.get("output_folder"), &defaults.output_folder),
        batch_root: coerce_string(raw.get("batch_root"), &defaults.batch_root),
        batch_output_dir: coerce_string(
            raw.get("batch_output_dir"),
            &defaults.batch_output_dir,
        ),
        fps: coerce_fps(raw.get("fps"), defaults.fps),
        codec,
        resize_to_first: coerce_bool(raw.get("resize_to_first"), defaults.resize_to_first),
        verify_output: coerce_bool(raw.get("verify_output"), defaults.verify_output),
        dark_mode: coerce_bool(raw.get("dark_mode"), defaults.dark_mode),
        ffmpeg_path: coerce_string(raw.get("ffmpeg_path"), &defaults.ffmpeg_path),
        auto_export_mp4: coerce_bool(raw.get("auto_export_mp4"), defaults.auto_export_mp4),
        mp4_mode,
        mp4_preset,
        mp4_faststart: coerce_bool(raw.get("mp4_faststart"), defaults.mp4_faststart),
        mp4_keep_audio: coerce_bool(raw.get("mp4_keep_audio"), defaults.mp4_keep_audio),
        mp4_keep_source_avi: coerce_bool(
            raw.get("mp4_keep_source_avi"),
            defaults.mp4_keep_source_avi,
        ),
        mp4_output_dir: coerce_string(raw.get("mp4_output_dir"), &defaults.mp4_output_dir),
    }
}

/// Persist configuration to JSON, returning false if writing fails.
pub fn save_config(config: &AppConfig, config_path: Option<&Path>) -> bool {
    let default_path = get_config_path();
    let path = config_path.unwrap_or(&default_path);
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let content = match serde_json::to_string_pretty(config) {
        Ok(c) => c,
        Err(_) => return false,
    };
    fs::write(path, content).is_ok()
}
