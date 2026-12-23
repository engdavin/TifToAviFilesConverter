//! egui desktop GUI for TIF to AVI Converter.

use crate::config::{load_config, save_config, AppConfig};
use crate::converter::{
    convert_tif_to_avi, format_duration, read_preview_rgba, scan_batch_root, scan_tif_folder,
    suggest_output_path, BatchFolderInfo, ConversionOptions, ConversionResult, ConvertError,
    ScanResult,
};
use chrono::Local;
use eframe::egui;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ALL_PREFIX_LABEL: &str = "全部 .tif/.tiff 文件（不限前缀）";
const AUTO_CODEC_LABEL: &str = "自动 (MJPG → DIVX → IYUV → XVID)";

const COLOR_BG: egui::Color32 = egui::Color32::from_rgb(0xEE, 0xF3, 0xF8);
const COLOR_TITLE: egui::Color32 = egui::Color32::from_rgb(0x12, 0x2A, 0x4C);
const COLOR_SUB: egui::Color32 = egui::Color32::from_rgb(0x4A, 0x60, 0x7A);
const COLOR_SECTION: egui::Color32 = egui::Color32::from_rgb(0x1B, 0x3B, 0x6F);
const COLOR_STAT_KEY: egui::Color32 = egui::Color32::from_rgb(0x5A, 0x6C, 0x80);
const COLOR_STAT_VAL: egui::Color32 = egui::Color32::from_rgb(0x16, 0x2B, 0x4D);
const COLOR_LOG_BG: egui::Color32 = egui::Color32::from_rgb(0xFA, 0xFB, 0xFD);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Single,
    Batch,
}

#[derive(Debug, Clone)]
struct LogEntry {
    time: String,
    level: String,
    message: String,
}

#[derive(Debug, Clone)]
struct BatchItem {
    info: BatchFolderInfo,
    selected: bool,
    status: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DialogKind {
    Info,
    Warn,
    Error,
    ConfirmExit,
}

#[derive(Debug, Clone)]
struct Dialog {
    kind: DialogKind,
    title: String,
    message: String,
}

enum WorkerMsg {
    Log {
        level: String,
        message: String,
    },
    Progress {
        current: usize,
        total: usize,
        filename: String,
    },
    BatchProgress {
        job_index: usize,
        total_jobs: usize,
        current: usize,
        total: usize,
        label: String,
    },
    BatchItemStatus {
        index: usize,
        status: String,
    },
    SingleDone(ConversionResult),
    BatchDone {
        succeeded: usize,
        failed: usize,
        total_jobs: usize,
    },
    Cancelled(String),
    Error(String),
}

pub struct TifToAviApp {
    config: AppConfig,
    tab: Tab,

    // Single folder fields
    input_folder: String,
    prefix: String,
    output_video: String,
    fps_text: String,
    codec: String,
    resize_to_first: bool,
    verify_output: bool,
    current_scan: Option<ScanResult>,
    detected_prefixes: Vec<String>,
    preview_texture: Option<egui::TextureHandle>,
    preview_error: Option<String>,
    stat_count: String,
    stat_range: String,
    stat_missing: String,
    stat_resolution: String,
    stat_duration: String,

    // Batch fields
    batch_root: String,
    batch_output_dir: String,
    batch_fps_text: String,
    batch_codec: String,
    batch_resize: bool,
    batch_verify: bool,
    batch_items: Vec<BatchItem>,

    // Progress / log
    progress: f32,
    progress_text: String,
    log_entries: Vec<LogEntry>,

    // Worker state
    running: bool,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerMsg>>,
    worker: Option<JoinHandle<()>>,
    job_start: Option<Instant>,

    last_output_video: String,
    last_batch_output_dir: String,

    dialog: Option<Dialog>,
    allow_close: bool,
}

fn format_fps_value(fps: f64) -> String {
    if fps.fract() == 0.0 {
        format!("{}", fps as i64)
    } else {
        format!("{fps}")
    }
}

fn format_fps_display(fps: f64) -> String {
    if fps.fract() == 0.0 {
        format!("{}", fps as i64)
    } else {
        format!("{fps}")
    }
}

fn codec_to_label(codec: &str) -> String {
    if codec.eq_ignore_ascii_case("AUTO") {
        AUTO_CODEC_LABEL.to_string()
    } else {
        codec.to_uppercase()
    }
}

fn label_to_codec(label: &str) -> String {
    if label == AUTO_CODEC_LABEL {
        "AUTO".to_string()
    } else if label.is_empty() {
        "AUTO".to_string()
    } else {
        label.trim().to_uppercase()
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let candidates = [
        // Windows
        "C:\\Windows\\Fonts\\msyh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttf",
        "C:\\Windows\\Fonts\\simhei.ttf",
        "C:\\Windows\\Fonts\\simsun.ttc",
        // macOS
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        "/Library/Fonts/Arial Unicode.ttf",
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        // Linux
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
        "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];

    let mut chosen: Option<Vec<u8>> = None;
    for path in candidates {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                chosen = Some(bytes);
                break;
            }
        }
    }

    if let Some(bytes) = chosen {
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("cjk".to_owned(), egui::FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "cjk".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("cjk".to_owned());
        ctx.set_fonts(fonts);
    }
}

fn configure_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = egui::Color32::from_rgb(0xF5, 0xF7, 0xFA);
    visuals.window_fill = egui::Color32::from_rgb(0xFF, 0xFF, 0xFF);
    visuals.extreme_bg_color = egui::Color32::from_rgb(0xFF, 0xFF, 0xFF);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    ctx.set_style(style);
}

impl TifToAviApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);
        configure_style(&cc.egui_ctx);

        let config = load_config(None);
        let app = Self {
            input_folder: config.input_folder.clone(),
            prefix: String::new(),
            output_video: String::new(),
            fps_text: format_fps_value(config.fps),
            codec: config.codec.clone(),
            resize_to_first: config.resize_to_first,
            verify_output: config.verify_output,
            current_scan: None,
            detected_prefixes: Vec::new(),
            preview_texture: None,
            preview_error: None,
            stat_count: "-".to_string(),
            stat_range: "-".to_string(),
            stat_missing: "-".to_string(),
            stat_resolution: "-".to_string(),
            stat_duration: "-".to_string(),
            batch_root: config.batch_root.clone(),
            batch_output_dir: config.batch_output_dir.clone(),
            batch_fps_text: format_fps_value(config.fps),
            batch_codec: config.codec.clone(),
            batch_resize: config.resize_to_first,
            batch_verify: config.verify_output,
            batch_items: Vec::new(),
            progress: 0.0,
            progress_text: "就绪：请选择包含 .tif 图像序列的文件夹".to_string(),
            log_entries: Vec::new(),
            running: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            worker: None,
            job_start: None,
            last_output_video: String::new(),
            last_batch_output_dir: String::new(),
            dialog: None,
            allow_close: false,
            tab: Tab::Single,
            config,
        };

        let mut app = app;
        app.load_initial_state(&cc.egui_ctx);
        app
    }

    fn load_initial_state(&mut self, ctx: &egui::Context) {
        if !self.config.input_folder.is_empty() && Path::new(&self.config.input_folder).is_dir() {
            self.scan_single_folder(ctx, false, true);
        }
        if !self.config.batch_root.is_empty() && Path::new(&self.config.batch_root).is_dir() {
            self.scan_batch_folders(false);
        }
    }

    fn effective_prefix(&self) -> String {
        let raw = self.prefix.trim();
        if raw.is_empty() || raw == ALL_PREFIX_LABEL {
            String::new()
        } else {
            raw.to_string()
        }
    }

    fn effective_codec(&self) -> String {
        let c = self.codec.trim().to_uppercase();
        match c.as_str() {
            "AUTO" | "MJPG" | "DIVX" | "IYUV" | "XVID" => c,
            _ => "AUTO".to_string(),
        }
    }

    fn append_log(&mut self, level: &str, message: &str) {
        let tag = match level {
            "INFO" | "WARN" | "ERROR" | "SUCCESS" => level,
            _ => "INFO",
        };
        self.log_entries.push(LogEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            level: tag.to_string(),
            message: message.to_string(),
        });
    }

    fn show_info(&mut self, title: &str, message: &str) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Info,
            title: title.to_string(),
            message: message.to_string(),
        });
    }

    fn show_warn(&mut self, title: &str, message: &str) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Warn,
            title: title.to_string(),
            message: message.to_string(),
        });
    }

    fn show_error(&mut self, title: &str, message: &str) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Error,
            title: title.to_string(),
            message: message.to_string(),
        });
    }

    fn parse_fps(raw: &str) -> Result<f64, String> {
        let fps = raw
            .trim()
            .parse::<f64>()
            .map_err(|_| "帧率 (FPS) 必须是有效数字，例如 30。".to_string())?;
        if !fps.is_finite() || fps <= 0.0 || fps > 1000.0 {
            return Err("帧率 (FPS) 必须在 (0, 1000] 范围内。".to_string());
        }
        Ok(fps)
    }

    fn refresh_duration_estimate(&mut self) {
        let scan = match &self.current_scan {
            Some(s) => s,
            None => return,
        };
        let count = scan.frames.len();
        match Self::parse_fps(&self.fps_text) {
            Ok(fps) => {
                let seconds = count as f64 / fps;
                self.stat_duration = format!("{seconds:.2} 秒");
            }
            Err(_) => {
                self.stat_duration = "FPS 无效".to_string();
            }
        }
    }

    fn clear_scan_summary(&mut self) {
        self.stat_count = "-".to_string();
        self.stat_range = "-".to_string();
        self.stat_missing = "-".to_string();
        self.stat_resolution = "-".to_string();
        self.stat_duration = "-".to_string();
        self.preview_texture = None;
        self.preview_error = Some("无法加载预览".to_string());
    }

    fn scan_single_folder(&mut self, ctx: &egui::Context, force_auto_prefix: bool, silent: bool) {
        let folder = self.input_folder.trim().to_string();
        if folder.is_empty() || !Path::new(&folder).is_dir() {
            if !silent {
                self.show_warn("路径无效", "请先选择有效的输入文件夹。");
            }
            return;
        }

        if self.output_video.trim().is_empty() {
            self.output_video = suggest_output_path(Path::new(&folder))
                .to_string_lossy()
                .to_string();
        }

        let raw_prefix = self.prefix.trim().to_string();
        let prefix_arg: Option<String> = if force_auto_prefix {
            None
        } else if raw_prefix.is_empty() {
            None
        } else if raw_prefix == ALL_PREFIX_LABEL {
            Some(String::new())
        } else {
            Some(raw_prefix)
        };

        let scan = match scan_tif_folder(Path::new(&folder), prefix_arg.as_deref()) {
            Ok(s) => s,
            Err(exc) => {
                self.current_scan = None;
                self.clear_scan_summary();
                if !silent {
                    self.append_log("ERROR", &format!("扫描失败: {exc}"));
                    self.show_error("扫描失败", &exc.to_string());
                }
                return;
            }
        };

        self.detected_prefixes = scan
            .detected_prefixes
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        if force_auto_prefix || self.prefix.trim().is_empty() {
            self.prefix = if scan.prefix.is_empty() {
                ALL_PREFIX_LABEL.to_string()
            } else {
                scan.prefix.clone()
            };
        }

        self.stat_count = format!("{} 帧", scan.frames.len());
        self.stat_range = format!("{} ~ {}", scan.start_index, scan.end_index);
        self.stat_missing = if scan.missing_indices_count > 0 {
            format!("{} 个", scan.missing_indices_count)
        } else {
            "无".to_string()
        };
        self.stat_resolution = format!("{} × {}", scan.width, scan.height);

        // Preview first frame
        match read_preview_rgba(&scan.frames[0].filepath, (340, 185)) {
            Ok((w, h, rgba)) => {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [w as usize, h as usize],
                    &rgba,
                );
                self.preview_texture = Some(ctx.load_texture(
                    "first_frame_preview",
                    image,
                    egui::TextureOptions::LINEAR,
                ));
                self.preview_error = None;
            }
            Err(exc) => {
                self.preview_texture = None;
                self.preview_error = Some(format!("首帧预览加载失败:\n{exc}"));
            }
        }

        self.current_scan = Some(scan.clone());
        self.refresh_duration_estimate();

        if !silent {
            let display_prefix = if scan.prefix.is_empty() {
                "全部".to_string()
            } else {
                scan.prefix.clone()
            };
            self.append_log(
                "INFO",
                &format!(
                    "扫描完成: {} 帧 | 前缀: '{}' | 尺寸: {}x{}",
                    scan.frames.len(),
                    display_prefix,
                    scan.width,
                    scan.height
                ),
            );
        }
    }

    fn browse_input_folder(&mut self, ctx: &egui::Context) {
        let mut dialog = rfd::FileDialog::new().set_title("选择 TIF 图像序列文件夹");
        let initial = self.input_folder.trim();
        if !initial.is_empty() && Path::new(initial).is_dir() {
            dialog = dialog.set_directory(initial);
        }
        if let Some(chosen) = dialog.pick_folder() {
            self.input_folder = chosen.to_string_lossy().to_string();
            let folder_name = chosen
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("sequence")
                .to_string();
            let suggested = if !self.config.output_folder.is_empty()
                && Path::new(&self.config.output_folder).is_dir()
            {
                Path::new(&self.config.output_folder)
                    .join(format!("{folder_name}_output_video.avi"))
                    .to_string_lossy()
                    .to_string()
            } else {
                suggest_output_path(&chosen).to_string_lossy().to_string()
            };
            self.output_video = suggested;
            // Reset prefix so auto-detection runs.
            self.prefix = String::new();
            self.scan_single_folder(ctx, true, false);
        }
    }

    fn browse_output_video(&mut self) {
        let current = self.output_video.trim().to_string();
        let mut dialog = rfd::FileDialog::new()
            .set_title("保存 AVI 视频文件")
            .add_filter("AVI 视频文件", &["avi"])
            .add_filter("所有文件", &["*"]);
        let initial_dir = if !current.is_empty() {
            Path::new(&current).parent().map(|p| p.to_path_buf())
        } else {
            None
        };
        let initial_dir = match initial_dir {
            Some(p) if p.is_dir() => Some(p),
            _ => {
                let in_dir = Path::new(self.input_folder.trim());
                if in_dir.is_dir() {
                    in_dir.parent().map(|p| p.to_path_buf())
                } else {
                    None
                }
            }
        };
        if let Some(dir) = initial_dir {
            dialog = dialog.set_directory(dir);
        }
        let initial_file = if current.is_empty() {
            "output_video.avi".to_string()
        } else {
            Path::new(&current)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("output_video.avi")
                .to_string()
        };
        dialog = dialog.set_file_name(initial_file);
        if let Some(chosen) = dialog.save_file() {
            self.output_video = chosen.to_string_lossy().to_string();
        }
    }

    fn browse_batch_root(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择批量处理根目录");
        let initial = self.batch_root.trim();
        if !initial.is_empty() && Path::new(initial).is_dir() {
            dialog = dialog.set_directory(initial);
        }
        if let Some(chosen) = dialog.pick_folder() {
            self.batch_root = chosen.to_string_lossy().to_string();
            self.scan_batch_folders(false);
        }
    }

    fn browse_batch_output(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择批量输出目录");
        let initial = if !self.batch_output_dir.trim().is_empty() {
            self.batch_output_dir.trim().to_string()
        } else {
            self.batch_root.trim().to_string()
        };
        if !initial.is_empty() && Path::new(&initial).is_dir() {
            dialog = dialog.set_directory(initial);
        }
        if let Some(chosen) = dialog.pick_folder() {
            self.batch_output_dir = chosen.to_string_lossy().to_string();
            if !self.batch_root.trim().is_empty() && Path::new(self.batch_root.trim()).is_dir() {
                self.scan_batch_folders(true);
            }
        }
    }

    fn scan_batch_folders(&mut self, silent: bool) {
        let root_dir = self.batch_root.trim().to_string();
        if root_dir.is_empty() || !Path::new(&root_dir).is_dir() {
            if !silent {
                self.show_warn("路径无效", "请先选择有效的批量根目录。");
            }
            return;
        }
        let out_dir = if self.batch_output_dir.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.batch_output_dir.trim()))
        };

        match scan_batch_root(Path::new(&root_dir), out_dir.as_deref()) {
            Ok(folders) => {
                self.batch_items.clear();
                for info in folders {
                    self.batch_items.push(BatchItem {
                        info,
                        selected: true,
                        status: "待转换".to_string(),
                    });
                }
                if !silent {
                    if !self.batch_items.is_empty() {
                        self.append_log(
                            "INFO",
                            &format!(
                                "批量扫描完成，发现 {} 个含 TIF 序列的子文件夹",
                                self.batch_items.len()
                            ),
                        );
                    } else {
                        self.append_log(
                            "WARN",
                            &format!("目录 {root_dir} 下未发现包含 .tif 文件的直接子文件夹"),
                        );
                    }
                }
            }
            Err(exc) => {
                if !silent {
                    self.append_log("ERROR", &format!("批量扫描失败: {exc}"));
                    self.show_error("扫描失败", &exc.to_string());
                }
            }
        }
    }

    fn save_preferences_single(
        &mut self,
        input_folder: &str,
        output_folder: &str,
        fps: f64,
        codec: &str,
        resize_to_first: bool,
        verify_output: bool,
    ) {
        self.config.input_folder = input_folder.to_string();
        self.config.output_folder = output_folder.to_string();
        self.config.fps = fps;
        self.config.codec = codec.to_string();
        self.config.resize_to_first = resize_to_first;
        self.config.verify_output = verify_output;
        save_config(&self.config, None);
    }

    fn save_preferences_batch(
        &mut self,
        batch_root: &str,
        batch_output_dir: &str,
        fps: f64,
        codec: &str,
        resize_to_first: bool,
        verify_output: bool,
    ) {
        self.config.batch_root = batch_root.to_string();
        self.config.batch_output_dir = batch_output_dir.to_string();
        self.config.fps = fps;
        self.config.codec = codec.to_string();
        self.config.resize_to_first = resize_to_first;
        self.config.verify_output = verify_output;
        save_config(&self.config, None);
    }

    fn begin_job(&mut self, progress_text: &str) {
        self.cancel_flag.store(false, Ordering::SeqCst);
        self.progress = 0.0;
        self.progress_text = progress_text.to_string();
        self.running = true;
        self.job_start = Some(Instant::now());
    }

    fn start_single_conversion(&mut self) {
        if self.running {
            return;
        }
        let input_folder = self.input_folder.trim().to_string();
        if input_folder.is_empty() || !Path::new(&input_folder).is_dir() {
            self.show_warn("参数错误", "请选择有效的输入文件夹。");
            return;
        }

        let mut output_video = self.output_video.trim().to_string();
        if output_video.is_empty() {
            output_video = suggest_output_path(Path::new(&input_folder))
                .to_string_lossy()
                .to_string();
            self.output_video = output_video.clone();
        }
        if !output_video.to_lowercase().ends_with(".avi") {
            output_video.push_str(".avi");
            self.output_video = output_video.clone();
        }

        let fps = match Self::parse_fps(&self.fps_text) {
            Ok(v) => v,
            Err(e) => {
                self.show_warn("参数错误", &e);
                return;
            }
        };

        let codec = self.effective_codec();
        let resize_flag = self.resize_to_first;
        let verify_flag = self.verify_output;
        let prefix = self.effective_prefix();

        let options = ConversionOptions {
            input_folder: input_folder.clone(),
            output_video: output_video.clone(),
            prefix,
            fps,
            codec: codec.clone(),
            resize_to_first: resize_flag,
            verify_output: verify_flag,
        };

        let abs_output = if Path::new(&output_video).is_absolute() {
            PathBuf::from(&output_video)
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(&output_video)
        };
        let output_folder = abs_output
            .parent()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        self.save_preferences_single(
            &input_folder,
            &output_folder,
            fps,
            &codec,
            resize_flag,
            verify_flag,
        );

        self.begin_job("正在准备转换...");
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let cancel = self.cancel_flag.clone();

        let handle = thread::spawn(move || {
            let tx_log = tx.clone();
            let log_cb = move |level: &str, message: &str| {
                let _ = tx_log.send(WorkerMsg::Log {
                    level: level.to_string(),
                    message: message.to_string(),
                });
            };
            let tx_progress = tx.clone();
            let progress_cb = move |current: usize, total: usize, filename: &str| {
                let _ = tx_progress.send(WorkerMsg::Progress {
                    current,
                    total,
                    filename: filename.to_string(),
                });
            };
            match convert_tif_to_avi(&options, progress_cb, log_cb, Some(cancel)) {
                Ok(result) => {
                    let _ = tx.send(WorkerMsg::SingleDone(result));
                }
                Err(ConvertError::Cancelled(msg)) => {
                    let _ = tx.send(WorkerMsg::Cancelled(msg));
                }
                Err(err) => {
                    let _ = tx.send(WorkerMsg::Error(err.to_string()));
                }
            }
        });
        self.worker = Some(handle);
    }

    fn start_batch_conversion(&mut self) {
        if self.running {
            return;
        }
        let selected_indices: Vec<usize> = self
            .batch_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.selected)
            .map(|(idx, _)| idx)
            .collect();
        if selected_indices.is_empty() {
            self.show_warn(
                "无选中项",
                "请先扫描并在列表中勾选至少一个子文件夹。",
            );
            return;
        }

        let fps = match Self::parse_fps(&self.batch_fps_text) {
            Ok(v) => v,
            Err(e) => {
                self.show_warn("参数错误", &e);
                return;
            }
        };
        let codec = self.effective_batch_codec();
        let resize_flag = self.batch_resize;
        let verify_flag = self.batch_verify;
        let out_dir = if self.batch_output_dir.trim().is_empty() {
            self.batch_root.trim().to_string()
        } else {
            self.batch_output_dir.trim().to_string()
        };
        self.last_batch_output_dir = out_dir.clone();

        let batch_root_s = self.batch_root.trim().to_string();
        let batch_out_s = self.batch_output_dir.trim().to_string();
        self.save_preferences_batch(
            &batch_root_s,
            &batch_out_s,
            fps,
            &codec,
            resize_flag,
            verify_flag,
        );

        let mut jobs: Vec<(usize, ConversionOptions)> = Vec::new();
        for &idx in &selected_indices {
            if let Some(item) = self.batch_items.get_mut(idx) {
                item.status = "排队中".to_string();
                jobs.push((
                    idx,
                    ConversionOptions {
                        input_folder: item.info.folder_path.to_string_lossy().to_string(),
                        output_video: item.info.output_path.to_string_lossy().to_string(),
                        prefix: item.info.prefix.clone(),
                        fps,
                        codec: codec.clone(),
                        resize_to_first: resize_flag,
                        verify_output: verify_flag,
                    },
                ));
            }
        }

        self.begin_job(&format!("正在批量转换（共 {} 个任务）...", jobs.len()));
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let cancel = self.cancel_flag.clone();
        let total_jobs = jobs.len();

        let handle = thread::spawn(move || {
            let mut succeeded = 0usize;
            let mut failed = 0usize;

            for (job_pos, (item_idx, options)) in jobs.into_iter().enumerate() {
                let job_idx = job_pos + 1;
                if cancel.load(Ordering::SeqCst) {
                    let _ = tx.send(WorkerMsg::BatchItemStatus {
                        index: item_idx,
                        status: "已取消".to_string(),
                    });
                    break;
                }

                let folder_name = Path::new(options.input_folder.trim())
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                let _ = tx.send(WorkerMsg::BatchItemStatus {
                    index: item_idx,
                    status: "转换中...".to_string(),
                });
                let _ = tx.send(WorkerMsg::Log {
                    level: "INFO".to_string(),
                    message: format!(
                        "=== 批量任务 ({job_idx}/{total_jobs}): {folder_name} ==="
                    ),
                });

                let tx_log = tx.clone();
                let log_cb = move |level: &str, message: &str| {
                    let _ = tx_log.send(WorkerMsg::Log {
                        level: level.to_string(),
                        message: message.to_string(),
                    });
                };
                let tx_progress = tx.clone();
                let label_folder = folder_name.clone();
                let progress_cb = move |current: usize, total: usize, filename: &str| {
                    let _ = tx_progress.send(WorkerMsg::BatchProgress {
                        job_index: job_idx,
                        total_jobs,
                        current,
                        total,
                        label: format!("{label_folder} / {filename}"),
                    });
                };

                match convert_tif_to_avi(&options, progress_cb, log_cb, Some(cancel.clone())) {
                    Ok(_) => {
                        succeeded += 1;
                        let _ = tx.send(WorkerMsg::BatchItemStatus {
                            index: item_idx,
                            status: "已完成".to_string(),
                        });
                    }
                    Err(ConvertError::Cancelled(_)) => {
                        let _ = tx.send(WorkerMsg::BatchItemStatus {
                            index: item_idx,
                            status: "已取消".to_string(),
                        });
                        let _ = tx.send(WorkerMsg::Cancelled(
                            "批量转换已被用户取消".to_string(),
                        ));
                        return;
                    }
                    Err(err) => {
                        failed += 1;
                        let _ = tx.send(WorkerMsg::BatchItemStatus {
                            index: item_idx,
                            status: "失败".to_string(),
                        });
                        let _ = tx.send(WorkerMsg::Log {
                            level: "ERROR".to_string(),
                            message: format!("[{folder_name}] 转换失败: {err}"),
                        });
                    }
                }
            }

            let _ = tx.send(WorkerMsg::BatchDone {
                succeeded,
                failed,
                total_jobs,
            });
        });
        self.worker = Some(handle);
    }

    fn effective_batch_codec(&self) -> String {
        let c = self.batch_codec.trim().to_uppercase();
        match c.as_str() {
            "AUTO" | "MJPG" | "DIVX" | "IYUV" | "XVID" => c,
            _ => "AUTO".to_string(),
        }
    }

    fn cancel_conversion(&mut self) {
        if !self.running {
            return;
        }
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.progress_text = "正在取消，等待当前帧安全退出...".to_string();
        self.append_log("WARN", "已请求取消转换，正在清理临时文件...");
    }

    fn finish_worker(&mut self) {
        self.running = false;
        self.rx = None;
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    fn poll_worker(&mut self) {
        let mut messages = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(msg) = rx.try_recv() {
                messages.push(msg);
            }
        }
        for msg in messages {
            self.handle_worker_message(msg);
        }
    }

    fn handle_worker_message(&mut self, msg: WorkerMsg) {
        match msg {
            WorkerMsg::Log { level, message } => {
                self.append_log(&level, &message);
            }
            WorkerMsg::Progress {
                current,
                total,
                filename,
            } => {
                let pct = if total > 0 {
                    current as f64 / total as f64 * 100.0
                } else {
                    0.0
                };
                let elapsed = self
                    .job_start
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                let eta = if current > 0 {
                    elapsed / current as f64 * (total.saturating_sub(current)) as f64
                } else {
                    0.0
                };
                self.progress = pct as f32;
                self.progress_text = format!(
                    "正在编码: {current}/{total} ({pct:.1}%) | 当前帧: {filename} | 已用 {} | 预计剩余 {}",
                    format_duration(elapsed),
                    format_duration(eta)
                );
            }
            WorkerMsg::BatchProgress {
                job_index,
                total_jobs,
                current,
                total,
                label,
            } => {
                let job_frac = if total > 0 {
                    current as f64 / total as f64
                } else {
                    0.0
                };
                let overall_pct = if total_jobs > 0 {
                    ((job_index.saturating_sub(1) as f64 + job_frac) / total_jobs as f64) * 100.0
                } else {
                    0.0
                };
                let elapsed = self
                    .job_start
                    .map(|t| t.elapsed().as_secs_f64())
                    .unwrap_or(0.0);
                self.progress = overall_pct as f32;
                self.progress_text = format!(
                    "批量任务 {job_index}/{total_jobs} | 帧 {current}/{total} ({overall_pct:.1}%) | {label} | 已用 {}",
                    format_duration(elapsed)
                );
            }
            WorkerMsg::BatchItemStatus { index, status } => {
                if let Some(item) = self.batch_items.get_mut(index) {
                    item.status = status;
                }
            }
            WorkerMsg::SingleDone(result) => {
                self.finish_worker();
                self.progress = 100.0;
                self.last_output_video = result.output_video.clone();
                self.progress_text = format!(
                    "转换完成: {} 帧 | 编码 {} | 时长 {:.2}s",
                    result.added_frames, result.codec_used, result.duration_seconds
                );
                let message = format!(
                    "视频已成功生成！\n\n输出文件: {}\n编码器: {}\n写入帧数: {}（跳过 {}）\n分辨率: {}×{} | FPS: {}\n视频时长: {:.2} 秒\n文件大小: {:.2} MB",
                    result.output_video,
                    result.codec_used,
                    result.added_frames,
                    result.skipped_frames,
                    result.width,
                    result.height,
                    format_fps_display(result.fps),
                    result.duration_seconds,
                    result.file_size_bytes as f64 / (1024.0 * 1024.0)
                );
                self.show_info("转换完成", &message);
            }
            WorkerMsg::BatchDone {
                succeeded,
                failed,
                total_jobs,
            } => {
                self.finish_worker();
                self.progress = 100.0;
                self.progress_text = format!(
                    "批量转换完成: 成功 {succeeded}/{total_jobs}，失败 {failed}"
                );
                let message = format!(
                    "批量处理已完成！\n\n成功: {succeeded}\n失败: {failed}\n总计: {total_jobs}"
                );
                self.show_info("批量转换完成", &message);
            }
            WorkerMsg::Cancelled(message) => {
                self.finish_worker();
                self.progress_text = "转换已取消".to_string();
                self.append_log("WARN", &message);
            }
            WorkerMsg::Error(message) => {
                self.finish_worker();
                self.progress_text = "转换失败，请查看日志".to_string();
                self.append_log("ERROR", &format!("转换异常: {message}"));
                self.show_error("转换失败", &message);
            }
        }
    }

    fn export_log(&mut self) {
        if self.log_entries.is_empty() {
            self.show_info("提示", "当前日志为空，无需导出。");
            return;
        }
        let content: String = self
            .log_entries
            .iter()
            .map(|e| format!("[{}] [{}] {}\n", e.time, e.level, e.message))
            .collect();
        let default_name = format!(
            "tif_to_avi_log_{}.txt",
            Local::now().format("%Y%m%d_%H%M%S")
        );
        let save_path = rfd::FileDialog::new()
            .set_title("导出运行日志")
            .add_filter("文本文件", &["txt"])
            .add_filter("所有文件", &["*"])
            .set_file_name(default_name)
            .save_file();
        if let Some(path) = save_path {
            match fs::write(&path, content) {
                Ok(()) => {
                    let msg = format!("日志已导出至: {}", path.display());
                    self.append_log("INFO", &msg);
                }
                Err(err) => {
                    self.show_error("导出失败", &format!("无法写入日志文件: {err}"));
                }
            }
        }
    }

    fn open_in_explorer(target: &str) {
        if target.trim().is_empty() {
            return;
        }
        let path = Path::new(target.trim());
        let path = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        };

        #[cfg(target_os = "windows")]
        {
            if path.is_file() {
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{}", path.display()))
                    .spawn();
            } else {
                let dir = if path.is_dir() {
                    path.clone()
                } else {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone())
                };
                if dir.is_dir() {
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if path.is_file() {
                let _ = std::process::Command::new("open")
                    .arg("-R")
                    .arg(&path)
                    .spawn();
            } else {
                let dir = if path.is_dir() {
                    path.clone()
                } else {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone())
                };
                if dir.is_dir() {
                    let _ = std::process::Command::new("open").arg(dir).spawn();
                }
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let dir = if path.is_dir() {
                path.clone()
            } else {
                path.parent().map(|p| p.to_path_buf()).unwrap_or(path.clone())
            };
            if dir.is_dir() {
                let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
            }
        }
    }

    fn play_video(path_str: &str) -> Result<(), String> {
        if path_str.trim().is_empty() {
            return Err("输出视频文件不存在。".to_string());
        }
        let path = Path::new(path_str.trim());
        if !path.is_file() {
            return Err("输出视频文件不存在。".to_string());
        }
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join(path)
        };
        #[cfg(target_os = "windows")]
        {
            std::process::Command::new("cmd")
                .args(["/C", "start", "", &abs.to_string_lossy()])
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        #[cfg(target_os = "macos")]
        {
            std::process::Command::new("open")
                .arg(&abs)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            std::process::Command::new("xdg-open")
                .arg(&abs)
                .spawn()
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn draw_dialog(&mut self, ctx: &egui::Context) {
        let dialog = match self.dialog.clone() {
            Some(d) => d,
            None => return,
        };
        let mut close = false;
        let mut exit = false;
        egui::Window::new(&dialog.title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                ui.add_space(4.0);
                let color = match dialog.kind {
                    DialogKind::Error => egui::Color32::from_rgb(0xB9, 0x1C, 0x1C),
                    DialogKind::Warn => egui::Color32::from_rgb(0xB4, 0x53, 0x09),
                    _ => egui::Color32::from_rgb(0x1F, 0x29, 0x37),
                };
                ui.label(egui::RichText::new(&dialog.message).color(color));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if dialog.kind == DialogKind::ConfirmExit {
                        if ui.button("取消").clicked() {
                            close = true;
                        }
                        if ui.button("退出").clicked() {
                            exit = true;
                        }
                    } else if ui.button("确定").clicked() {
                        close = true;
                    }
                });
            });
        if exit {
            self.dialog = None;
            self.cancel_flag.store(true, Ordering::SeqCst);
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if close {
            self.dialog = None;
        }
    }

    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && self.running && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog {
                kind: DialogKind::ConfirmExit,
                title: "确认退出".to_string(),
                message: "当前仍有视频转换任务正在运行，确定要取消并退出吗？".to_string(),
            });
        }
    }

    fn draw_single_tab(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .id_salt("single_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let running = self.running;
                ui.add_enabled_ui(!running, |ui| {
                    ui.columns(2, |columns| {
                        self.draw_single_left(ctx, &mut columns[0]);
                        self.draw_single_right(&mut columns[1]);
                    });
                });
                // Action buttons are kept disabled while running.
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let start_clicked = ui
                        .add_enabled(!running, egui::Button::new("开始转换"))
                        .clicked();
                    let cancel_clicked = ui
                        .add_enabled(running, egui::Button::new("取消转换"))
                        .clicked();
                    let open_clicked = ui.button("打开输出目录").clicked();
                    let play_clicked = ui
                        .add_enabled(
                            !running
                                && fs::metadata(
                                    if self.last_output_video.is_empty() {
                                        self.output_video.trim()
                                    } else {
                                        self.last_output_video.trim()
                                    },
                                )
                                .map(|m| m.is_file())
                                .unwrap_or(false),
                            egui::Button::new("播放视频"),
                        )
                        .clicked();
                    if start_clicked {
                        self.start_single_conversion();
                    }
                    if cancel_clicked {
                        self.cancel_conversion();
                    }
                    if open_clicked {
                        let target = if !self.last_output_video.is_empty() {
                            self.last_output_video.clone()
                        } else if !self.output_video.trim().is_empty() {
                            self.output_video.trim().to_string()
                        } else {
                            self.input_folder.trim().to_string()
                        };
                        if target.is_empty() {
                            self.show_info("提示", "尚未指定输出路径。");
                        } else {
                            Self::open_in_explorer(&target);
                        }
                    }
                    if play_clicked {
                        let path = if !self.last_output_video.is_empty() {
                            self.last_output_video.clone()
                        } else {
                            self.output_video.trim().to_string()
                        };
                        if let Err(e) = Self::play_video(&path) {
                            self.show_warn("提示", &e);
                        }
                    }
                });
            });
    }

    fn draw_single_left(&mut self, ctx: &egui::Context, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("输入与输出路径")
                    .strong()
                    .color(COLOR_SECTION),
            );
            ui.add_space(2.0);

            ui.horizontal(|ui| {
                ui.label("输入文件夹:");
                let field_width = (ui.available_width() - 170.0).max(120.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.input_folder)
                        .desired_width(field_width),
                );
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.scan_single_folder(ctx, false, false);
                }
                if ui.button("浏览...").clicked() {
                    self.browse_input_folder(ctx);
                }
                if ui.button("扫描").clicked() {
                    self.scan_single_folder(ctx, false, false);
                }
            });

            ui.horizontal(|ui| {
                ui.label("文件前缀:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.prefix)
                        .hint_text("如 录像_03_T（留空自动识别）")
                        .desired_width(220.0),
                );
                let mut chosen: Option<String> = None;
                egui::ComboBox::from_id_salt("prefix_combo")
                    .selected_text("检测到的前缀")
                    .show_ui(ui, |ui| {
                        for p in &self.detected_prefixes {
                            if ui.selectable_label(self.prefix == *p, p).clicked() {
                                chosen = Some(p.clone());
                            }
                        }
                        if ui
                            .selectable_label(self.prefix == ALL_PREFIX_LABEL, ALL_PREFIX_LABEL)
                            .clicked()
                        {
                            chosen = Some(ALL_PREFIX_LABEL.to_string());
                        }
                    });
                if let Some(p) = chosen {
                    self.prefix = p;
                }
                if ui.button("应用前缀").clicked() {
                    self.scan_single_folder(ctx, false, false);
                }
            });

            ui.horizontal(|ui| {
                ui.label("输出视频:");
                let field_width = (ui.available_width() - 150.0).max(120.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.output_video)
                        .desired_width(field_width),
                );
                if ui.button("另存为...").clicked() {
                    self.browse_output_video();
                }
            });
        });

        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("编码参数")
                    .strong()
                    .color(COLOR_SECTION),
            );
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label("帧率 (FPS):");
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.fps_text)
                        .desired_width(70.0),
                );
                if resp.changed() {
                    self.refresh_duration_estimate();
                }
                for preset in ["10", "15", "24", "25", "30", "60"] {
                    if ui.small_button(preset).clicked() {
                        self.fps_text = preset.to_string();
                        self.refresh_duration_estimate();
                    }
                }
            });

            ui.horizontal(|ui| {
                ui.label("视频编码器:");
                let selected_label = codec_to_label(&self.codec);
                egui::ComboBox::from_id_salt("codec_combo")
                    .selected_text(selected_label)
                    .width(260.0)
                    .show_ui(ui, |ui| {
                        for label in [
                            AUTO_CODEC_LABEL.to_string(),
                            "MJPG".to_string(),
                            "DIVX".to_string(),
                            "IYUV".to_string(),
                            "XVID".to_string(),
                        ] {
                            let codec = label_to_codec(&label);
                            if ui
                                .selectable_label(self.codec == codec, label)
                                .clicked()
                            {
                                self.codec = codec;
                            }
                        }
                    });
            });

            ui.checkbox(
                &mut self.resize_to_first,
                "帧尺寸与首帧不一致时自动缩放",
            );
            ui.checkbox(
                &mut self.verify_output,
                "生成后校验视频完整性（帧数与分辨率）",
            );
        });
    }

    fn draw_single_right(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("序列预览与信息摘要")
                    .strong()
                    .color(COLOR_SECTION),
            );
            ui.add_space(4.0);

            let width = ui.available_width().max(120.0);
            let (rect, _response) =
                ui.allocate_exact_size(egui::vec2(width, 195.0), egui::Sense::hover());
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 0.0, COLOR_BG);

            if let Some(texture) = &self.preview_texture {
                let size = texture.size_vec2();
                let max_w = (rect.width() - 8.0).max(1.0);
                let max_h = (rect.height() - 8.0).max(1.0);
                let scale = (max_w / size.x).min(max_h / size.y).min(1.0);
                let draw_size = size * scale;
                let img_rect = egui::Rect::from_center_size(rect.center(), draw_size);
                painter.image(
                    texture.id(),
                    img_rect,
                    egui::Rect::from_min_max(
                        egui::pos2(0.0, 0.0),
                        egui::pos2(1.0, 1.0),
                    ),
                    egui::Color32::WHITE,
                );
            } else {
                let text = if let Some(err) = &self.preview_error {
                    err.clone()
                } else {
                    "选择输入文件夹后\n自动显示首帧预览".to_string()
                };
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    text,
                    egui::FontId::proportional(13.0),
                    egui::Color32::from_rgb(0x62, 0x75, 0x8A),
                );
            }

            ui.add_space(8.0);

            let stats = [
                ("匹配文件数:", self.stat_count.clone()),
                ("索引范围:", self.stat_range.clone()),
                ("索引跳号:", self.stat_missing.clone()),
                ("图像分辨率:", self.stat_resolution.clone()),
                ("预计时长:", self.stat_duration.clone()),
            ];
            egui::Grid::new("stats_grid")
                .num_columns(2)
                .spacing([10.0, 4.0])
                .show(ui, |ui| {
                    for (key, value) in stats {
                        ui.label(egui::RichText::new(key).color(COLOR_STAT_KEY));
                        ui.label(
                            egui::RichText::new(value)
                                .strong()
                                .color(COLOR_STAT_VAL),
                        );
                        ui.end_row();
                    }
                });
        });
    }

    fn draw_batch_tab(&mut self, ui: &mut egui::Ui) {
        let running = self.running;
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("批量目录设置")
                    .strong()
                    .color(COLOR_SECTION),
            );
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    ui.label("根目录:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.batch_root)
                            .desired_width(ui.available_width() - 190.0),
                    );
                    if ui.button("浏览...").clicked() {
                        self.browse_batch_root();
                    }
                    if ui.button("扫描子目录").clicked() {
                        self.scan_batch_folders(false);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("输出目录:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.batch_output_dir)
                            .desired_width(ui.available_width() - 110.0),
                    );
                    if ui.button("选择目录...").clicked() {
                        self.browse_batch_output();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label("帧率 (FPS):");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.batch_fps_text)
                            .desired_width(60.0),
                    );
                    ui.label("编码器:");
                    let selected_label = codec_to_label(&self.batch_codec);
                    egui::ComboBox::from_id_salt("batch_codec_combo")
                        .selected_text(selected_label)
                        .width(240.0)
                        .show_ui(ui, |ui| {
                            for label in [
                                AUTO_CODEC_LABEL.to_string(),
                                "MJPG".to_string(),
                                "DIVX".to_string(),
                                "IYUV".to_string(),
                                "XVID".to_string(),
                            ] {
                                let codec = label_to_codec(&label);
                                if ui
                                    .selectable_label(self.batch_codec == codec, label)
                                    .clicked()
                                {
                                    self.batch_codec = codec;
                                }
                            }
                        });
                    ui.checkbox(&mut self.batch_resize, "自动缩放");
                    ui.checkbox(&mut self.batch_verify, "视频校验");
                });
            });
        });

        ui.add_space(6.0);
        ui.label(
            egui::RichText::new("子文件夹队列（勾选需要转换的目录）")
                .strong()
                .color(COLOR_SECTION),
        );
        let available_height = (ui.available_height() - 56.0).max(120.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("batch_scroll")
                .max_height(available_height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("batch_grid")
                        .num_columns(6)
                        .striped(true)
                        .spacing([14.0, 5.0])
                        .show(ui, |ui| {
                            ui.strong("选择");
                            ui.strong("子文件夹");
                            ui.strong("识别前缀");
                            ui.strong("TIF数量");
                            ui.strong("状态");
                            ui.strong("输出文件路径");
                            ui.end_row();

                            let mut toggle: Option<usize> = None;
                            let enabled = !self.running;
                            for (idx, item) in self.batch_items.iter().enumerate() {
                                let mut selected = item.selected;
                                if ui
                                    .add_enabled(enabled, egui::Checkbox::without_text(&mut selected))
                                    .changed()
                                {
                                    toggle = Some(idx);
                                }
                                ui.label(&item.info.folder_name);
                                ui.label(if item.info.prefix.is_empty() {
                                    "(全部)".to_string()
                                } else {
                                    item.info.prefix.clone()
                                });
                                ui.label(item.info.file_count.to_string());
                                ui.label(&item.status);
                                ui.label(item.info.output_path.to_string_lossy().to_string());
                                ui.end_row();
                            }
                            if let Some(idx) = toggle {
                                if let Some(item) = self.batch_items.get_mut(idx) {
                                    item.selected = !item.selected;
                                }
                            }
                        });
                });
        });

        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let select_all = ui
                .add_enabled(!running, egui::Button::new("全选"))
                .clicked();
            let unselect_all = ui
                .add_enabled(!running, egui::Button::new("全不选"))
                .clicked();
            let start_clicked = ui
                .add_enabled(!running, egui::Button::new("开始批量转换"))
                .clicked();
            let cancel_clicked = ui
                .add_enabled(running, egui::Button::new("取消转换"))
                .clicked();
            let open_clicked = ui.button("打开输出目录").clicked();

            if select_all {
                for item in &mut self.batch_items {
                    item.selected = true;
                }
            }
            if unselect_all {
                for item in &mut self.batch_items {
                    item.selected = false;
                }
            }
            if start_clicked {
                self.start_batch_conversion();
            }
            if cancel_clicked {
                self.cancel_conversion();
            }
            if open_clicked {
                let target = if !self.last_batch_output_dir.is_empty() {
                    self.last_batch_output_dir.clone()
                } else if !self.batch_output_dir.trim().is_empty() {
                    self.batch_output_dir.trim().to_string()
                } else {
                    self.batch_root.trim().to_string()
                };
                if target.is_empty() || !Path::new(&target).is_dir() {
                    self.show_info("提示", "请先选择有效的批量根目录或输出目录。");
                } else {
                    Self::open_in_explorer(&target);
                }
            }
        });
    }

    fn draw_bottom(&mut self, ui: &mut egui::Ui) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new("运行进度与日志")
                    .strong()
                    .color(COLOR_SECTION),
            );
            let progress = self.progress;
            ui.horizontal(|ui| {
                let bar_width = (ui.available_width() - 180.0).max(120.0);
                ui.add_sized(
                    [bar_width, 18.0],
                    egui::ProgressBar::new((progress / 100.0).clamp(0.0, 1.0))
                        .show_percentage(),
                );
                if ui.button("清空日志").clicked() {
                    self.log_entries.clear();
                }
                if ui.button("导出日志").clicked() {
                    self.export_log();
                }
            });
            ui.label(
                egui::RichText::new(&self.progress_text)
                    .color(egui::Color32::from_rgb(0x27, 0x40, 0x60)),
            );
            ui.separator();

            egui::Frame::new()
                .fill(COLOR_LOG_BG)
                .inner_margin(egui::Margin::same(4))
                .show(ui, |ui| {
                    let height = ui.available_height().max(80.0);
                    egui::ScrollArea::vertical()
                        .id_salt("log_scroll")
                        .stick_to_bottom(true)
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            for entry in &self.log_entries {
                                let color = match entry.level.as_str() {
                                    "WARN" => egui::Color32::from_rgb(0xB4, 0x53, 0x09),
                                    "ERROR" => egui::Color32::from_rgb(0xB9, 0x1C, 0x1C),
                                    "SUCCESS" => egui::Color32::from_rgb(0x04, 0x78, 0x57),
                                    _ => egui::Color32::from_rgb(0x1F, 0x29, 0x37),
                                };
                                let line = format!(
                                    "[{}] [{}] {}",
                                    entry.time, entry.level, entry.message
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(line).monospace().color(color),
                                    )
                                    .selectable(true),
                                );
                            }
                        });
                });
        });
    }
}

impl eframe::App for TifToAviApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();
        self.handle_close_request(ctx);

        if self.running {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        egui::TopBottomPanel::bottom("bottom_panel")
            .resizable(true)
            .default_height(225.0)
            .min_height(150.0)
            .show(ctx, |ui| {
                self.draw_bottom(ui);
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new("TIF 图像序列转 AVI 视频软件")
                    .size(20.0)
                    .strong()
                    .color(COLOR_TITLE),
            );
            ui.label(
                egui::RichText::new(
                    "支持自动前缀检测、数字索引排序、多格式/16位 TIF 兼容与编码后自动校验",
                )
                .color(COLOR_SUB),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Single, "  单文件夹转换  ");
                ui.selectable_value(&mut self.tab, Tab::Batch, "  批量子文件夹转换  ");
            });
            ui.separator();
            match self.tab {
                Tab::Single => self.draw_single_tab(ctx, ui),
                Tab::Batch => self.draw_batch_tab(ui),
            }
        });

        self.draw_dialog(ctx);
    }
}

/// Launch the desktop GUI.
pub fn run_gui() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 780.0])
            .with_min_inner_size([940.0, 680.0])
            .with_title("TIF 图像序列转 AVI 视频工具"),
        ..Default::default()
    };
    eframe::run_native(
        "TIF 图像序列转 AVI 视频工具",
        options,
        Box::new(|cc| Ok(Box::new(TifToAviApp::new(cc)))),
    )
}
