mod ffmpeg_download;

use chrono::Local;
use ffmpeg_download::{run_download_ffmpeg, FfmpegDownloadEvent};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tauri::ipc::{Channel, Response};
use tauri::State;
use tif_to_avi_converter::avi::{get_managed_ffmpeg_path, parse_avi, probe_ffmpeg, AviInfo};
use tif_to_avi_converter::config::{get_config_path, load_config, save_config, AppConfig};
use tif_to_avi_converter::converter::{
    convert_avi_to_mp4, convert_tif_to_avi, format_duration, is_codec_mp4_remux_safe,
    is_codec_raw_uncompressed, read_preview_jpeg, scan_batch_root, scan_tif_folder,
    suggest_mp4_path, suggest_output_path, ConversionOptions, ConversionResult, ConvertError,
    FrameItem, Mp4Mode, Mp4Options, Mp4Result, ScanResult,
};

pub struct AppState {
    running: Arc<AtomicBool>,
    cancel_flag: Arc<AtomicBool>,
    ffmpeg_downloading: Arc<AtomicBool>,
    ffmpeg_download_cancel: Arc<AtomicBool>,
}

impl Default for AppState {
    fn default() -> Self {
        Self {
            running: Arc::new(AtomicBool::new(false)),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            ffmpeg_downloading: Arc::new(AtomicBool::new(false)),
            ffmpeg_download_cancel: Arc::new(AtomicBool::new(false)),
        }
    }
}

struct RunningGuard {
    flag: Arc<AtomicBool>,
}

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FfmpegProbeDto {
    pub ok: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DroppedPathsDto {
    pub avi_files: Vec<String>,
    pub directories: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SmartImportDto {
    pub kind: String, // "single" | "batch" | "empty"
    pub folders: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MissingGapDto {
    pub pos: f32,
    pub missing: usize,
    pub prev_index: usize,
    pub next_index: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ScanResultDto {
    pub input_folder: String,
    pub folder_name: String,
    pub prefix: String,
    pub detected_prefixes: Vec<(String, usize)>,
    pub frames: Vec<FrameItem>,
    pub start_index: usize,
    pub end_index: usize,
    pub missing_indices_count: usize,
    pub missing_gaps: Vec<MissingGapDto>,
    pub width: u32,
    pub height: u32,
    pub suggested_output: String,
}

impl ScanResultDto {
    fn from_scan(scan: ScanResult, output_dir: Option<&Path>) -> Self {
        let folder_name = scan
            .input_folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("sequence")
            .to_string();
        let suggested_output = if let Some(dir) = output_dir {
            if !dir.as_os_str().is_empty() {
                dir.join(format!("{folder_name}_output_video.avi"))
                    .to_string_lossy()
                    .to_string()
            } else {
                suggest_output_path(&scan.input_folder)
                    .to_string_lossy()
                    .to_string()
            }
        } else {
            suggest_output_path(&scan.input_folder)
                .to_string_lossy()
                .to_string()
        };
        let missing_gaps = scan
            .missing_gap_details()
            .into_iter()
            .map(|(pos, missing, prev_index, next_index)| MissingGapDto {
                pos,
                missing,
                prev_index,
                next_index,
            })
            .collect();
        Self {
            input_folder: scan.input_folder.to_string_lossy().to_string(),
            folder_name,
            prefix: scan.prefix,
            detected_prefixes: scan.detected_prefixes,
            frames: scan.frames,
            start_index: scan.start_index,
            end_index: scan.end_index,
            missing_indices_count: scan.missing_indices_count,
            missing_gaps,
            width: scan.width,
            height: scan.height,
            suggested_output,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AviInfoDto {
    pub info: AviInfo,
    pub remux_safe: bool,
    pub raw_uncompressed: bool,
    pub suggested_mp4: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TifExportJob {
    pub item_id: String,
    pub name: String,
    pub input_folder: String,
    pub output_video: String,
    pub prefix: String,
    pub fps: f64,
    pub codec: String,
    pub resize_to_first: bool,
    pub verify_output: bool,
    pub also_export_mp4: bool,
    pub mp4_mode: Mp4Mode,
    pub mp4_preset: String,
    pub mp4_faststart: bool,
    pub ffmpeg_path: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Mp4ExportJob {
    pub item_id: String,
    pub name: String,
    pub input_avi: String,
    pub output_mp4: String,
    pub mode: Mp4Mode,
    pub preset: String,
    pub faststart: bool,
    pub keep_audio: bool,
    pub keep_source_avi: bool,
    pub ffmpeg_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum ExportEvent {
    Log {
        time: String,
        level: String,
        message: String,
    },
    ItemStatus {
        item_id: String,
        status: String, // "queued" | "running" | "done" | "failed" | "cancelled"
        progress: f32,
        error: Option<String>,
        tif_result: Option<ConversionResult>,
        mp4_result: Option<Mp4Result>,
    },
    Progress {
        item_id: String,
        job_index: usize,
        total_jobs: usize,
        current: usize,
        total: usize,
        percent: f32,
        label: String,
        eta_text: String,
        elapsed_text: String,
    },
    Finished {
        succeeded: usize,
        failed: usize,
        total_jobs: usize,
        last_video: String,
        last_dir: String,
        detail: String,
    },
    Cancelled {
        message: String,
    },
}

fn now_hms() -> String {
    Local::now().format("%H:%M:%S").to_string()
}

fn format_fps_compact(fps: f64) -> String {
    if (fps.fract()).abs() < 1e-6 {
        format!("{}", fps as i64)
    } else {
        format!("{fps}")
    }
}

fn emit_log(ch: &Channel<ExportEvent>, level: &str, message: impl Into<String>) {
    let _ = ch.send(ExportEvent::Log {
        time: now_hms(),
        level: level.to_string(),
        message: message.into(),
    });
}

#[tauri::command]
fn load_app_config() -> AppConfig {
    load_config(None)
}

#[tauri::command]
fn save_app_config(config: AppConfig) -> bool {
    save_config(&config, None)
}

#[tauri::command]
fn get_config_file_path() -> String {
    get_config_path().to_string_lossy().to_string()
}

#[tauri::command]
fn get_managed_ffmpeg_path_cmd() -> String {
    get_managed_ffmpeg_path().to_string_lossy().to_string()
}

#[tauri::command]
async fn download_ffmpeg_cmd(
    on_event: Channel<FfmpegDownloadEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if state
        .ffmpeg_downloading
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("FFmpeg 正在下载中，请稍候".to_string());
    }
    state.ffmpeg_download_cancel.store(false, Ordering::SeqCst);
    let downloading = Arc::clone(&state.ffmpeg_downloading);
    let cancel_flag = Arc::clone(&state.ffmpeg_download_cancel);

    std::thread::spawn(move || {
        let _guard = RunningGuard { flag: downloading };
        run_download_ffmpeg(&cancel_flag, &on_event);
    });
    Ok(())
}

#[tauri::command]
fn cancel_ffmpeg_download(state: State<'_, AppState>) {
    state.ffmpeg_download_cancel.store(true, Ordering::SeqCst);
}

#[tauri::command]
async fn probe_ffmpeg_cmd(custom_path: Option<String>) -> FfmpegProbeDto {
    let res = tauri::async_runtime::spawn_blocking(move || {
        let arg = custom_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        probe_ffmpeg(arg)
    })
    .await;
    match res {
        Ok(Ok((path, version))) => FfmpegProbeDto {
            ok: true,
            path: Some(path.to_string_lossy().to_string()),
            version: Some(version),
            error: None,
        },
        Ok(Err(err)) => FfmpegProbeDto {
            ok: false,
            path: None,
            version: None,
            error: Some(err),
        },
        Err(err) => FfmpegProbeDto {
            ok: false,
            path: None,
            version: None,
            error: Some(format!("FFmpeg 检测线程异常: {err}")),
        },
    }
}

#[tauri::command]
fn inspect_dropped_paths(paths: Vec<String>) -> DroppedPathsDto {
    let mut avi_files = Vec::new();
    let mut directories = Vec::new();
    for raw in paths {
        let p = PathBuf::from(raw.trim());
        if p.is_file() {
            let is_avi = p
                .extension()
                .and_then(|e| e.to_str())
                .map(|s| s.eq_ignore_ascii_case("avi"))
                .unwrap_or(false);
            if is_avi {
                let s = p.to_string_lossy().to_string();
                if !avi_files.contains(&s) {
                    avi_files.push(s);
                }
            } else if let Some(parent) = p.parent() {
                let s = parent.to_string_lossy().to_string();
                if !directories.contains(&s) {
                    directories.push(s);
                }
            }
        } else if p.is_dir() {
            let s = p.to_string_lossy().to_string();
            if !directories.contains(&s) {
                directories.push(s);
            }
        }
    }
    DroppedPathsDto {
        avi_files,
        directories,
    }
}

#[tauri::command]
async fn import_folder_smart(path: String) -> Result<SmartImportDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(path.trim());
        if !dir.is_dir() {
            return Err(format!("目录不存在: {}", dir.display()));
        }
        let has_direct_tif = fs::read_dir(&dir)
            .ok()
            .map(|entries| {
                entries.flatten().any(|e| {
                    e.file_type().map(|t| t.is_file()).unwrap_or(false) && {
                        let lower = e.file_name().to_string_lossy().to_lowercase();
                        lower.ends_with(".tif") || lower.ends_with(".tiff")
                    }
                })
            })
            .unwrap_or(false);
        if has_direct_tif {
            return Ok(SmartImportDto {
                kind: "single".to_string(),
                folders: vec![dir.to_string_lossy().to_string()],
            });
        }
        let subs = scan_batch_root(&dir, None).map_err(|e| e.to_string())?;
        if subs.is_empty() {
            Ok(SmartImportDto {
                kind: "empty".to_string(),
                folders: Vec::new(),
            })
        } else {
            Ok(SmartImportDto {
                kind: "batch".to_string(),
                folders: subs
                    .into_iter()
                    .map(|b| b.folder_path.to_string_lossy().to_string())
                    .collect(),
            })
        }
    })
    .await
    .map_err(|e| format!("目录扫描线程异常: {e}"))?
}

#[tauri::command]
async fn scan_tif_sequence(
    folder: String,
    prefix: Option<String>,
    output_dir: Option<String>,
) -> Result<ScanResultDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(folder.trim());
        let pref = prefix
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| if s == "__ALL__" { "" } else { s });
        let scan = scan_tif_folder(&p, pref).map_err(|e| e.to_string())?;
        let out_dir = output_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        Ok(ScanResultDto::from_scan(scan, out_dir.as_deref()))
    })
    .await
    .map_err(|e| format!("序列扫描线程异常: {e}"))?
}

#[tauri::command]
async fn get_frame_preview(
    filepath: String,
    max_w: u32,
    max_h: u32,
) -> Result<Response, String> {
    let jpeg = tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(filepath);
        let max_w = max_w.clamp(32, 1920);
        let max_h = max_h.clamp(32, 1440);
        let quality = if max_w <= 160 && max_h <= 160 { 76 } else { 86 };
        read_preview_jpeg(&p, (max_w, max_h), quality)
            .map(|(_, _, bytes)| bytes)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("预览解码线程异常: {e}"))??;
    Ok(Response::new(jpeg))
}

#[tauri::command]
async fn scan_avi_file(
    filepath: String,
    output_dir: Option<String>,
) -> Result<AviInfoDto, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let p = PathBuf::from(filepath.trim());
        let info = parse_avi(&p)?;
        let out_dir = output_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from);
        let suggested_mp4 = suggest_mp4_path(&p, out_dir.as_deref())
            .to_string_lossy()
            .to_string();
        Ok(AviInfoDto {
            remux_safe: is_codec_mp4_remux_safe(&info.codec),
            raw_uncompressed: is_codec_raw_uncompressed(&info.codec),
            suggested_mp4,
            info,
        })
    })
    .await
    .map_err(|e| format!("AVI 解析线程异常: {e}"))?
}

#[tauri::command]
async fn list_avi_in_folder(folder: String) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dir = PathBuf::from(folder.trim());
        if !dir.is_dir() {
            return Err(format!("目录不存在: {}", dir.display()));
        }
        let mut files: Vec<String> = fs::read_dir(&dir)
            .map_err(|e| format!("读取目录失败: {e}"))?
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.eq_ignore_ascii_case("avi"))
                        .unwrap_or(false)
            })
            .map(|p| p.to_string_lossy().to_string())
            .collect();
        files.sort();
        Ok(files)
    })
    .await
    .map_err(|e| format!("AVI 目录扫描异常: {e}"))?
}

#[tauri::command]
async fn start_tif_export(
    jobs: Vec<TifExportJob>,
    on_event: Channel<ExportEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if jobs.is_empty() {
        return Err("没有可导出的 TIF 序列".to_string());
    }
    if state
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("当前已有导出任务正在运行".to_string());
    }
    state.cancel_flag.store(false, Ordering::SeqCst);
    let running = state.running.clone();
    let cancel = state.cancel_flag.clone();

    std::thread::spawn(move || {
        let _guard = RunningGuard { flag: running };
        let start_time = std::time::Instant::now();
        let total_jobs = jobs.len();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut last_video = String::new();
        let mut last_dir = String::new();
        let mut summary_lines = Vec::new();

        for (pos, job) in jobs.into_iter().enumerate() {
            let job_index = pos + 1;
            if cancel.load(Ordering::SeqCst) {
                let _ = on_event.send(ExportEvent::ItemStatus {
                    item_id: job.item_id,
                    status: "cancelled".to_string(),
                    progress: 0.0,
                    error: None,
                    tif_result: None,
                    mp4_result: None,
                });
                let _ = on_event.send(ExportEvent::Cancelled {
                    message: "导出已被用户取消".to_string(),
                });
                return;
            }
            let _ = on_event.send(ExportEvent::ItemStatus {
                item_id: job.item_id.clone(),
                status: "running".to_string(),
                progress: 0.0,
                error: None,
                tif_result: None,
                mp4_result: None,
            });
            emit_log(
                &on_event,
                "INFO",
                format!("=== 开始导出 ({job_index}/{total_jobs}): {} ===", job.name),
            );

            let opts = ConversionOptions {
                input_folder: job.input_folder,
                output_video: job.output_video,
                prefix: job.prefix,
                fps: job.fps,
                codec: job.codec,
                resize_to_first: job.resize_to_first,
                verify_output: job.verify_output,
                also_export_mp4: job.also_export_mp4,
                mp4_mode: job.mp4_mode,
                mp4_preset: job.mp4_preset,
                mp4_faststart: job.mp4_faststart,
                ffmpeg_path: job.ffmpeg_path,
            };

            let ev_log = on_event.clone();
            let ev_prog = on_event.clone();
            let item_id_prog = job.item_id.clone();
            let job_name_prog = job.name.clone();

            let result = convert_tif_to_avi(
                &opts,
                |current, total, filename| {
                    let frac = if total > 0 {
                        (current as f64 / total as f64).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let overall =
                        (((job_index - 1) as f64 + frac) / total_jobs as f64 * 100.0) as f32;
                    let elapsed = start_time.elapsed().as_secs_f64();
                    let eta = if overall > 1.0 {
                        elapsed * (100.0 - overall as f64) / overall as f64
                    } else {
                        0.0
                    };
                    let _ = ev_prog.send(ExportEvent::Progress {
                        item_id: item_id_prog.clone(),
                        job_index,
                        total_jobs,
                        current,
                        total,
                        percent: overall,
                        label: format!("{job_name_prog} / {filename}"),
                        elapsed_text: format_duration(elapsed),
                        eta_text: format_duration(eta),
                    });
                    let _ = ev_prog.send(ExportEvent::ItemStatus {
                        item_id: item_id_prog.clone(),
                        status: "running".to_string(),
                        progress: (frac * 100.0) as f32,
                        error: None,
                        tif_result: None,
                        mp4_result: None,
                    });
                },
                |lvl, msg| emit_log(&ev_log, lvl, msg),
                Some(cancel.clone()),
            );

            match result {
                Ok(res) => {
                    succeeded += 1;
                    last_video = res
                        .output_mp4
                        .clone()
                        .unwrap_or_else(|| res.output_video.clone());
                    last_dir = Path::new(&res.output_video)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    let mp4_note = if let (Some(mp4_p), Some(mp4_sz)) =
                        (&res.output_mp4, res.mp4_size_bytes)
                    {
                        format!(
                            "\n  → MP4: {}（{:.2} MB）",
                            mp4_p,
                            mp4_sz as f64 / (1024.0 * 1024.0)
                        )
                    } else {
                        String::new()
                    };
                    summary_lines.push(format!(
                        "✓ {}: {} 帧（跳过 {}）· {}×{} · {} FPS · {} · {:.2} MB\n  → {}{mp4_note}",
                        job.name,
                        res.added_frames,
                        res.skipped_frames,
                        res.width,
                        res.height,
                        format_fps_compact(res.fps),
                        res.codec_used,
                        res.file_size_bytes as f64 / (1024.0 * 1024.0),
                        res.output_video
                    ));
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "done".to_string(),
                        progress: 100.0,
                        error: None,
                        tif_result: Some(res),
                        mp4_result: None,
                    });
                }
                Err(ConvertError::Cancelled(_)) => {
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "cancelled".to_string(),
                        progress: 0.0,
                        error: None,
                        tif_result: None,
                        mp4_result: None,
                    });
                    let _ = on_event.send(ExportEvent::Cancelled {
                        message: "导出已被用户取消".to_string(),
                    });
                    return;
                }
                Err(err) => {
                    failed += 1;
                    let msg = err.to_string();
                    summary_lines.push(format!("✗ {}: 失败 - {msg}", job.name));
                    emit_log(&on_event, "ERROR", format!("[{}] 导出失败: {msg}", job.name));
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "failed".to_string(),
                        progress: 0.0,
                        error: Some(msg),
                        tif_result: None,
                        mp4_result: None,
                    });
                }
            }
        }

        let _ = on_event.send(ExportEvent::Finished {
            succeeded,
            failed,
            total_jobs,
            last_video,
            last_dir,
            detail: summary_lines.join("\n\n"),
        });
    });

    Ok(())
}

#[tauri::command]
async fn start_mp4_export(
    jobs: Vec<Mp4ExportJob>,
    on_event: Channel<ExportEvent>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    if jobs.is_empty() {
        return Err("没有可转换的 AVI 文件".to_string());
    }
    if state
        .running
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err("当前已有导出任务正在运行".to_string());
    }
    state.cancel_flag.store(false, Ordering::SeqCst);
    let running = state.running.clone();
    let cancel = state.cancel_flag.clone();

    std::thread::spawn(move || {
        let _guard = RunningGuard { flag: running };
        let start_time = std::time::Instant::now();
        let total_jobs = jobs.len();
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut last_video = String::new();
        let mut last_dir = String::new();
        let mut summary_lines = Vec::new();

        for (pos, job) in jobs.into_iter().enumerate() {
            let job_index = pos + 1;
            if cancel.load(Ordering::SeqCst) {
                let _ = on_event.send(ExportEvent::ItemStatus {
                    item_id: job.item_id,
                    status: "cancelled".to_string(),
                    progress: 0.0,
                    error: None,
                    tif_result: None,
                    mp4_result: None,
                });
                let _ = on_event.send(ExportEvent::Cancelled {
                    message: "MP4 转换已被用户取消".to_string(),
                });
                return;
            }
            let _ = on_event.send(ExportEvent::ItemStatus {
                item_id: job.item_id.clone(),
                status: "running".to_string(),
                progress: 0.0,
                error: None,
                tif_result: None,
                mp4_result: None,
            });
            emit_log(
                &on_event,
                "INFO",
                format!("=== 开始转 MP4 ({job_index}/{total_jobs}): {} ===", job.name),
            );

            let opts = Mp4Options {
                input_avi: job.input_avi,
                output_mp4: job.output_mp4,
                mode: job.mode,
                preset: job.preset,
                faststart: job.faststart,
                keep_audio: job.keep_audio,
                keep_source_avi: job.keep_source_avi,
                ffmpeg_path: job.ffmpeg_path,
            };

            let ev_log = on_event.clone();
            let ev_prog = on_event.clone();
            let item_id_prog = job.item_id.clone();
            let job_name_prog = job.name.clone();

            let result = convert_avi_to_mp4(
                &opts,
                |current, total, filename| {
                    let frac = if total > 0 {
                        (current as f64 / total as f64).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let overall =
                        (((job_index - 1) as f64 + frac) / total_jobs as f64 * 100.0) as f32;
                    let elapsed = start_time.elapsed().as_secs_f64();
                    let eta = if overall > 1.0 {
                        elapsed * (100.0 - overall as f64) / overall as f64
                    } else {
                        0.0
                    };
                    let _ = ev_prog.send(ExportEvent::Progress {
                        item_id: item_id_prog.clone(),
                        job_index,
                        total_jobs,
                        current,
                        total,
                        percent: overall,
                        label: format!("{job_name_prog} / {filename}"),
                        elapsed_text: format_duration(elapsed),
                        eta_text: format_duration(eta),
                    });
                    let _ = ev_prog.send(ExportEvent::ItemStatus {
                        item_id: item_id_prog.clone(),
                        status: "running".to_string(),
                        progress: (frac * 100.0) as f32,
                        error: None,
                        tif_result: None,
                        mp4_result: None,
                    });
                },
                |lvl, msg| emit_log(&ev_log, lvl, msg),
                Some(cancel.clone()),
            );

            match result {
                Ok(res) => {
                    succeeded += 1;
                    last_video = res.output_mp4.clone();
                    last_dir = Path::new(&res.output_mp4)
                        .parent()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default();
                    summary_lines.push(format!(
                        "✓ {}: {} · {:.2} MB → {:.2} MB\n  → {}",
                        job.name,
                        res.mode.short_name(),
                        res.source_size_bytes as f64 / (1024.0 * 1024.0),
                        res.output_size_bytes as f64 / (1024.0 * 1024.0),
                        res.output_mp4
                    ));
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "done".to_string(),
                        progress: 100.0,
                        error: None,
                        tif_result: None,
                        mp4_result: Some(res),
                    });
                }
                Err(ConvertError::Cancelled(_)) => {
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "cancelled".to_string(),
                        progress: 0.0,
                        error: None,
                        tif_result: None,
                        mp4_result: None,
                    });
                    let _ = on_event.send(ExportEvent::Cancelled {
                        message: "MP4 转换已被用户取消".to_string(),
                    });
                    return;
                }
                Err(err) => {
                    failed += 1;
                    let msg = err.to_string();
                    summary_lines.push(format!("✗ {}: 失败 - {msg}", job.name));
                    emit_log(
                        &on_event,
                        "ERROR",
                        format!("[{}] MP4 转换失败: {msg}", job.name),
                    );
                    let _ = on_event.send(ExportEvent::ItemStatus {
                        item_id: job.item_id,
                        status: "failed".to_string(),
                        progress: 0.0,
                        error: Some(msg),
                        tif_result: None,
                        mp4_result: None,
                    });
                }
            }
        }

        let _ = on_event.send(ExportEvent::Finished {
            succeeded,
            failed,
            total_jobs,
            last_video,
            last_dir,
            detail: summary_lines.join("\n\n"),
        });
    });

    Ok(())
}

#[tauri::command]
fn cancel_export(state: State<'_, AppState>) {
    state.cancel_flag.store(true, Ordering::SeqCst);
}

#[tauri::command]
fn open_in_explorer(target: String) -> Result<(), String> {
    let trimmed = target.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let path = Path::new(trimmed);
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    #[cfg(target_os = "windows")]
    {
        if abs.is_file() {
            std::process::Command::new("explorer")
                .arg(format!("/select,{}", abs.display()))
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            let dir = if abs.is_dir() {
                abs
            } else {
                abs.parent().map(|p| p.to_path_buf()).unwrap_or(abs)
            };
            if dir.is_dir() {
                std::process::Command::new("explorer")
                    .arg(dir)
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if abs.is_file() {
            std::process::Command::new("open")
                .arg("-R")
                .arg(&abs)
                .spawn()
                .map_err(|e| e.to_string())?;
        } else {
            let dir = if abs.is_dir() {
                abs
            } else {
                abs.parent().map(|p| p.to_path_buf()).unwrap_or(abs)
            };
            if dir.is_dir() {
                std::process::Command::new("open")
                    .arg(dir)
                    .spawn()
                    .map_err(|e| e.to_string())?;
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let dir = if abs.is_dir() {
            abs
        } else {
            abs.parent().map(|p| p.to_path_buf()).unwrap_or(abs)
        };
        if dir.is_dir() {
            std::process::Command::new("xdg-open")
                .arg(dir)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
fn play_video(path: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_file() {
        return Err("输出视频文件不存在。".to_string());
    }
    let abs = if p.is_absolute() {
        p.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(p)
    };
    #[cfg(target_os = "windows")]
    std::process::Command::new("cmd")
        .args(["/C", "start", "", &abs.to_string_lossy()])
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    std::process::Command::new("open")
        .arg(&abs)
        .spawn()
        .map_err(|e| e.to_string())?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open")
        .arg(&abs)
        .spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn export_log_file(path: String, content: String) -> Result<(), String> {
    fs::write(path, content).map_err(|e| format!("无法写入日志文件: {e}"))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            load_app_config,
            save_app_config,
            get_config_file_path,
            get_managed_ffmpeg_path_cmd,
            download_ffmpeg_cmd,
            cancel_ffmpeg_download,
            probe_ffmpeg_cmd,
            inspect_dropped_paths,
            import_folder_smart,
            scan_tif_sequence,
            get_frame_preview,
            scan_avi_file,
            list_avi_in_folder,
            start_tif_export,
            start_mp4_export,
            cancel_export,
            open_in_explorer,
            play_video,
            export_log_file,
        ])
        .run(tauri::generate_context!())
        .expect("启动 Tauri v2 应用失败");
}
