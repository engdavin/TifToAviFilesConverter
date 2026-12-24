//! Modern 3-pane desktop GUI for TIF to AVI Converter (egui/eframe).
//!
//! Architecture inspired by Rerun (egui), Apple HIG (Sidebar / Canvas / Inspector),
//! GNOME HIG (Unified Header Bar), and Permute / LosslessCut:
//! - Top:    Unified slim header bar (queue toggle, add folders, title/status pill, theme, settings)
//! - Left:   Collapsible input queue sidebar (unified single & batch sequences)
//! - Center: Frameless dark viewport + Rerun-style timeline with missing-frame gap markers
//! - Right:  Contextual output inspector (settings for selected sequence + "apply to all")
//! - Bottom: Slim status & action bar + collapsible, filterable log drawer

use crate::config::{get_config_path, load_config, save_config, AppConfig};
use crate::converter::{
    convert_tif_to_avi, format_duration, read_preview_rgba, scan_batch_root, scan_tif_folder,
    suggest_output_path, ConversionOptions, ConversionResult, ConvertError, ScanResult,
};
use chrono::Local;
use eframe::egui;
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ALL_PREFIX_LABEL: &str = "全部 .tif/.tiff 文件（不限前缀）";

const CODEC_OPTIONS: [(&str, &str); 5] = [
    ("自动推荐 (MJPG)", "AUTO"),
    ("MJPG", "MJPG"),
    ("DIVX（需 ffmpeg）", "DIVX"),
    ("IYUV（无压缩）", "IYUV"),
    ("XVID（需 ffmpeg）", "XVID"),
];

// ------------------------- Theme Palette -------------------------

static DARK_MODE: AtomicBool = AtomicBool::new(false);

fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

fn bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x11, 0x16, 0x1D)
    } else {
        egui::Color32::from_rgb(0xF3, 0xF5, 0xF8)
    }
}

fn surface() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x17, 0x1D, 0x26)
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    }
}

fn surface_alt() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x1E, 0x26, 0x32)
    } else {
        egui::Color32::from_rgb(0xF6, 0xF8, 0xFB)
    }
}

fn input_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x0E, 0x14, 0x1C)
    } else {
        egui::Color32::from_rgb(0xF8, 0xFA, 0xFC)
    }
}

fn input_border() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x33, 0x41, 0x55)
    } else {
        egui::Color32::from_rgb(0xCB, 0xD5, 0xE1)
    }
}

fn border() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x26, 0x30, 0x3D)
    } else {
        egui::Color32::from_rgb(0xDC, 0xE2, 0xEA)
    }
}

fn canvas_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x0B, 0x0E, 0x13)
    } else {
        egui::Color32::from_rgb(0x12, 0x16, 0x1C)
    }
}

fn timeline_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x10, 0x15, 0x1C)
    } else {
        egui::Color32::from_rgb(0x18, 0x1E, 0x27)
    }
}

fn primary() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x3B, 0x82, 0xF6)
    } else {
        egui::Color32::from_rgb(0x25, 0x63, 0xEB)
    }
}

fn primary_hover() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x25, 0x63, 0xEB)
    } else {
        egui::Color32::from_rgb(0x1D, 0x4E, 0xD8)
    }
}

fn soft_blue_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x1B, 0x2B, 0x42)
    } else {
        egui::Color32::from_rgb(0xEC, 0xF4, 0xFF)
    }
}

fn text_color() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0xE6, 0xED, 0xF5)
    } else {
        egui::Color32::from_rgb(0x18, 0x22, 0x30)
    }
}

fn muted() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x8B, 0x98, 0xA8)
    } else {
        egui::Color32::from_rgb(0x66, 0x70, 0x85)
    }
}

fn success() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x34, 0xD3, 0x99)
    } else {
        egui::Color32::from_rgb(0x15, 0x80, 0x3D)
    }
}

fn warn() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0xFB, 0xBF, 0x24)
    } else {
        egui::Color32::from_rgb(0xD9, 0x77, 0x06)
    }
}

fn error() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0xF8, 0x71, 0x71)
    } else {
        egui::Color32::from_rgb(0xDC, 0x26, 0x26)
    }
}

fn log_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x0E, 0x13, 0x1A)
    } else {
        egui::Color32::from_rgb(0xF8, 0xFA, 0xFC)
    }
}

// ------------------------- Models -------------------------

#[derive(Debug, Clone)]
enum ItemStatus {
    Idle,
    Queued,
    Running(f32),
    Done(ConversionResult),
    Failed(String),
    Cancelled,
}

#[derive(Debug, Clone)]
struct QueueItem {
    id: u64,
    folder_path: PathBuf,
    folder_name: String,
    prefix: String,
    output_video: String,
    fps_text: String,
    codec: String,
    resize_to_first: bool,
    verify_output: bool,
    checked: bool,
    scan: Option<ScanResult>,
    scanning: bool,
    scan_error: Option<String>,
    status: ItemStatus,
}

impl QueueItem {
    fn effective_prefix(&self) -> String {
        let raw = self.prefix.trim();
        if raw.is_empty() || raw == ALL_PREFIX_LABEL {
            String::new()
        } else {
            raw.to_string()
        }
    }

    fn effective_codec(&self) -> String {
        normalize_codec(&self.codec)
    }

    fn frame_count(&self) -> usize {
        self.scan.as_ref().map(|s| s.frames.len()).unwrap_or(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LogFilter {
    All,
    Warn,
    Error,
}

#[derive(Debug, Clone)]
struct LogEntry {
    time: String,
    level: String,
    message: String,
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

#[derive(Debug, Clone)]
struct Outcome {
    succeeded: usize,
    failed: usize,
    total_jobs: usize,
    last_video: String,
    last_dir: String,
    detail: String,
}

enum ScanMsg {
    ItemScanned {
        item_id: u64,
        force_auto_prefix: bool,
        silent: bool,
        result: Result<ScanResult, String>,
    },
    SmartImport {
        token: u64,
        root: PathBuf,
        subfolders: Result<Vec<PathBuf>, String>,
    },
    FramePreview {
        token: u64,
        item_id: u64,
        index: usize,
        result: Result<(u32, u32, Vec<u8>), String>,
    },
}

enum WorkerMsg {
    Log {
        level: String,
        message: String,
    },
    ItemStatus {
        item_id: u64,
        status: ItemStatus,
    },
    Progress {
        item_id: u64,
        job_index: usize,
        total_jobs: usize,
        current: usize,
        total: usize,
        label: String,
    },
    JobFinished {
        succeeded: usize,
        failed: usize,
        total_jobs: usize,
        last_video: String,
        last_dir: String,
        detail: String,
    },
    Cancelled(String),
}

pub struct TifToAviApp {
    config: AppConfig,

    // Unified queue state
    items: Vec<QueueItem>,
    next_item_id: u64,
    selected_id: Option<u64>,

    // Global defaults (shown in Inspector when queue is empty, and used for newly added items)
    default_fps_text: String,
    default_codec: String,
    default_resize: bool,
    default_verify: bool,
    batch_output_dir: String,

    // Layout toggles
    sidebar_open: bool,
    inspector_open: bool,

    // Center viewport preview state (for currently selected item)
    preview_item_id: Option<u64>,
    preview_index: usize,
    preview_texture: Option<egui::TextureHandle>,
    preview_loading: bool,
    preview_error: Option<String>,
    preview_request_token: u64,
    preview_cache: HashMap<(u64, usize), egui::TextureHandle>,
    preview_cache_order: VecDeque<(u64, usize)>,
    pending_preview: Option<(u64, usize, Instant)>,

    // Background scan channel
    scan_token: u64,
    importing: bool,
    scan_tx: Sender<ScanMsg>,
    scan_rx: Receiver<ScanMsg>,

    // Conversion worker
    running: bool,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerMsg>>,
    worker: Option<JoinHandle<()>>,
    job_start: Option<Instant>,
    progress: f32,
    progress_text: String,
    outcome: Option<Outcome>,

    // Log drawer
    log_entries: Vec<LogEntry>,
    log_open: bool,
    log_filter: LogFilter,

    // Modals / overlays
    dialog: Option<Dialog>,
    settings_open: bool,
    enlarge_preview: bool,
    allow_close: bool,
    drag_hover: bool,
}

// ------------------------- Helpers -------------------------

fn format_fps_value(fps: f64) -> String {
    if fps.fract() == 0.0 {
        format!("{}", fps as i64)
    } else {
        format!("{fps}")
    }
}

fn normalize_codec(codec: &str) -> String {
    let c = codec.trim().to_uppercase();
    match c.as_str() {
        "AUTO" | "MJPG" | "DIVX" | "IYUV" | "XVID" => c,
        _ => "AUTO".to_string(),
    }
}

fn codec_display(codec: &str) -> &'static str {
    match codec.to_uppercase().as_str() {
        "MJPG" => "MJPG",
        "DIVX" => "DIVX（需 ffmpeg）",
        "IYUV" => "IYUV（无压缩）",
        "XVID" => "XVID（需 ffmpeg）",
        _ => "自动推荐 (MJPG)",
    }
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

fn configure_fonts(ctx: &egui::Context) {
    let cjk_candidates: [(&str, u32); 16] = [
        ("C:\\Windows\\Fonts\\msyh.ttc", 0),
        ("C:\\Windows\\Fonts\\msyh.ttf", 0),
        ("C:\\Windows\\Fonts\\simhei.ttf", 0),
        ("C:\\Windows\\Fonts\\simsun.ttc", 0),
        ("/System/Library/Fonts/STHeiti Medium.ttc", 1),
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 2),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf", 0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
        ("/System/Library/Fonts/STHeiti Light.ttc", 1),
    ];

    let latin_candidates = [
        "C:\\Windows\\Fonts\\segoeui.ttf",
        "/System/Library/Fonts/SFNS.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];

    let mut fonts = egui::FontDefinitions::default();

    for path in latin_candidates {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                fonts
                    .font_data
                    .insert("latin".to_owned(), egui::FontData::from_owned(bytes).into());
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .insert(0, "latin".to_owned());
                break;
            }
        }
    }

    for (path, index) in cjk_candidates {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                let mut data = egui::FontData::from_owned(bytes);
                data.index = index;
                fonts.font_data.insert("cjk".to_owned(), data.into());
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("cjk".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("cjk".to_owned());
                break;
            }
        }
    }

    ctx.set_fonts(fonts);
}

fn configure_style(ctx: &egui::Context) {
    let dark = is_dark();
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = bg();
    visuals.window_fill = surface();
    visuals.extreme_bg_color = input_bg();
    visuals.faint_bg_color = surface_alt();
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.override_text_color = Some(text_color());
    visuals.selection.bg_fill = primary();
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = surface();
    visuals.widgets.noninteractive.weak_bg_fill = surface();
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, muted());
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = input_bg();
    visuals.widgets.inactive.weak_bg_fill = surface_alt();
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, input_border());
    visuals.widgets.inactive.fg_stroke = egui::Stroke::new(1.0_f32, text_color());
    visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = soft_blue_bg();
    visuals.widgets.hovered.weak_bg_fill = soft_blue_bg();
    visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, primary());
    visuals.widgets.hovered.fg_stroke = egui::Stroke::new(1.0_f32, text_color());
    visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.active.bg_fill = if dark {
        egui::Color32::from_rgb(0x23, 0x32, 0x47)
    } else {
        egui::Color32::from_rgb(0xDB, 0xEA, 0xFE)
    };
    visuals.widgets.active.weak_bg_fill = visuals.widgets.active.bg_fill;
    visuals.widgets.active.bg_stroke = egui::Stroke::new(1.0_f32, primary());
    visuals.widgets.active.fg_stroke = egui::Stroke::new(1.0_f32, text_color());
    visuals.widgets.active.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.open.bg_fill = soft_blue_bg();
    visuals.widgets.open.weak_bg_fill = soft_blue_bg();
    visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, primary());
    visuals.widgets.open.fg_stroke = egui::Stroke::new(1.0_f32, text_color());
    visuals.widgets.open.corner_radius = egui::CornerRadius::same(6);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 30.0;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(13.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(13.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(11.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(17.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(12.5, egui::FontFamily::Monospace),
    );
    ctx.set_style(style);
}

// ------------------------- Custom Vector Icons & Buttons -------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    None,
    Sidebar,
    Inspector,
    Plus,
    Folder,
    Play,
    Cancel,
    Settings,
    Refresh,
    Expand,
    List,
    More,
    ChevronLeft,
    ChevronRight,
    Download,
    Trash,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnStyle {
    Primary,
    Secondary,
    Danger,
    Ghost,
    DarkGhost,
}

fn paint_icon(painter: &egui::Painter, icon: Icon, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let scale = (rect.width().min(rect.height()) / 16.0).max(0.6);
    let p = |x: f32, y: f32| egui::pos2(c.x + x * scale, c.y + y * scale);
    let stroke = egui::Stroke::new((1.5 * scale).max(1.1), color);

    match icon {
        Icon::None => {}
        Icon::Sidebar => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(-6.5, -5.0), p(6.5, 5.0)),
                2.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(-2.2, -5.0), p(-2.2, 5.0)], stroke);
        }
        Icon::Inspector => {
            painter.rect_stroke(
                egui::Rect::from_min_max(p(-6.5, -5.0), p(6.5, 5.0)),
                2.0,
                stroke,
                egui::StrokeKind::Inside,
            );
            painter.line_segment([p(2.2, -5.0), p(2.2, 5.0)], stroke);
        }
        Icon::Plus => {
            painter.line_segment([p(0.0, -5.5), p(0.0, 5.5)], stroke);
            painter.line_segment([p(-5.5, 0.0), p(5.5, 0.0)], stroke);
        }
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(-3.5, -5.2), p(5.8, 0.0), p(-3.5, 5.2)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Folder => {
            let pts = [
                p(-6.5, -4.8),
                p(-2.0, -4.8),
                p(-0.5, -2.6),
                p(6.5, -2.6),
                p(6.5, 5.2),
                p(-6.5, 5.2),
                p(-6.5, -4.8),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::Cancel => {
            painter.line_segment([p(-4.8, -4.8), p(4.8, 4.8)], stroke);
            painter.line_segment([p(4.8, -4.8), p(-4.8, 4.8)], stroke);
        }
        Icon::Settings => {
            for (y, knob) in [(-4.8, -2.6), (0.0, 2.8), (4.8, -0.6)] {
                painter.line_segment([p(-6.5, y), p(6.5, y)], stroke);
                painter.circle_filled(p(knob, y), 1.7 * scale, color);
            }
        }
        Icon::Refresh => {
            let mut points = Vec::new();
            let start = -std::f32::consts::FRAC_PI_2;
            let end = start + std::f32::consts::PI * 1.45;
            for i in 0..=18 {
                let t = i as f32 / 18.0;
                let a = start + (end - start) * t;
                points.push(egui::pos2(
                    c.x + a.cos() * 5.6 * scale,
                    c.y + a.sin() * 5.6 * scale,
                ));
            }
            for w in points.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let Some(end_pt) = points.last().copied() {
                painter.line_segment(
                    [
                        end_pt,
                        egui::pos2(end_pt.x - 3.0 * scale, end_pt.y - 1.5 * scale),
                    ],
                    stroke,
                );
                painter.line_segment(
                    [
                        end_pt,
                        egui::pos2(end_pt.x + 0.8 * scale, end_pt.y - 3.4 * scale),
                    ],
                    stroke,
                );
            }
        }
        Icon::Expand => {
            painter.line_segment([p(-5.5, 5.5), p(-1.4, 1.4)], stroke);
            painter.line_segment([p(-5.5, 5.5), p(-5.5, 1.4)], stroke);
            painter.line_segment([p(-5.5, 5.5), p(-1.4, 5.5)], stroke);
            painter.line_segment([p(5.5, -5.5), p(1.4, -1.4)], stroke);
            painter.line_segment([p(5.5, -5.5), p(5.5, -1.4)], stroke);
            painter.line_segment([p(5.5, -5.5), p(1.4, -5.5)], stroke);
        }
        Icon::List => {
            for y in [-4.5, 0.0, 4.5] {
                painter.line_segment([p(-5.8, y), p(5.8, y)], stroke);
            }
        }
        Icon::More => {
            for x in [-4.5, 0.0, 4.5] {
                painter.circle_filled(p(x, 0.0), 1.3 * scale, color);
            }
        }
        Icon::ChevronLeft => {
            painter.line_segment([p(2.0, -4.8), p(-2.8, 0.0)], stroke);
            painter.line_segment([p(-2.8, 0.0), p(2.0, 4.8)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([p(-2.0, -4.8), p(2.8, 0.0)], stroke);
            painter.line_segment([p(2.8, 0.0), p(-2.0, 4.8)], stroke);
        }
        Icon::Download => {
            painter.line_segment([p(0.0, -5.5), p(0.0, 2.2)], stroke);
            painter.line_segment([p(-3.2, -0.8), p(0.0, 2.5)], stroke);
            painter.line_segment([p(3.2, -0.8), p(0.0, 2.5)], stroke);
            painter.line_segment([p(-5.5, 4.0), p(-5.5, 5.6)], stroke);
            painter.line_segment([p(-5.5, 5.6), p(5.5, 5.6)], stroke);
            painter.line_segment([p(5.5, 4.0), p(5.5, 5.6)], stroke);
        }
        Icon::Trash => {
            painter.line_segment([p(-5.5, -3.5), p(5.5, -3.5)], stroke);
            painter.line_segment([p(-2.0, -5.5), p(2.0, -5.5)], stroke);
            painter.rect_stroke(
                egui::Rect::from_min_max(p(-4.0, -3.5), p(4.0, 5.5)),
                1.0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn icon_btn(
    ui: &mut egui::Ui,
    icon: Icon,
    text: &str,
    enabled: bool,
    style: BtnStyle,
    min_width: f32,
    min_height: f32,
    font_size: f32,
) -> egui::Response {
    let font = egui::FontId::new(font_size, egui::FontFamily::Proportional);
    let fg = match style {
        BtnStyle::Primary => {
            if enabled {
                egui::Color32::WHITE
            } else if is_dark() {
                egui::Color32::from_rgb(0x64, 0x74, 0x8B)
            } else {
                egui::Color32::from_rgb(0x94, 0xA3, 0xB8)
            }
        }
        BtnStyle::Danger => error(),
        BtnStyle::DarkGhost => {
            if enabled {
                egui::Color32::from_rgb(0xE2, 0xE8, 0xF0)
            } else {
                egui::Color32::from_rgb(0x5B, 0x67, 0x78)
            }
        }
        BtnStyle::Secondary | BtnStyle::Ghost => {
            if enabled {
                text_color()
            } else {
                muted()
            }
        }
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_w = if icon == Icon::None { 0.0 } else { 14.0 };
    let gap = if icon == Icon::None || text.is_empty() {
        0.0
    } else {
        5.0
    };
    let pad_x = match style {
        BtnStyle::Ghost | BtnStyle::DarkGhost => 7.0,
        _ => 11.0,
    };
    let content_w = icon_w + gap + galley.size().x;
    let desired = egui::vec2(
        (content_w + pad_x * 2.0).max(min_width),
        min_height.max(24.0),
    );
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    };
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let fill = match style {
            BtnStyle::Primary => {
                if !enabled {
                    if is_dark() {
                        egui::Color32::from_rgb(0x23, 0x2D, 0x3A)
                    } else {
                        egui::Color32::from_rgb(0xE2, 0xE8, 0xF0)
                    }
                } else if hovered {
                    primary_hover()
                } else {
                    primary()
                }
            }
            BtnStyle::Secondary => {
                if hovered {
                    soft_blue_bg()
                } else {
                    surface_alt()
                }
            }
            BtnStyle::Danger => {
                if hovered {
                    if is_dark() {
                        egui::Color32::from_rgb(0x3E, 0x1E, 0x22)
                    } else {
                        egui::Color32::from_rgb(0xFE, 0xE2, 0xE2)
                    }
                } else if is_dark() {
                    egui::Color32::from_rgb(0x2B, 0x17, 0x1A)
                } else {
                    egui::Color32::from_rgb(0xFE, 0xF2, 0xF2)
                }
            }
            BtnStyle::Ghost => {
                if hovered {
                    soft_blue_bg()
                } else {
                    egui::Color32::TRANSPARENT
                }
            }
            BtnStyle::DarkGhost => {
                if hovered {
                    egui::Color32::from_rgb(0x25, 0x30, 0x40)
                } else {
                    egui::Color32::from_rgb(0x1B, 0x23, 0x2E)
                }
            }
        };
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(6), fill);
        if matches!(style, BtnStyle::Secondary | BtnStyle::Danger | BtnStyle::DarkGhost) {
            let stroke_color = if style == BtnStyle::DarkGhost {
                egui::Color32::from_rgb(0x2E, 0x3B, 0x4E)
            } else if hovered {
                primary()
            } else if style == BtnStyle::Danger {
                if is_dark() {
                    egui::Color32::from_rgb(0x7F, 0x1D, 0x1D)
                } else {
                    egui::Color32::from_rgb(0xFE, 0xCA, 0xCA)
                }
            } else {
                input_border()
            };
            painter.rect_stroke(
                rect,
                egui::CornerRadius::same(6),
                egui::Stroke::new(1.0_f32, stroke_color),
                egui::StrokeKind::Inside,
            );
        }
        let start_x = rect.center().x - content_w / 2.0;
        if icon != Icon::None {
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(start_x + icon_w / 2.0, rect.center().y),
                egui::vec2(icon_w, icon_w),
            );
            paint_icon(painter, icon, icon_rect, fg);
        }
        painter.galley(
            egui::pos2(
                start_x + icon_w + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            fg,
        );
    }
    response
}

fn draw_badge(ui: &mut egui::Ui, text: &str, fg: egui::Color32) -> egui::Response {
    let bg_fill = egui::Color32::from_rgba_unmultiplied(fg.r(), fg.g(), fg.b(), 34);
    let font = egui::FontId::new(10.5, egui::FontFamily::Proportional);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let desired = egui::vec2(galley.size().x + 10.0, 18.0);
    let (rect, resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter()
            .rect_filled(rect, egui::CornerRadius::same(4), bg_fill);
        ui.painter().galley(
            egui::pos2(rect.min.x + 5.0, rect.center().y - galley.size().y / 2.0),
            galley,
            fg,
        );
    }
    resp
}

fn section_heading(ui: &mut egui::Ui, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(11.0)
            .strong()
            .color(muted()),
    );
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(11.5).color(muted()));
}

// ------------------------- App Core -------------------------

impl TifToAviApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);
        let config = load_config(None);
        set_dark_mode(config.dark_mode);
        configure_style(&cc.egui_ctx);
        let (scan_tx, scan_rx) = mpsc::channel();

        let mut app = Self {
            default_fps_text: format_fps_value(config.fps),
            default_codec: config.codec.clone(),
            default_resize: config.resize_to_first,
            default_verify: config.verify_output,
            batch_output_dir: config.batch_output_dir.clone(),
            items: Vec::new(),
            next_item_id: 1,
            selected_id: None,
            sidebar_open: false,
            inspector_open: true,
            preview_item_id: None,
            preview_index: 0,
            preview_texture: None,
            preview_loading: false,
            preview_error: None,
            preview_request_token: 0,
            preview_cache: HashMap::new(),
            preview_cache_order: VecDeque::new(),
            pending_preview: None,
            scan_token: 0,
            importing: false,
            scan_tx,
            scan_rx,
            running: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            worker: None,
            job_start: None,
            progress: 0.0,
            progress_text: String::new(),
            outcome: None,
            log_entries: Vec::new(),
            log_open: false,
            log_filter: LogFilter::All,
            dialog: None,
            settings_open: false,
            enlarge_preview: false,
            allow_close: false,
            drag_hover: false,
            config,
        };
        app.load_initial_state();
        app
    }

    fn load_initial_state(&mut self) {
        let last_input = self.config.input_folder.trim().to_string();
        if !last_input.is_empty() && Path::new(&last_input).is_dir() {
            self.add_or_select_folder(PathBuf::from(last_input), None, true);
        }
    }

    fn append_log(&mut self, level: &str, message: &str) {
        let tag = match level {
            "INFO" | "WARN" | "ERROR" | "SUCCESS" => level,
            _ => "INFO",
        };
        if tag == "ERROR" {
            self.log_open = true;
        }
        self.log_entries.push(LogEntry {
            time: Local::now().format("%H:%M:%S").to_string(),
            level: tag.to_string(),
            message: message.to_string(),
        });
    }

    fn show_dialog(&mut self, kind: DialogKind, title: &str, message: &str) {
        self.dialog = Some(Dialog {
            kind,
            title: title.to_string(),
            message: message.to_string(),
        });
    }

    fn selected_item(&self) -> Option<&QueueItem> {
        let id = self.selected_id?;
        self.items.iter().find(|i| i.id == id)
    }

    fn selected_item_index(&self) -> Option<usize> {
        let id = self.selected_id?;
        self.items.iter().position(|i| i.id == id)
    }

    fn compute_output_path(&self, folder: &Path, explicit_out_dir: Option<&Path>) -> String {
        let folder_name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("sequence");
        if let Some(dir) = explicit_out_dir {
            if !dir.as_os_str().is_empty() {
                return dir
                    .join(format!("{folder_name}_output_video.avi"))
                    .to_string_lossy()
                    .to_string();
            }
        }
        if !self.config.output_folder.is_empty()
            && Path::new(&self.config.output_folder).is_dir()
            && explicit_out_dir.is_none()
        {
            return Path::new(&self.config.output_folder)
                .join(format!("{folder_name}_output_video.avi"))
                .to_string_lossy()
                .to_string();
        }
        suggest_output_path(folder).to_string_lossy().to_string()
    }

    /// Add a sequence folder to the queue (or select it if already present) and trigger async scan.
    fn add_or_select_folder(
        &mut self,
        folder: PathBuf,
        explicit_out_dir: Option<&Path>,
        silent: bool,
    ) -> u64 {
        if let Some(existing) = self.items.iter().find(|i| i.folder_path == folder) {
            let id = existing.id;
            self.select_item(id);
            return id;
        }
        let id = self.next_item_id;
        self.next_item_id += 1;
        let folder_name = folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("sequence")
            .to_string();
        let output_video = self.compute_output_path(&folder, explicit_out_dir);
        self.items.push(QueueItem {
            id,
            folder_path: folder,
            folder_name,
            prefix: String::new(),
            output_video,
            fps_text: self.default_fps_text.clone(),
            codec: self.default_codec.clone(),
            resize_to_first: self.default_resize,
            verify_output: self.default_verify,
            checked: true,
            scan: None,
            scanning: true,
            scan_error: None,
            status: ItemStatus::Idle,
        });
        if self.items.len() > 1 {
            self.sidebar_open = true;
        }
        if self.selected_id.is_none() || self.items.len() == 1 {
            self.select_item(id);
        }
        self.outcome = None;
        self.request_item_scan(id, true, silent);
        id
    }

    /// Smartly import a folder: if it directly contains TIFs, add it; otherwise scan immediate subfolders.
    fn import_folder_smart(&mut self, dir: PathBuf) {
        if self.running || !dir.is_dir() {
            return;
        }
        // Quick check for direct .tif/.tiff files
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
            let id = self.add_or_select_folder(dir.clone(), None, false);
            self.select_item(id);
            self.config.input_folder = dir.to_string_lossy().to_string();
            save_config(&self.config, None);
            return;
        }

        // Otherwise scan immediate subdirectories asynchronously
        self.scan_token += 1;
        let token = self.scan_token;
        self.importing = true;
        self.outcome = None;
        let tx = self.scan_tx.clone();
        let root_clone = dir.clone();
        let out_dir = if self.batch_output_dir.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.batch_output_dir.trim()))
        };
        thread::spawn(move || {
            let subfolders = scan_batch_root(&root_clone, out_dir.as_deref())
                .map(|list| list.into_iter().map(|b| b.folder_path).collect())
                .map_err(|e| e.to_string());
            let _ = tx.send(ScanMsg::SmartImport {
                token,
                root: root_clone,
                subfolders,
            });
        });
    }

    fn request_item_scan(&mut self, item_id: u64, force_auto_prefix: bool, silent: bool) {
        let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) else {
            return;
        };
        let folder = item.folder_path.clone();
        let raw_prefix = item.prefix.trim().to_string();
        let prefix_arg: Option<String> = if force_auto_prefix || raw_prefix.is_empty() {
            None
        } else if raw_prefix == ALL_PREFIX_LABEL {
            Some(String::new())
        } else {
            Some(raw_prefix)
        };
        item.scanning = true;
        item.scan_error = None;
        let tx = self.scan_tx.clone();
        thread::spawn(move || {
            let result =
                scan_tif_folder(&folder, prefix_arg.as_deref()).map_err(|e| e.to_string());
            let _ = tx.send(ScanMsg::ItemScanned {
                item_id,
                force_auto_prefix,
                silent,
                result,
            });
        });
    }

    fn select_item(&mut self, item_id: u64) {
        if self.selected_id == Some(item_id) && self.preview_item_id == Some(item_id) {
            return;
        }
        self.selected_id = Some(item_id);
        self.preview_item_id = Some(item_id);
        self.preview_index = 0;
        self.preview_error = None;
        self.pending_preview = None;
        self.preview_request_token += 1;
        if let Some(tex) = self.preview_cache.get(&(item_id, 0)) {
            self.preview_texture = Some(tex.clone());
            self.preview_loading = false;
        } else {
            self.preview_texture = None;
            let has_scan = self
                .items
                .iter()
                .find(|i| i.id == item_id)
                .and_then(|i| i.scan.as_ref())
                .map(|s| !s.frames.is_empty())
                .unwrap_or(false);
            if has_scan {
                self.request_preview_frame(item_id, 0);
            } else {
                self.preview_loading = false;
            }
        }
    }

    fn insert_preview_cache(&mut self, key: (u64, usize), texture: egui::TextureHandle) {
        if !self.preview_cache.contains_key(&key) {
            self.preview_cache_order.push_back(key);
        }
        self.preview_cache.insert(key, texture);
        while self.preview_cache_order.len() > 10 {
            if let Some(old) = self.preview_cache_order.pop_front() {
                if self.preview_item_id == Some(old.0) && self.preview_index == old.1 {
                    self.preview_cache_order.push_back(old);
                    break;
                }
                self.preview_cache.remove(&old);
            }
        }
    }

    fn request_preview_frame(&mut self, item_id: u64, index: usize) {
        let Some(item) = self.items.iter().find(|i| i.id == item_id) else {
            return;
        };
        let Some(scan) = &item.scan else {
            return;
        };
        let Some(frame) = scan.frames.get(index) else {
            return;
        };
        let path = frame.filepath.clone();
        self.preview_request_token += 1;
        let token = self.preview_request_token;
        self.preview_loading = true;
        let tx = self.scan_tx.clone();
        thread::spawn(move || {
            let result = read_preview_rgba(&path, (1080, 720)).map_err(|e| e.to_string());
            let _ = tx.send(ScanMsg::FramePreview {
                token,
                item_id,
                index,
                result,
            });
        });
    }

    fn schedule_preview_frame(&mut self, index: usize) {
        let Some(item_id) = self.selected_id else {
            return;
        };
        let count = self
            .items
            .iter()
            .find(|i| i.id == item_id)
            .and_then(|i| i.scan.as_ref())
            .map(|s| s.frames.len())
            .unwrap_or(0);
        if count == 0 {
            return;
        }
        let index = index.min(count - 1);
        self.preview_index = index;
        self.pending_preview = None;
        self.preview_request_token += 1;
        if let Some(texture) = self.preview_cache.get(&(item_id, index)) {
            self.preview_texture = Some(texture.clone());
            self.preview_loading = false;
            self.preview_error = None;
        } else {
            self.preview_loading = true;
            self.pending_preview = Some((item_id, index, Instant::now()));
        }
    }

    fn step_preview_frame(&mut self, delta: i64) {
        let count = self
            .selected_item()
            .and_then(|i| i.scan.as_ref())
            .map(|s| s.frames.len())
            .unwrap_or(0);
        if count == 0 {
            return;
        }
        let next = (self.preview_index as i64 + delta).clamp(0, count as i64 - 1) as usize;
        if next != self.preview_index {
            self.schedule_preview_frame(next);
        }
    }

    // ------------------------- File Dialogs -------------------------

    fn browse_add_folder(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择 TIF 序列文件夹或批量根目录");
        let initial = self
            .selected_item()
            .map(|i| i.folder_path.clone())
            .or_else(|| {
                let p = PathBuf::from(self.config.input_folder.trim());
                if p.is_dir() {
                    Some(p)
                } else {
                    None
                }
            });
        if let Some(dir) = initial {
            if dir.is_dir() {
                dialog = dialog.set_directory(dir);
            }
        }
        if let Some(chosen) = dialog.pick_folder() {
            self.import_folder_smart(chosen);
        }
    }

    fn browse_output_video_for_selected(&mut self) {
        let Some(idx) = self.selected_item_index() else {
            return;
        };
        let current = self.items[idx].output_video.trim().to_string();
        let folder = self.items[idx].folder_path.clone();
        let mut dialog = rfd::FileDialog::new()
            .set_title("保存 AVI 视频文件")
            .add_filter("AVI 视频文件", &["avi"])
            .add_filter("所有文件", &["*"]);
        let initial_dir = if !current.is_empty() {
            Path::new(&current).parent().map(|p| p.to_path_buf())
        } else {
            folder.parent().map(|p| p.to_path_buf())
        };
        if let Some(dir) = initial_dir {
            if dir.is_dir() {
                dialog = dialog.set_directory(dir);
            }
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
            self.items[idx].output_video = chosen.to_string_lossy().to_string();
            self.outcome = None;
        }
    }

    fn browse_batch_output_dir(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title("选择批量默认输出目录");
        if !self.batch_output_dir.trim().is_empty() && Path::new(self.batch_output_dir.trim()).is_dir() {
            dialog = dialog.set_directory(self.batch_output_dir.trim());
        }
        if let Some(chosen) = dialog.pick_folder() {
            self.batch_output_dir = chosen.to_string_lossy().to_string();
            self.config.batch_output_dir = self.batch_output_dir.clone();
            save_config(&self.config, None);
        }
    }

    fn apply_selected_settings_to_all(&mut self) {
        let Some(sel) = self.selected_item().cloned() else {
            return;
        };
        for item in &mut self.items {
            item.fps_text = sel.fps_text.clone();
            item.codec = sel.codec.clone();
            item.resize_to_first = sel.resize_to_first;
            item.verify_output = sel.verify_output;
        }
        self.default_fps_text = sel.fps_text;
        self.default_codec = sel.codec;
        self.default_resize = sel.resize_to_first;
        self.default_verify = sel.verify_output;
        self.outcome = None;
        self.append_log("INFO", "已将当前序列的帧率、编码与校验设置应用到队列全部项目");
    }

    // ------------------------- Polling -------------------------

    fn poll_scans(&mut self, ctx: &egui::Context) {
        let mut msgs = Vec::new();
        while let Ok(m) = self.scan_rx.try_recv() {
            msgs.push(m);
        }
        for msg in msgs {
            match msg {
                ScanMsg::SmartImport {
                    token,
                    root,
                    subfolders,
                } => {
                    if token != self.scan_token {
                        continue;
                    }
                    self.importing = false;
                    match subfolders {
                        Ok(paths) if !paths.is_empty() => {
                            let out_dir = if self.batch_output_dir.trim().is_empty() {
                                Some(root.clone())
                            } else {
                                Some(PathBuf::from(self.batch_output_dir.trim()))
                            };
                            let mut first_id = None;
                            for p in paths {
                                let id = self.add_or_select_folder(p, out_dir.as_deref(), true);
                                if first_id.is_none() {
                                    first_id = Some(id);
                                }
                            }
                            self.sidebar_open = true;
                            if let Some(id) = first_id {
                                self.select_item(id);
                            }
                            self.config.batch_root = root.to_string_lossy().to_string();
                            save_config(&self.config, None);
                            self.append_log(
                                "INFO",
                                &format!("已从 {} 导入 {} 个子序列到队列", root.display(), self.items.len()),
                            );
                        }
                        Ok(_) => {
                            self.append_log(
                                "WARN",
                                &format!("目录 {} 下未找到 .tif/.tiff 序列或含序列的子文件夹", root.display()),
                            );
                            self.show_dialog(
                                DialogKind::Warn,
                                "未找到 TIF 序列",
                                &format!("目录 {} 及其直接子文件夹下未发现 .tif/.tiff 文件。", root.display()),
                            );
                        }
                        Err(err) => {
                            self.append_log("ERROR", &format!("目录扫描失败: {err}"));
                            self.show_dialog(DialogKind::Error, "扫描失败", &err);
                        }
                    }
                }
                ScanMsg::ItemScanned {
                    item_id,
                    force_auto_prefix,
                    silent,
                    result,
                } => {
                    let Some(idx) = self.items.iter().position(|i| i.id == item_id) else {
                        continue;
                    };
                    self.items[idx].scanning = false;
                    match result {
                        Ok(scan) => {
                            if force_auto_prefix || self.items[idx].prefix.trim().is_empty() {
                                self.items[idx].prefix = if scan.prefix.is_empty() {
                                    ALL_PREFIX_LABEL.to_string()
                                } else {
                                    scan.prefix.clone()
                                };
                            }
                            self.items[idx].scan_error = None;
                            if !silent {
                                let disp = if scan.prefix.is_empty() {
                                    "全部"
                                } else {
                                    scan.prefix.as_str()
                                };
                                self.append_log(
                                    "INFO",
                                    &format!(
                                        "[{}] 扫描完成: {} 帧 | 前缀 '{}' | {}×{}",
                                        self.items[idx].folder_name,
                                        scan.frames.len(),
                                        disp,
                                        scan.width,
                                        scan.height
                                    ),
                                );
                            }
                            self.items[idx].scan = Some(scan);
                            if self.selected_id == Some(item_id) {
                                // Invalidate stale cached frames for this item
                                self.preview_cache.retain(|&(id, _), _| id != item_id);
                                self.preview_cache_order.retain(|&(id, _)| id != item_id);
                                self.preview_index = 0;
                                self.preview_texture = None;
                                self.preview_error = None;
                                self.request_preview_frame(item_id, 0);
                            }
                        }
                        Err(err) => {
                            self.items[idx].scan = None;
                            self.items[idx].scan_error = Some(err.clone());
                            if self.selected_id == Some(item_id) {
                                self.preview_texture = None;
                                self.preview_error = Some(err.clone());
                            }
                            if !silent {
                                self.append_log(
                                    "ERROR",
                                    &format!("[{}] 扫描失败: {err}", self.items[idx].folder_name),
                                );
                            }
                        }
                    }
                }
                ScanMsg::FramePreview {
                    token,
                    item_id,
                    index,
                    result,
                } => {
                    if token != self.preview_request_token || self.selected_id != Some(item_id) {
                        continue;
                    }
                    self.preview_loading = false;
                    match result {
                        Ok((w, h, rgba)) => {
                            let img = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            );
                            let tex = ctx.load_texture(
                                format!("vp_{item_id}_{index}_{token}"),
                                img,
                                egui::TextureOptions::LINEAR,
                            );
                            self.insert_preview_cache((item_id, index), tex.clone());
                            self.preview_texture = Some(tex);
                            self.preview_error = None;
                        }
                        Err(msg) => {
                            self.preview_error = Some(format!("第 {} 帧预览失败: {msg}", index + 1));
                        }
                    }
                }
            }
        }
    }

    fn poll_worker(&mut self) {
        let mut msgs = Vec::new();
        if let Some(rx) = &self.rx {
            while let Ok(m) = rx.try_recv() {
                msgs.push(m);
            }
        }
        for msg in msgs {
            match msg {
                WorkerMsg::Log { level, message } => self.append_log(&level, &message),
                WorkerMsg::ItemStatus { item_id, status } => {
                    if let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) {
                        item.status = status;
                    }
                }
                WorkerMsg::Progress {
                    item_id,
                    job_index,
                    total_jobs,
                    current,
                    total,
                    label,
                } => {
                    let frac = if total > 0 {
                        current as f64 / total as f64
                    } else {
                        0.0
                    };
                    let overall = if total_jobs > 0 {
                        ((job_index.saturating_sub(1) as f64 + frac) / total_jobs as f64) * 100.0
                    } else {
                        0.0
                    };
                    let elapsed = self
                        .job_start
                        .map(|t| t.elapsed().as_secs_f64())
                        .unwrap_or(0.0);
                    let eta = if overall > 1.0 {
                        elapsed * (100.0 - overall) / overall
                    } else {
                        0.0
                    };
                    self.progress = overall as f32;
                    if total_jobs == 1 {
                        self.progress_text = format!(
                            "{current}/{total} 帧 · 已用 {} · 剩余约 {} · {label}",
                            format_duration(elapsed),
                            format_duration(eta)
                        );
                    } else {
                        self.progress_text = format!(
                            "队列 {job_index}/{total_jobs} · {current}/{total} 帧 · 剩余约 {} · {label}",
                            format_duration(eta)
                        );
                    }
                    if let Some(item) = self.items.iter_mut().find(|i| i.id == item_id) {
                        item.status = ItemStatus::Running((frac * 100.0) as f32);
                    }
                }
                WorkerMsg::JobFinished {
                    succeeded,
                    failed,
                    total_jobs,
                    last_video,
                    last_dir,
                    detail,
                } => {
                    self.finish_worker();
                    self.progress = 100.0;
                    if failed > 0 {
                        self.log_open = true;
                    }
                    self.outcome = Some(Outcome {
                        succeeded,
                        failed,
                        total_jobs,
                        last_video,
                        last_dir,
                        detail,
                    });
                }
                WorkerMsg::Cancelled(msg) => {
                    self.finish_worker();
                    self.append_log("WARN", &msg);
                    self.outcome = None;
                    self.progress_text.clear();
                }
            }
        }
    }

    // ------------------------- Conversion Execution -------------------------

    fn start_export(&mut self, retry_failed_only: bool) {
        if self.running {
            return;
        }
        let target_ids: Vec<u64> = self
            .items
            .iter()
            .filter(|item| {
                if retry_failed_only {
                    matches!(item.status, ItemStatus::Failed(_))
                } else {
                    item.checked && item.scan.is_some()
                }
            })
            .map(|i| i.id)
            .collect();

        if target_ids.is_empty() {
            self.show_dialog(
                DialogKind::Warn,
                "没有可导出的序列",
                if retry_failed_only {
                    "当前队列中没有失败的任务。"
                } else {
                    "请先添加并勾选至少一个有效的 TIF 图像序列。"
                },
            );
            return;
        }

        let mut jobs: Vec<(u64, String, ConversionOptions)> = Vec::new();
        for id in &target_ids {
            let Some(pos) = self.items.iter().position(|i| i.id == *id) else {
                continue;
            };
            let folder_name = self.items[pos].folder_name.clone();
            let fps = match parse_fps(&self.items[pos].fps_text) {
                Ok(v) => v,
                Err(e) => {
                    self.show_dialog(
                        DialogKind::Warn,
                        "参数错误",
                        &format!("[{folder_name}] {e}"),
                    );
                    return;
                }
            };
            let item = &mut self.items[pos];
            let mut out = item.output_video.trim().to_string();
            if out.is_empty() {
                out = suggest_output_path(&item.folder_path)
                    .to_string_lossy()
                    .to_string();
            }
            if !out.to_lowercase().ends_with(".avi") {
                out.push_str(".avi");
            }
            item.output_video = out.clone();
            item.status = ItemStatus::Queued;
            let opts = ConversionOptions {
                input_folder: item.folder_path.to_string_lossy().to_string(),
                output_video: out,
                prefix: item.effective_prefix(),
                fps,
                codec: item.effective_codec(),
                resize_to_first: item.resize_to_first,
                verify_output: item.verify_output,
            };
            jobs.push((*id, item.folder_name.clone(), opts));
        }

        // Persist last used parameters
        if let Some((_, _, first_opts)) = jobs.first() {
            self.config.input_folder = first_opts.input_folder.clone();
            if let Some(parent) = Path::new(&first_opts.output_video).parent() {
                self.config.output_folder = parent.to_string_lossy().to_string();
            }
            self.config.fps = first_opts.fps;
            self.config.codec = first_opts.codec.clone();
            self.config.resize_to_first = first_opts.resize_to_first;
            self.config.verify_output = first_opts.verify_output;
            save_config(&self.config, None);
        }

        let total_jobs = jobs.len();
        self.cancel_flag.store(false, Ordering::SeqCst);
        self.running = true;
        self.progress = 0.0;
        self.progress_text = format!("准备导出 {total_jobs} 个序列...");
        self.job_start = Some(Instant::now());
        self.outcome = None;

        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let cancel = self.cancel_flag.clone();

        let handle = thread::spawn(move || {
            let mut succeeded = 0usize;
            let mut failed = 0usize;
            let mut last_video = String::new();
            let mut last_dir = String::new();
            let mut summary_lines: Vec<String> = Vec::new();

            for (pos, (item_id, name, options)) in jobs.into_iter().enumerate() {
                let job_index = pos + 1;
                if cancel.load(Ordering::SeqCst) {
                    let _ = tx.send(WorkerMsg::ItemStatus {
                        item_id,
                        status: ItemStatus::Cancelled,
                    });
                    let _ = tx.send(WorkerMsg::Cancelled("导出已被用户取消".to_string()));
                    return;
                }
                let _ = tx.send(WorkerMsg::ItemStatus {
                    item_id,
                    status: ItemStatus::Running(0.0),
                });
                let _ = tx.send(WorkerMsg::Log {
                    level: "INFO".to_string(),
                    message: format!("=== 开始导出 ({job_index}/{total_jobs}): {name} ==="),
                });

                let tx_log = tx.clone();
                let log_cb = move |level: &str, message: &str| {
                    let _ = tx_log.send(WorkerMsg::Log {
                        level: level.to_string(),
                        message: message.to_string(),
                    });
                };
                let tx_prog = tx.clone();
                let name_clone = name.clone();
                let prog_cb = move |current: usize, total: usize, filename: &str| {
                    let _ = tx_prog.send(WorkerMsg::Progress {
                        item_id,
                        job_index,
                        total_jobs,
                        current,
                        total,
                        label: format!("{name_clone} / {filename}"),
                    });
                };

                match convert_tif_to_avi(&options, prog_cb, log_cb, Some(cancel.clone())) {
                    Ok(res) => {
                        succeeded += 1;
                        last_video = res.output_video.clone();
                        last_dir = Path::new(&res.output_video)
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_default();
                        summary_lines.push(format!(
                            "✓ {name}: {} 帧（跳过 {}）· {}×{} · {} FPS · {} · {:.2} MB\n  → {}",
                            res.added_frames,
                            res.skipped_frames,
                            res.width,
                            res.height,
                            format_fps_value(res.fps),
                            res.codec_used,
                            res.file_size_bytes as f64 / (1024.0 * 1024.0),
                            res.output_video
                        ));
                        let _ = tx.send(WorkerMsg::ItemStatus {
                            item_id,
                            status: ItemStatus::Done(res),
                        });
                    }
                    Err(ConvertError::Cancelled(_)) => {
                        let _ = tx.send(WorkerMsg::ItemStatus {
                            item_id,
                            status: ItemStatus::Cancelled,
                        });
                        let _ = tx.send(WorkerMsg::Cancelled("导出已被用户取消".to_string()));
                        return;
                    }
                    Err(err) => {
                        failed += 1;
                        let msg = err.to_string();
                        summary_lines.push(format!("✗ {name}: 失败 - {msg}"));
                        let _ = tx.send(WorkerMsg::ItemStatus {
                            item_id,
                            status: ItemStatus::Failed(msg.clone()),
                        });
                        let _ = tx.send(WorkerMsg::Log {
                            level: "ERROR".to_string(),
                            message: format!("[{name}] 导出失败: {msg}"),
                        });
                    }
                }
            }

            let detail = summary_lines.join("\n\n");
            let _ = tx.send(WorkerMsg::JobFinished {
                succeeded,
                failed,
                total_jobs,
                last_video,
                last_dir,
                detail,
            });
        });

        self.worker = Some(handle);
    }

    fn cancel_export(&mut self) {
        if !self.running {
            return;
        }
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.progress_text = "正在取消，等待当前帧安全退出...".to_string();
        self.append_log("WARN", "已请求取消导出，正在清理临时文件...");
    }

    fn finish_worker(&mut self) {
        self.running = false;
        self.rx = None;
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }

    fn export_log(&mut self) {
        if self.log_entries.is_empty() {
            self.show_dialog(DialogKind::Info, "提示", "当前日志为空，无需导出。");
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
        if let Some(path) = rfd::FileDialog::new()
            .set_title("导出运行日志")
            .add_filter("文本文件", &["txt"])
            .add_filter("所有文件", &["*"])
            .set_file_name(default_name)
            .save_file()
        {
            match fs::write(&path, content) {
                Ok(()) => self.append_log("INFO", &format!("日志已导出至: {}", path.display())),
                Err(err) => {
                    self.show_dialog(DialogKind::Error, "导出失败", &format!("无法写入日志: {err}"))
                }
            }
        }
    }

    fn reset_defaults(&mut self) {
        let d = AppConfig::default();
        self.default_fps_text = format_fps_value(d.fps);
        self.default_codec = d.codec.clone();
        self.default_resize = d.resize_to_first;
        self.default_verify = d.verify_output;
        self.batch_output_dir.clear();
        self.config.fps = d.fps;
        self.config.codec = d.codec;
        self.config.resize_to_first = d.resize_to_first;
        self.config.verify_output = d.verify_output;
        self.config.batch_output_dir.clear();
        save_config(&self.config, None);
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
                    path
                } else {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
                };
                if dir.is_dir() {
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            if path.is_file() {
                let _ = std::process::Command::new("open").arg("-R").arg(&path).spawn();
            } else {
                let dir = if path.is_dir() {
                    path
                } else {
                    path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
                };
                if dir.is_dir() {
                    let _ = std::process::Command::new("open").arg(dir).spawn();
                }
            }
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            let dir = if path.is_dir() {
                path
            } else {
                path.parent().map(|p| p.to_path_buf()).unwrap_or(path)
            };
            if dir.is_dir() {
                let _ = std::process::Command::new("xdg-open").arg(dir).spawn();
            }
        }
    }

    fn play_video(path_str: &str) -> Result<(), String> {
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

    // ------------------------- Pane 1: Unified Header Bar -------------------------

    fn draw_header_bar(&mut self, ui: &mut egui::Ui) {
        let mut add_folder = false;
        ui.horizontal(|ui| {
            // Left: sidebar toggle + add directory
            let queue_label = if self.items.is_empty() {
                "队列".to_string()
            } else {
                format!("队列 ({})", self.items.len())
            };
            let sb_style = if self.sidebar_open {
                BtnStyle::Secondary
            } else {
                BtnStyle::Ghost
            };
            if icon_btn(ui, Icon::Sidebar, &queue_label, true, sb_style, 0.0, 28.0, 12.5)
                .on_hover_text("显示/隐藏左侧输入队列")
                .clicked()
            {
                self.sidebar_open = !self.sidebar_open;
            }
            if icon_btn(
                ui,
                Icon::Plus,
                "添加目录",
                !self.running,
                BtnStyle::Secondary,
                0.0,
                28.0,
                12.5,
            )
            .on_hover_text("选择单个 TIF 序列文件夹，或包含多个序列子文件夹的根目录 (Ctrl/Cmd+O)")
            .clicked()
            {
                add_folder = true;
            }

            ui.add_space(12.0);
            ui.label(
                egui::RichText::new("TIF → AVI")
                    .size(14.5)
                    .strong()
                    .color(text_color()),
            );

            // Center status pill
            let pill_text = if self.importing {
                "正在扫描目录...".to_string()
            } else if let Some(item) = self.selected_item() {
                if self.items.len() > 1 {
                    format!("{} 个序列 · {}", self.items.len(), item.folder_name)
                } else {
                    item.folder_name.clone()
                }
            } else {
                "未载入序列".to_string()
            };
            let pill_bg = surface_alt();
            egui::Frame::new()
                .fill(pill_bg)
                .stroke(egui::Stroke::new(1.0_f32, border()))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(8, 2))
                .show(ui, |ui| {
                    ui.label(egui::RichText::new(pill_text).size(11.5).color(muted()));
                });

            // Right: inspector toggle + theme + settings
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_btn(ui, Icon::Settings, "设置", true, BtnStyle::Ghost, 0.0, 28.0, 12.5)
                    .clicked()
                {
                    self.settings_open = true;
                }
                let theme_label = if is_dark() { "浅色" } else { "深色" };
                if icon_btn(ui, Icon::None, theme_label, true, BtnStyle::Ghost, 0.0, 28.0, 12.5)
                    .clicked()
                {
                    let next = !is_dark();
                    self.config.dark_mode = next;
                    set_dark_mode(next);
                    configure_style(ui.ctx());
                    save_config(&self.config, None);
                    ui.ctx().request_repaint();
                }
                let insp_style = if self.inspector_open {
                    BtnStyle::Secondary
                } else {
                    BtnStyle::Ghost
                };
                if icon_btn(
                    ui,
                    Icon::Inspector,
                    "检查器",
                    true,
                    insp_style,
                    0.0,
                    28.0,
                    12.5,
                )
                .on_hover_text("显示/隐藏右侧输出设置检查器")
                .clicked()
                {
                    self.inspector_open = !self.inspector_open;
                }
            });
        });

        if add_folder {
            self.browse_add_folder();
        }
    }

    // ------------------------- Pane 2: Left Queue Sidebar -------------------------

    fn draw_queue_sidebar(&mut self, ui: &mut egui::Ui) {
        let mut select_id: Option<u64> = None;
        let mut toggle_check: Option<u64> = None;
        let mut rescan_all = false;
        let mut select_all = false;
        let mut remove_checked = false;
        let mut clear_done = false;

        // Pane header
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(format!("输入队列 ({})", self.items.len()))
                    .size(11.5)
                    .strong()
                    .color(muted()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_btn(
                    ui,
                    Icon::Refresh,
                    "",
                    !self.running && !self.items.is_empty(),
                    BtnStyle::Ghost,
                    24.0,
                    24.0,
                    11.0,
                )
                .on_hover_text("重新扫描队列中的所有序列")
                .clicked()
                {
                    rescan_all = true;
                }
            });
        });
        ui.separator();

        // Queue list
        let list_h = (ui.available_height() - 36.0).max(80.0);
        egui::ScrollArea::vertical()
            .id_salt("queue_sidebar_scroll")
            .max_height(list_h)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.items.is_empty() {
                    ui.add_space(28.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new("暂无序列").size(12.5).color(muted()));
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new("点击「添加目录」或拖入文件夹")
                                .size(11.0)
                                .color(muted()),
                        );
                    });
                    return;
                }

                for item in &self.items {
                    let is_selected = self.selected_id == Some(item.id);
                    let card_fill = if is_selected {
                        soft_blue_bg()
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    let card_stroke = if is_selected {
                        egui::Stroke::new(1.0_f32, primary())
                    } else {
                        egui::Stroke::NONE
                    };

                    let frame_resp = egui::Frame::new()
                        .fill(card_fill)
                        .stroke(card_stroke)
                        .corner_radius(egui::CornerRadius::same(7))
                        .inner_margin(egui::Margin::symmetric(8, 7))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let mut checked = item.checked;
                                if ui
                                    .add_enabled(
                                        !self.running,
                                        egui::Checkbox::without_text(&mut checked),
                                    )
                                    .changed()
                                {
                                    toggle_check = Some(item.id);
                                }
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&item.folder_name)
                                            .size(12.5)
                                            .strong()
                                            .color(text_color()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(item.folder_path.display().to_string());

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if item.scanning {
                                            ui.spinner();
                                        } else {
                                            let (b_text, b_color, b_tip) = match &item.status {
                                                ItemStatus::Queued => {
                                                    ("排队中".to_string(), muted(), None)
                                                }
                                                ItemStatus::Running(pct) => (
                                                    format!("{pct:.0}%"),
                                                    primary(),
                                                    None,
                                                ),
                                                ItemStatus::Done(res) => (
                                                    "已完成".to_string(),
                                                    success(),
                                                    Some(format!(
                                                        "{} 帧 · {:.2} MB · {}",
                                                        res.added_frames,
                                                        res.file_size_bytes as f64
                                                            / (1024.0 * 1024.0),
                                                        res.output_video
                                                    )),
                                                ),
                                                ItemStatus::Failed(err) => (
                                                    "失败".to_string(),
                                                    error(),
                                                    Some(format!("失败原因：{err}")),
                                                ),
                                                ItemStatus::Cancelled => {
                                                    ("已取消".to_string(), muted(), None)
                                                }
                                                ItemStatus::Idle => {
                                                    if let Some(err) = &item.scan_error {
                                                        (
                                                            "无效".to_string(),
                                                            error(),
                                                            Some(err.clone()),
                                                        )
                                                    } else if let Some(s) = &item.scan {
                                                        if s.missing_indices_count > 0 {
                                                            (
                                                                format!(
                                                                    "跳号 {}",
                                                                    s.missing_indices_count
                                                                ),
                                                                warn(),
                                                                Some(format!(
                                                                    "索引 {} ~ {} 中缺失 {} 帧",
                                                                    s.start_index,
                                                                    s.end_index,
                                                                    s.missing_indices_count
                                                                )),
                                                            )
                                                        } else {
                                                            ("连续".to_string(), success(), None)
                                                        }
                                                    } else {
                                                        ("待扫描".to_string(), muted(), None)
                                                    }
                                                }
                                            };
                                            let badge_resp = draw_badge(ui, &b_text, b_color);
                                            if let Some(tip) = b_tip {
                                                badge_resp.on_hover_text(tip);
                                            }
                                        }
                                    },
                                );
                            });

                            // Metadata row
                            let meta = if let Some(s) = &item.scan {
                                format!("{} 帧 · {}×{}", s.frames.len(), s.width, s.height)
                            } else if item.scanning {
                                "正在扫描...".to_string()
                            } else {
                                "未检测到有效帧".to_string()
                            };
                            ui.label(
                                egui::RichText::new(meta)
                                    .monospace()
                                    .size(10.5)
                                    .color(muted()),
                            );

                            // Mini progress bar when running
                            if let ItemStatus::Running(pct) = item.status {
                                ui.add_space(2.0);
                                let w = ui.available_width();
                                let (bar_rect, _) =
                                    ui.allocate_exact_size(egui::vec2(w, 3.0), egui::Sense::hover());
                                ui.painter().rect_filled(bar_rect, 2.0, border());
                                let fill_w = (w * (pct / 100.0).clamp(0.0, 1.0)).max(2.0);
                                let fill_rect = egui::Rect::from_min_size(
                                    bar_rect.min,
                                    egui::vec2(fill_w, 3.0),
                                );
                                ui.painter().rect_filled(fill_rect, 2.0, primary());
                            }
                        });

                    if frame_resp.response.interact(egui::Sense::click()).clicked() {
                        select_id = Some(item.id);
                    }
                    ui.add_space(2.0);
                }
            });

        // Footer controls
        ui.separator();
        ui.horizontal(|ui| {
            let can_edit = !self.running && !self.items.is_empty();
            let all_checked = !self.items.is_empty() && self.items.iter().all(|i| i.checked);
            if icon_btn(
                ui,
                Icon::None,
                if all_checked { "取消全选" } else { "全选" },
                can_edit,
                BtnStyle::Ghost,
                0.0,
                24.0,
                11.5,
            )
            .clicked()
            {
                select_all = true;
            }
            if self
                .items
                .iter()
                .any(|i| matches!(i.status, ItemStatus::Done(_)))
                && icon_btn(ui, Icon::None, "清已完成", can_edit, BtnStyle::Ghost, 0.0, 24.0, 11.5)
                    .clicked()
            {
                clear_done = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let any_checked = self.items.iter().any(|i| i.checked);
                if icon_btn(
                    ui,
                    Icon::Trash,
                    "",
                    can_edit && any_checked,
                    BtnStyle::Ghost,
                    24.0,
                    24.0,
                    11.0,
                )
                .on_hover_text("移除已勾选序列")
                .clicked()
                {
                    remove_checked = true;
                }
            });
        });

        if let Some(id) = toggle_check {
            if let Some(item) = self.items.iter_mut().find(|i| i.id == id) {
                item.checked = !item.checked;
            }
        }
        if let Some(id) = select_id {
            self.select_item(id);
        }
        if rescan_all {
            let ids: Vec<u64> = self.items.iter().map(|i| i.id).collect();
            for id in ids {
                self.request_item_scan(id, false, true);
            }
        }
        if select_all {
            let all_checked = self.items.iter().all(|i| i.checked);
            for item in &mut self.items {
                item.checked = !all_checked;
            }
        }
        if clear_done {
            self.items
                .retain(|i| !matches!(i.status, ItemStatus::Done(_)));
            self.fix_selection_after_removal();
        }
        if remove_checked {
            self.items.retain(|i| !i.checked);
            self.outcome = None;
            self.fix_selection_after_removal();
        }
    }

    fn fix_selection_after_removal(&mut self) {
        let still_exists = self
            .selected_id
            .map(|id| self.items.iter().any(|i| i.id == id))
            .unwrap_or(false);
        if !still_exists {
            if let Some(first) = self.items.first().map(|i| i.id) {
                self.select_item(first);
            } else {
                self.selected_id = None;
                self.preview_item_id = None;
                self.preview_texture = None;
                self.preview_error = None;
                self.preview_index = 0;
            }
        }
    }

    // ------------------------- Pane 3: Center Frameless Viewport + Timeline -------------------------

    fn draw_center_viewport(&mut self, ui: &mut egui::Ui) {
        let mut pick_folder = false;
        let mut enlarge = false;
        let mut new_frame_idx: Option<usize> = None;

        let selected = self.selected_item().cloned();
        let has_frames = selected
            .as_ref()
            .and_then(|i| i.scan.as_ref())
            .map(|s| !s.frames.is_empty())
            .unwrap_or(false);

        let timeline_h = if has_frames { 68.0 } else { 0.0 };
        let avail = ui.available_size();
        let vp_h = (avail.y - timeline_h).max(180.0);

        // 1. Frameless dark canvas
        let sense = if self.preview_texture.is_some() && has_frames {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        };
        let (vp_rect, vp_resp) = ui.allocate_exact_size(egui::vec2(avail.x, vp_h), sense);
        if self.preview_texture.is_some() && has_frames {
            let r = vp_resp
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("点击放大预览");
            if r.clicked() {
                enlarge = true;
            }
        }
        let painter = ui.painter_at(vp_rect);
        painter.rect_filled(vp_rect, 0.0, canvas_bg());

        if let Some(item) = &selected {
            if item.scanning {
                painter.text(
                    vp_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("正在扫描 {} ...", item.folder_name),
                    egui::FontId::proportional(14.0),
                    egui::Color32::from_rgb(0xC7, 0xD2, 0xE0),
                );
            } else if let Some(tex) = &self.preview_texture {
                Self::draw_preview_texture(vp_rect, tex, &painter);

                // Subtle HUD chips (top-left & top-right)
                if let Some(scan) = &item.scan {
                    let hud_text = format!(
                        "{} × {}  ·  {} 帧",
                        scan.width,
                        scan.height,
                        scan.frames.len()
                    );
                    let font = egui::FontId::monospace(11.0);
                    let galley = painter.layout_no_wrap(
                        hud_text,
                        font,
                        egui::Color32::from_rgb(0xE2, 0xE8, 0xF0),
                    );
                    let chip_rect = egui::Rect::from_min_size(
                        vp_rect.min + egui::vec2(12.0, 12.0),
                        galley.size() + egui::vec2(14.0, 8.0),
                    );
                    painter.rect_filled(
                        chip_rect,
                        6.0,
                        egui::Color32::from_rgba_unmultiplied(11, 14, 19, 185),
                    );
                    painter.rect_stroke(
                        chip_rect,
                        6.0,
                        egui::Stroke::new(
                            1.0_f32,
                            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 30),
                        ),
                        egui::StrokeKind::Inside,
                    );
                    painter.galley(
                        chip_rect.min + egui::vec2(7.0, 4.0),
                        galley,
                        egui::Color32::WHITE,
                    );
                }

                if self.preview_loading {
                    let badge_pos = egui::pos2(vp_rect.max.x - 82.0, vp_rect.min.y + 12.0);
                    let r = egui::Rect::from_min_size(badge_pos, egui::vec2(70.0, 22.0));
                    painter.rect_filled(
                        r,
                        6.0,
                        egui::Color32::from_rgba_unmultiplied(11, 14, 19, 195),
                    );
                    painter.text(
                        r.center(),
                        egui::Align2::CENTER_CENTER,
                        "加载中...",
                        egui::FontId::proportional(11.0),
                        egui::Color32::from_rgb(0x93, 0xC5, 0xFD),
                    );
                }
            } else {
                let err_text = self
                    .preview_error
                    .as_deref()
                    .or(item.scan_error.as_deref())
                    .unwrap_or(if self.preview_loading {
                        "正在加载首帧预览..."
                    } else {
                        "暂无可预览图像"
                    });
                painter.text(
                    vp_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    err_text,
                    egui::FontId::proportional(14.0),
                    egui::Color32::from_rgb(0xCB, 0xD5, 0xE1),
                );
            }
        } else {
            // Clean ImageOptim/Permute-style Empty Drop Zone
            let box_w = (vp_rect.width() - 48.0).clamp(260.0, 410.0);
            let box_h = 226.0;
            let drop_rect = egui::Rect::from_center_size(vp_rect.center(), egui::vec2(box_w, box_h));
            painter.rect_stroke(
                drop_rect,
                12.0,
                egui::Stroke::new(1.5_f32, egui::Color32::from_rgb(0x33, 0x41, 0x55)),
                egui::StrokeKind::Inside,
            );
            let c = drop_rect.center();
            let icon_c = c + egui::vec2(0.0, -56.0);
            let stroke = egui::Stroke::new(1.8_f32, egui::Color32::from_rgb(0x64, 0x74, 0x8B));
            painter.circle_stroke(icon_c, 20.0, stroke);
            painter.line_segment(
                [icon_c + egui::vec2(0.0, -8.0), icon_c + egui::vec2(0.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [icon_c + egui::vec2(-6.0, 2.0), icon_c + egui::vec2(0.0, 8.0)],
                stroke,
            );
            painter.line_segment(
                [icon_c + egui::vec2(6.0, 2.0), icon_c + egui::vec2(0.0, 8.0)],
                stroke,
            );

            painter.text(
                c + egui::vec2(0.0, -14.0),
                egui::Align2::CENTER_CENTER,
                "拖入一个或多个 TIF 文件夹",
                egui::FontId::proportional(15.5),
                egui::Color32::from_rgb(0xE2, 0xE8, 0xF0),
            );
            painter.text(
                c + egui::vec2(0.0, 10.0),
                egui::Align2::CENTER_CENTER,
                "单个序列直接预览，多个子文件夹自动加入左侧队列",
                egui::FontId::proportional(12.0),
                egui::Color32::from_rgb(0x8B, 0x98, 0xA8),
            );

            let btn_rect = egui::Rect::from_center_size(
                c + egui::vec2(0.0, 48.0),
                egui::vec2(132.0, 34.0),
            );
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(btn_rect)
                    .layout(egui::Layout::centered_and_justified(
                        egui::Direction::LeftToRight,
                    )),
            );
            if icon_btn(&mut child, Icon::Folder, "选择文件夹", true, BtnStyle::Primary, 132.0, 34.0, 13.0)
                .clicked()
            {
                pick_folder = true;
            }

            painter.text(
                c + egui::vec2(0.0, 84.0),
                egui::Align2::CENTER_CENTER,
                "支持 .tif / .tiff · 灰度 / RGB / 16 位科研图像",
                egui::FontId::proportional(11.0),
                egui::Color32::from_rgb(0x64, 0x74, 0x8B),
            );
        }

        // 2. Rerun-style Timeline Dock (attached directly below the dark viewport)
        if let Some(item) = &selected {
            if let Some(scan) = &item.scan {
                if !scan.frames.is_empty() {
                    let frame_total = scan.frames.len();
                    let cur_idx = self.preview_index.min(frame_total - 1);
                    let cur_filename = scan.frames[cur_idx].filename.clone();
                    let gaps = scan.missing_gap_positions();

                    egui::Frame::new()
                        .fill(timeline_bg())
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let can_step = frame_total > 1 && !item.scanning;
                                if icon_btn(
                                    ui,
                                    Icon::ChevronLeft,
                                    "",
                                    can_step && cur_idx > 0,
                                    BtnStyle::DarkGhost,
                                    26.0,
                                    24.0,
                                    11.0,
                                )
                                .on_hover_text("上一帧 (←)")
                                .clicked()
                                {
                                    new_frame_idx = Some(cur_idx.saturating_sub(1));
                                }
                                if icon_btn(
                                    ui,
                                    Icon::ChevronRight,
                                    "",
                                    can_step && cur_idx + 1 < frame_total,
                                    BtnStyle::DarkGhost,
                                    26.0,
                                    24.0,
                                    11.0,
                                )
                                .on_hover_text("下一帧 (→)")
                                .clicked()
                                {
                                    new_frame_idx = Some((cur_idx + 1).min(frame_total - 1));
                                }

                                // Custom Rerun-style interactive timeline track with orange gap markers
                                let track_w = (ui.available_width() - 116.0).max(80.0);
                                let (track_rect, track_resp) = ui.allocate_exact_size(
                                    egui::vec2(track_w, 22.0),
                                    if can_step {
                                        egui::Sense::click_and_drag()
                                    } else {
                                        egui::Sense::hover()
                                    },
                                );
                                let tp = ui.painter_at(track_rect);
                                tp.rect_filled(
                                    track_rect,
                                    4.0,
                                    egui::Color32::from_rgb(0x1E, 0x27, 0x34),
                                );
                                tp.rect_stroke(
                                    track_rect,
                                    4.0,
                                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(0x2D, 0x39, 0x4B)),
                                    egui::StrokeKind::Inside,
                                );

                                let frac = if frame_total > 1 {
                                    cur_idx as f32 / (frame_total - 1) as f32
                                } else {
                                    0.0
                                };
                                let fill_rect = egui::Rect::from_min_max(
                                    track_rect.min,
                                    egui::pos2(
                                        track_rect.min.x + track_rect.width() * frac,
                                        track_rect.max.y,
                                    ),
                                );
                                tp.rect_filled(
                                    fill_rect,
                                    4.0,
                                    egui::Color32::from_rgba_unmultiplied(59, 130, 246, 65),
                                );

                                // Orange gap markers for missing indices
                                for &(pos, _missing) in &gaps {
                                    let gx = track_rect.min.x + track_rect.width() * pos;
                                    let gap_rect = egui::Rect::from_center_size(
                                        egui::pos2(gx, track_rect.center().y),
                                        egui::vec2(4.0, track_rect.height() - 4.0),
                                    );
                                    tp.rect_filled(gap_rect, 1.0, warn());
                                }

                                // Playhead line
                                let head_x = (track_rect.min.x + track_rect.width() * frac)
                                    .clamp(track_rect.min.x + 2.0, track_rect.max.x - 2.0);
                                tp.line_segment(
                                    [
                                        egui::pos2(head_x, track_rect.min.y + 1.0),
                                        egui::pos2(head_x, track_rect.max.y - 1.0),
                                    ],
                                    egui::Stroke::new(2.5_f32, egui::Color32::from_rgb(0x60, 0xA5, 0xFA)),
                                );

                                if can_step
                                    && (track_resp.clicked() || track_resp.dragged())
                                {
                                    if let Some(pos) = track_resp.interact_pointer_pos() {
                                        let t = ((pos.x - track_rect.min.x) / track_rect.width())
                                            .clamp(0.0, 1.0);
                                        let idx = (t * (frame_total - 1) as f32).round() as usize;
                                        if idx != cur_idx {
                                            new_frame_idx = Some(idx);
                                        }
                                    }
                                }

                                ui.label(
                                    egui::RichText::new(format!("{} / {}", cur_idx + 1, frame_total))
                                        .monospace()
                                        .size(11.5)
                                        .color(egui::Color32::from_rgb(0xCB, 0xD5, 0xE1)),
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if icon_btn(
                                            ui,
                                            Icon::Expand,
                                            "",
                                            self.preview_texture.is_some(),
                                            BtnStyle::DarkGhost,
                                            26.0,
                                            24.0,
                                            11.0,
                                        )
                                        .on_hover_text("放大预览")
                                        .clicked()
                                        {
                                            enlarge = true;
                                        }
                                    },
                                );
                            });

                            ui.add_space(3.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!(
                                            "{cur_filename}  ·  索引 {} ~ {}",
                                            scan.start_index, scan.end_index
                                        ))
                                        .monospace()
                                        .size(11.0)
                                        .color(egui::Color32::from_rgb(0x8B, 0x98, 0xA8)),
                                    )
                                    .truncate(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if scan.missing_indices_count > 0 {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "▲ 橙色刻度 = 跳号 {} 帧",
                                                    scan.missing_indices_count
                                                ))
                                                .size(11.0)
                                                .color(warn()),
                                            );
                                        } else {
                                            ui.label(
                                                egui::RichText::new("● 序列连续，无跳号")
                                                    .size(11.0)
                                                    .color(success()),
                                            );
                                        }
                                    },
                                );
                            });
                        });
                }
            }
        }

        if pick_folder {
            self.browse_add_folder();
        }
        if enlarge {
            self.enlarge_preview = true;
        }
        if let Some(idx) = new_frame_idx {
            self.schedule_preview_frame(idx);
        }
    }

    fn draw_preview_texture(
        rect: egui::Rect,
        texture: &egui::TextureHandle,
        painter: &egui::Painter,
    ) {
        let size = texture.size_vec2();
        let max_w = (rect.width() - 28.0).max(1.0);
        let max_h = (rect.height() - 28.0).max(1.0);
        let scale = (max_w / size.x).min(max_h / size.y).min(1.0);
        let draw_size = size * scale;
        let img_rect = egui::Rect::from_center_size(rect.center(), draw_size);
        painter.image(
            texture.id(),
            img_rect,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
    }

    // ------------------------- Pane 4: Right Inspector -------------------------

    fn draw_inspector(&mut self, ui: &mut egui::Ui) {
        let mut apply_all = false;
        let mut rescan_item: Option<u64> = None;
        let mut pick_output = false;

        // Pane header
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("输出设置")
                    .size(11.5)
                    .strong()
                    .color(muted()),
            );
            if self.items.len() > 1 && self.selected_id.is_some() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add_enabled(
                            !self.running,
                            egui::Button::new(
                                egui::RichText::new("应用到全部")
                                    .size(11.5)
                                    .color(primary()),
                            )
                            .frame(false),
                        )
                        .on_hover_text("将当前序列的帧率、编码与校验设置同步给队列中的所有序列")
                        .clicked()
                    {
                        apply_all = true;
                    }
                });
            }
        });
        ui.separator();

        egui::ScrollArea::vertical()
            .id_salt("inspector_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_enabled_ui(!self.running, |ui| {
                    if let Some(idx) = self.selected_item_index() {
                        let item_id = self.items[idx].id;
                        let detected_prefixes = self.items[idx]
                            .scan
                            .as_ref()
                            .map(|s| s.detected_prefixes.clone())
                            .unwrap_or_default();

                        // Section 1: Sequence matching
                        section_heading(ui, "序列匹配");
                        field_label(ui, "文件前缀");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let edit_w = (ui.available_width() - 68.0).max(90.0);
                            let resp = ui.add_sized(
                                [edit_w, 30.0],
                                egui::TextEdit::singleline(&mut self.items[idx].prefix)
                                    .hint_text(egui::RichText::new("自动识别").color(muted()))
                                    .vertical_align(egui::Align::Center),
                            );
                            if resp.changed() {
                                self.outcome = None;
                            }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                rescan_item = Some(item_id);
                            }
                            let mut chosen_prefix: Option<String> = None;
                            egui::ComboBox::from_id_salt("insp_prefix_pick")
                                .width(28.0)
                                .selected_text("")
                                .show_ui(ui, |ui| {
                                    for (p, cnt) in &detected_prefixes {
                                        let label = format!("{p}（{cnt} 帧）");
                                        if ui
                                            .selectable_label(self.items[idx].prefix == *p, label)
                                            .clicked()
                                        {
                                            chosen_prefix = Some(p.clone());
                                        }
                                    }
                                    if ui
                                        .selectable_label(
                                            self.items[idx].prefix == ALL_PREFIX_LABEL,
                                            ALL_PREFIX_LABEL,
                                        )
                                        .clicked()
                                    {
                                        chosen_prefix = Some(ALL_PREFIX_LABEL.to_string());
                                    }
                                });
                            if let Some(p) = chosen_prefix {
                                self.items[idx].prefix = p;
                                self.outcome = None;
                                rescan_item = Some(item_id);
                            }
                            if icon_btn(
                                ui,
                                Icon::Refresh,
                                "",
                                !self.items[idx].scanning,
                                BtnStyle::Secondary,
                                30.0,
                                30.0,
                                11.0,
                            )
                            .on_hover_text("重新扫描当前序列")
                            .clicked()
                            {
                                rescan_item = Some(item_id);
                            }
                        });

                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Section 2: Encoding & FPS
                        section_heading(ui, "编码与帧率");
                        field_label(ui, "帧率 (FPS)");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let resp = ui.add_sized(
                                [58.0, 28.0],
                                egui::TextEdit::singleline(&mut self.items[idx].fps_text)
                                    .vertical_align(egui::Align::Center),
                            );
                            if resp.changed() {
                                self.default_fps_text = self.items[idx].fps_text.clone();
                                self.outcome = None;
                            }
                            for p in ["15", "24", "30", "60"] {
                                let active = self.items[idx].fps_text.trim() == p;
                                let style = if active {
                                    BtnStyle::Primary
                                } else {
                                    BtnStyle::Secondary
                                };
                                if icon_btn(ui, Icon::None, p, true, style, 38.0, 28.0, 11.5)
                                    .clicked()
                                {
                                    self.items[idx].fps_text = p.to_string();
                                    self.default_fps_text = p.to_string();
                                    self.outcome = None;
                                }
                            }
                        });

                        ui.add_space(4.0);
                        field_label(ui, "视频编码");
                        let mut chosen_codec: Option<String> = None;
                        egui::ComboBox::from_id_salt("insp_codec_pick")
                            .selected_text(codec_display(&self.items[idx].codec))
                            .width(ui.available_width().max(140.0))
                            .show_ui(ui, |ui| {
                                for (label, value) in CODEC_OPTIONS {
                                    if ui
                                        .selectable_label(self.items[idx].codec == value, label)
                                        .clicked()
                                    {
                                        chosen_codec = Some(value.to_string());
                                    }
                                }
                            });
                        if let Some(c) = chosen_codec {
                            self.items[idx].codec = c.clone();
                            self.default_codec = c;
                            self.outcome = None;
                        }

                        ui.add_space(6.0);
                        ui.separator();
                        ui.add_space(4.0);

                        // Section 3: Output & Verification
                        section_heading(ui, "输出与校验");
                        field_label(ui, "输出文件");
                        let full_path = self.items[idx].output_video.trim().to_string();
                        let mut filename = if full_path.is_empty() {
                            String::new()
                        } else {
                            Path::new(&full_path)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or(&full_path)
                                .to_string()
                        };
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let edit_w = (ui.available_width() - 36.0).max(100.0);
                            let resp = ui
                                .add_sized(
                                    [edit_w, 30.0],
                                    egui::TextEdit::singleline(&mut filename)
                                        .hint_text(
                                            egui::RichText::new("输出文件名.avi").color(muted()),
                                        )
                                        .vertical_align(egui::Align::Center),
                                )
                                .on_hover_text(if full_path.is_empty() {
                                    "输出文件完整路径"
                                } else {
                                    &full_path
                                });
                            if resp.changed() {
                                let new_name = filename.trim();
                                if new_name.is_empty() {
                                    self.items[idx].output_video.clear();
                                } else {
                                    let parent = Path::new(&full_path).parent();
                                    self.items[idx].output_video = match parent {
                                        Some(p) if !p.as_os_str().is_empty() => {
                                            p.join(new_name).to_string_lossy().to_string()
                                        }
                                        _ => new_name.to_string(),
                                    };
                                }
                                self.outcome = None;
                            }
                            if icon_btn(
                                ui,
                                Icon::More,
                                "",
                                true,
                                BtnStyle::Secondary,
                                30.0,
                                30.0,
                                11.0,
                            )
                            .on_hover_text("选择输出路径")
                            .clicked()
                            {
                                pick_output = true;
                            }
                        });

                        if let Some(parent) = Path::new(&full_path).parent() {
                            let ps = parent.to_string_lossy().to_string();
                            if !ps.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("保存至：{ps}"))
                                            .size(11.0)
                                            .color(muted()),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(ps);
                            }
                        }

                        ui.add_space(4.0);
                        if ui
                            .checkbox(&mut self.items[idx].resize_to_first, "尺寸不一致时自动缩放")
                            .changed()
                        {
                            self.default_resize = self.items[idx].resize_to_first;
                            self.outcome = None;
                        }
                        if ui
                            .checkbox(&mut self.items[idx].verify_output, "转换后校验视频完整性")
                            .changed()
                        {
                            self.default_verify = self.items[idx].verify_output;
                            self.outcome = None;
                        }
                        ui.label(
                            egui::RichText::new("AUTO 策略：MJPG → DIVX → IYUV → XVID")
                                .size(10.5)
                                .color(muted()),
                        );

                        // Section 4: Sequence metrics
                        if let Some(scan) = &self.items[idx].scan {
                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            section_heading(ui, "序列信息");
                            let dur = parse_fps(&self.items[idx].fps_text)
                                .map(|f| format!("{:.2} s", scan.frames.len() as f64 / f))
                                .unwrap_or_else(|_| "FPS 无效".to_string());
                            let rows = [
                                ("总帧数", format!("{} 帧", scan.frames.len())),
                                ("分辨率", format!("{} × {}", scan.width, scan.height)),
                                ("预计时长", dur),
                                (
                                    "索引范围",
                                    format!("{} ~ {}", scan.start_index, scan.end_index),
                                ),
                            ];
                            for (k, v) in rows {
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(k).size(11.5).color(muted()));
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(v)
                                                    .monospace()
                                                    .size(11.5)
                                                    .strong()
                                                    .color(text_color()),
                                            );
                                        },
                                    );
                                });
                            }
                        }
                    } else {
                        // Empty queue: show global defaults cleanly
                        section_heading(ui, "默认导出参数");
                        ui.label(
                            egui::RichText::new("添加序列后自动套用以下默认设置")
                                .size(11.5)
                                .color(muted()),
                        );
                        ui.add_space(4.0);
                        field_label(ui, "默认帧率 (FPS)");
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.add_sized(
                                [58.0, 28.0],
                                egui::TextEdit::singleline(&mut self.default_fps_text)
                                    .vertical_align(egui::Align::Center),
                            );
                            for p in ["15", "24", "30", "60"] {
                                let active = self.default_fps_text.trim() == p;
                                let style = if active {
                                    BtnStyle::Primary
                                } else {
                                    BtnStyle::Secondary
                                };
                                if icon_btn(ui, Icon::None, p, true, style, 38.0, 28.0, 11.5)
                                    .clicked()
                                {
                                    self.default_fps_text = p.to_string();
                                }
                            }
                        });
                        ui.add_space(4.0);
                        field_label(ui, "默认编码");
                        egui::ComboBox::from_id_salt("default_codec_pick")
                            .selected_text(codec_display(&self.default_codec))
                            .width(ui.available_width().max(140.0))
                            .show_ui(ui, |ui| {
                                for (label, value) in CODEC_OPTIONS {
                                    if ui
                                        .selectable_label(self.default_codec == value, label)
                                        .clicked()
                                    {
                                        self.default_codec = value.to_string();
                                    }
                                }
                            });
                        ui.add_space(6.0);
                        ui.checkbox(&mut self.default_resize, "尺寸不一致时自动缩放");
                        ui.checkbox(&mut self.default_verify, "转换后校验视频完整性");
                    }
                });
            });

        if apply_all {
            self.apply_selected_settings_to_all();
        }
        if let Some(id) = rescan_item {
            self.request_item_scan(id, false, false);
        }
        if pick_output {
            self.browse_output_video_for_selected();
        }
    }

    // ------------------------- Pane 5: Slim Status Bar + Log Drawer -------------------------

    fn draw_bottom_bar(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<&'static str> = None;
        let mut clear_log = false;
        let mut export_log = false;

        let checked_ready: Vec<&QueueItem> = self
            .items
            .iter()
            .filter(|i| i.checked && i.scan.is_some())
            .collect();
        let any_scanning = self.importing || self.items.iter().any(|i| i.scanning);

        ui.horizontal(|ui| {
            // Left: status dot + concise summary or progress
            if self.running {
                let pct = self.progress.clamp(0.0, 100.0);
                let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.0, primary());
                ui.label(
                    egui::RichText::new(format!("{pct:.0}%"))
                        .monospace()
                        .strong()
                        .color(primary()),
                );
                let bar_w = (ui.available_width() * 0.28).clamp(90.0, 220.0);
                ui.add_sized(
                    [bar_w, 8.0],
                    egui::ProgressBar::new(pct / 100.0)
                        .fill(primary())
                        .corner_radius(4),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&self.progress_text)
                            .size(12.0)
                            .color(muted()),
                    )
                    .truncate(),
                );
            } else if let Some(out) = &self.outcome {
                let dot_color = if out.failed == 0 {
                    success()
                } else if out.succeeded > 0 {
                    warn()
                } else {
                    error()
                };
                let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                let text = if out.failed == 0 {
                    if out.total_jobs == 1 {
                        "导出完成".to_string()
                    } else {
                        format!("批量导出完成 · {} 个序列全部成功", out.succeeded)
                    }
                } else {
                    format!("导出结束 · 成功 {} · 失败 {}", out.succeeded, out.failed)
                };
                ui.label(egui::RichText::new(text).strong().color(dot_color));
            } else if any_scanning {
                ui.spinner();
                ui.label(egui::RichText::new("正在扫描图像序列...").size(12.5).color(muted()));
            } else {
                let ready = !checked_ready.is_empty();
                let dot_color = if ready { success() } else { muted() };
                let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.0, dot_color);
                let summary = if ready {
                    let total_frames: usize = checked_ready.iter().map(|i| i.frame_count()).sum();
                    if checked_ready.len() == 1 {
                        let it = checked_ready[0];
                        let dur = parse_fps(&it.fps_text)
                            .map(|f| format!("{:.1}s", it.frame_count() as f64 / f))
                            .unwrap_or_else(|_| "--".to_string());
                        format!(
                            "已就绪 · {} 帧 · 预计 {} · {} FPS · {}",
                            total_frames,
                            dur,
                            it.fps_text.trim(),
                            it.effective_codec()
                        )
                    } else {
                        format!(
                            "已就绪 · 已勾选 {} 个序列 · 共 {} 帧",
                            checked_ready.len(),
                            total_frames
                        )
                    }
                } else {
                    "等待添加 TIF 图像序列".to_string()
                };
                ui.label(egui::RichText::new(summary).size(12.5).color(muted()));
            }

            // Right: primary CTA + contextual buttons + log pill
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.running {
                    if icon_btn(ui, Icon::Cancel, "取消导出", true, BtnStyle::Danger, 108.0, 32.0, 13.0)
                        .clicked()
                    {
                        action = Some("cancel");
                    }
                } else if let Some(out) = &self.outcome {
                    if out.failed > 0 {
                        if icon_btn(
                            ui,
                            Icon::Refresh,
                            "仅重试失败",
                            true,
                            BtnStyle::Primary,
                            112.0,
                            32.0,
                            13.0,
                        )
                        .clicked()
                        {
                            action = Some("retry_failed");
                        }
                    } else if out.total_jobs == 1 && !out.last_video.is_empty() {
                        if icon_btn(ui, Icon::Play, "播放视频", true, BtnStyle::Primary, 108.0, 32.0, 13.0)
                            .clicked()
                        {
                            action = Some("play");
                        }
                    } else if icon_btn(
                        ui,
                        Icon::Play,
                        "重新导出",
                        !checked_ready.is_empty(),
                        BtnStyle::Primary,
                        108.0,
                        32.0,
                        13.0,
                    )
                    .clicked()
                    {
                        action = Some("export");
                    }
                    if !out.last_dir.is_empty()
                        && icon_btn(
                            ui,
                            Icon::Folder,
                            "打开目录",
                            true,
                            BtnStyle::Secondary,
                            0.0,
                            32.0,
                            12.5,
                        )
                        .clicked()
                    {
                        action = Some("open_dir");
                    }
                    if icon_btn(
                        ui,
                        Icon::List,
                        "详情",
                        true,
                        BtnStyle::Secondary,
                        0.0,
                        32.0,
                        12.5,
                    )
                    .clicked()
                    {
                        action = Some("details");
                    }
                } else {
                    let cta_label = if checked_ready.len() > 1 {
                        format!("全部导出 ({})", checked_ready.len())
                    } else {
                        "开始导出".to_string()
                    };
                    let enabled = !any_scanning && !checked_ready.is_empty();
                    if icon_btn(
                        ui,
                        Icon::Play,
                        &cta_label,
                        enabled,
                        BtnStyle::Primary,
                        116.0,
                        32.0,
                        13.0,
                    )
                    .clicked()
                    {
                        action = Some("export");
                    }
                }

                // Log drawer toggle pill
                let arrow = if self.log_open { "▾" } else { "▸" };
                let log_lbl = format!("日志 ({}) {arrow}", self.log_entries.len());
                if icon_btn(
                    ui,
                    Icon::List,
                    &log_lbl,
                    true,
                    if self.log_open {
                        BtnStyle::Secondary
                    } else {
                        BtnStyle::Ghost
                    },
                    0.0,
                    28.0,
                    12.0,
                )
                .clicked()
                {
                    self.log_open = !self.log_open;
                }
            });
        });

        // Expandable log drawer
        if self.log_open {
            ui.add_space(4.0);
            ui.separator();
            ui.horizontal(|ui| {
                for (f, label) in [
                    (LogFilter::All, "全部"),
                    (LogFilter::Warn, "警告"),
                    (LogFilter::Error, "错误"),
                ] {
                    let active = self.log_filter == f;
                    if icon_btn(
                        ui,
                        Icon::None,
                        label,
                        true,
                        if active {
                            BtnStyle::Secondary
                        } else {
                            BtnStyle::Ghost
                        },
                        0.0,
                        22.0,
                        11.5,
                    )
                    .clicked()
                    {
                        self.log_filter = f;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_btn(ui, Icon::Download, "导出", true, BtnStyle::Ghost, 0.0, 22.0, 11.5)
                        .clicked()
                    {
                        export_log = true;
                    }
                    if icon_btn(ui, Icon::Cancel, "清空", true, BtnStyle::Ghost, 0.0, 22.0, 11.5)
                        .clicked()
                    {
                        clear_log = true;
                    }
                });
            });
            ui.add_space(2.0);
            egui::Frame::new()
                .fill(log_bg())
                .stroke(egui::Stroke::new(1.0_f32, border()))
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let h = (ui.available_height() - 10.0).max(50.0);
                    egui::ScrollArea::vertical()
                        .id_salt("log_drawer_scroll")
                        .stick_to_bottom(true)
                        .max_height(h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            let filtered: Vec<&LogEntry> = self
                                .log_entries
                                .iter()
                                .filter(|e| match self.log_filter {
                                    LogFilter::All => true,
                                    LogFilter::Warn => e.level == "WARN" || e.level == "ERROR",
                                    LogFilter::Error => e.level == "ERROR",
                                })
                                .collect();
                            if filtered.is_empty() {
                                ui.label(egui::RichText::new("暂无匹配日志").size(11.5).color(muted()));
                            }
                            for e in filtered {
                                let c = match e.level.as_str() {
                                    "WARN" => warn(),
                                    "ERROR" => error(),
                                    "SUCCESS" => success(),
                                    _ => text_color(),
                                };
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!(
                                            "[{}] [{}] {}",
                                            e.time, e.level, e.message
                                        ))
                                        .monospace()
                                        .size(12.0)
                                        .color(c),
                                    )
                                    .selectable(true),
                                );
                            }
                        });
                });
        }

        if clear_log {
            self.log_entries.clear();
        }
        if export_log {
            self.export_log();
        }
        if let Some(act) = action {
            match act {
                "export" => self.start_export(false),
                "retry_failed" => self.start_export(true),
                "cancel" => self.cancel_export(),
                "play" => {
                    if let Some(out) = &self.outcome {
                        if let Err(e) = Self::play_video(&out.last_video) {
                            self.show_dialog(DialogKind::Warn, "提示", &e);
                        }
                    }
                }
                "open_dir" => {
                    if let Some(out) = &self.outcome {
                        let target = if out.total_jobs == 1 && !out.last_video.is_empty() {
                            out.last_video.clone()
                        } else {
                            out.last_dir.clone()
                        };
                        Self::open_in_explorer(&target);
                    }
                }
                "details" => {
                    if let Some(out) = &self.outcome {
                        let detail = out.detail.clone();
                        let kind = if out.failed > 0 {
                            DialogKind::Warn
                        } else {
                            DialogKind::Info
                        };
                        self.show_dialog(kind, "导出结果详情", &detail);
                    }
                }
                _ => {}
            }
        }
    }

    // ------------------------- Modals & Overlays -------------------------

    fn draw_enlarge_preview(&mut self, ctx: &egui::Context) {
        if !self.enlarge_preview {
            return;
        }
        let mut open = true;
        let texture = self.preview_texture.clone();
        let (frame_total, filename) = self
            .selected_item()
            .and_then(|i| i.scan.as_ref())
            .map(|s| {
                let idx = self.preview_index.min(s.frames.len().saturating_sub(1));
                let name = s
                    .frames
                    .get(idx)
                    .map(|f| f.filename.clone())
                    .unwrap_or_default();
                (s.frames.len(), name)
            })
            .unwrap_or((0, String::new()));
        let mut new_idx = self.preview_index;
        let mut changed = false;

        let title = if filename.is_empty() {
            "放大预览".to_string()
        } else {
            format!("放大预览 · {filename}")
        };

        egui::Window::new(title)
            .id(egui::Id::new("enlarge_preview_win"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size(egui::vec2(920.0, 660.0))
            .min_size(egui::vec2(520.0, 380.0))
            .show(ctx, |ui| {
                let w = ui.available_width().max(200.0);
                let h = (ui.available_height() - 40.0).max(200.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 6.0, canvas_bg());
                if let Some(tex) = &texture {
                    Self::draw_preview_texture(rect, tex, &painter);
                } else {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "正在加载预览...",
                        egui::FontId::proportional(14.0),
                        egui::Color32::from_rgb(0xC7, 0xD2, 0xE0),
                    );
                }
                if frame_total > 0 {
                    ui.add_space(6.0);
                    let last = frame_total - 1;
                    new_idx = new_idx.min(last);
                    let enabled = frame_total > 1;
                    ui.horizontal(|ui| {
                        if icon_btn(
                            ui,
                            Icon::ChevronLeft,
                            "",
                            enabled && new_idx > 0,
                            BtnStyle::Secondary,
                            28.0,
                            26.0,
                            11.0,
                        )
                        .clicked()
                        {
                            new_idx = new_idx.saturating_sub(1);
                            changed = true;
                        }
                        let sw = (ui.available_width() - 122.0).max(100.0);
                        ui.scope(|ui| {
                            ui.spacing_mut().slider_width = sw;
                            if ui
                                .add_enabled(
                                    enabled,
                                    egui::Slider::new(&mut new_idx, 0..=last)
                                        .show_value(false)
                                        .trailing_fill(true),
                                )
                                .changed()
                            {
                                changed = true;
                            }
                        });
                        if icon_btn(
                            ui,
                            Icon::ChevronRight,
                            "",
                            enabled && new_idx < last,
                            BtnStyle::Secondary,
                            28.0,
                            26.0,
                            11.0,
                        )
                        .clicked()
                        {
                            new_idx = (new_idx + 1).min(last);
                            changed = true;
                        }
                        ui.label(
                            egui::RichText::new(format!("{} / {}", new_idx + 1, frame_total))
                                .monospace()
                                .size(12.0)
                                .color(muted()),
                        );
                    });
                }
            });
        if changed {
            self.schedule_preview_frame(new_idx);
        }
        self.enlarge_preview = open;
    }

    fn draw_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut reset = false;
        let mut pick_batch_out = false;
        let mut clear_batch_out = false;
        let mut open_config_dir = false;
        let mut dark = self.config.dark_mode;
        let mut dark_changed = false;
        let mut batch_out_changed = false;
        let config_path = get_config_path().to_string_lossy().to_string();

        // Semi-transparent modal backdrop (click outside to dismiss)
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("settings_backdrop"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(screen.size(), egui::Sense::click());
                let scrim = if is_dark() {
                    egui::Color32::from_rgba_unmultiplied(6, 9, 14, 155)
                } else {
                    egui::Color32::from_rgba_unmultiplied(15, 23, 42, 100)
                };
                ui.painter().rect_filled(rect, 0.0, scrim);
                if resp.clicked() {
                    open = false;
                }
            });

        let draw_keycap = |ui: &mut egui::Ui, label: &str| {
            let font = egui::FontId::new(11.0, egui::FontFamily::Monospace);
            let galley = ui
                .painter()
                .layout_no_wrap(label.to_string(), font, text_color());
            let desired = egui::vec2((galley.size().x + 12.0).max(28.0), 22.0);
            let (rect, _) = ui.allocate_exact_size(desired, egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let kbd_bg = if is_dark() {
                    egui::Color32::from_rgb(0x1F, 0x27, 0x33)
                } else {
                    egui::Color32::WHITE
                };
                let p = ui.painter();
                p.rect_filled(rect, egui::CornerRadius::same(5), kbd_bg);
                p.rect_stroke(
                    rect,
                    egui::CornerRadius::same(5),
                    egui::Stroke::new(1.0_f32, input_border()),
                    egui::StrokeKind::Inside,
                );
                // Subtle bottom keycap bevel
                p.line_segment(
                    [
                        egui::pos2(rect.min.x + 3.0, rect.max.y - 1.0),
                        egui::pos2(rect.max.x - 3.0, rect.max.y - 1.0),
                    ],
                    egui::Stroke::new(1.5_f32, input_border()),
                );
                p.galley(
                    egui::pos2(
                        rect.center().x - galley.size().x / 2.0,
                        rect.center().y - galley.size().y / 2.0 - 0.5,
                    ),
                    galley,
                    text_color(),
                );
            }
        };

        let group_frame = || {
            egui::Frame::new()
                .fill(surface_alt())
                .stroke(egui::Stroke::new(1.0_f32, border()))
                .corner_radius(egui::CornerRadius::same(9))
                .inner_margin(egui::Margin::symmetric(12, 10))
        };

        egui::Window::new("偏好设置")
            .id(egui::Id::new("settings_modal"))
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .default_width(500.0)
            .min_width(500.0)
            .max_width(500.0)
            .frame(
                egui::Frame::new()
                    .fill(surface())
                    .stroke(egui::Stroke::new(1.0_f32, border()))
                    .corner_radius(egui::CornerRadius::same(12))
                    .shadow(egui::Shadow {
                        offset: [0, 14],
                        blur: 32,
                        spread: 0,
                        color: egui::Color32::from_black_alpha(if is_dark() { 140 } else { 55 }),
                    })
                    .inner_margin(0.0),
            )
            .show(ctx, |ui| {
                // Header
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(18, 12))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("偏好设置")
                                    .size(15.0)
                                    .strong()
                                    .color(text_color()),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_btn(
                                        ui,
                                        Icon::Cancel,
                                        "",
                                        true,
                                        BtnStyle::Ghost,
                                        26.0,
                                        26.0,
                                        12.0,
                                    )
                                    .on_hover_text("关闭 (Esc)")
                                    .clicked()
                                    {
                                        open = false;
                                    }
                                },
                            );
                        });
                    });

                // 1px header divider
                let (div_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(div_rect, 0.0, border());

                // Body
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(18, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());

                        // Group 1: General
                        section_heading(ui, "通用");
                        ui.add_space(4.0);
                        group_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            // Theme row
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        egui::RichText::new("界面主题")
                                            .size(13.0)
                                            .strong()
                                            .color(text_color()),
                                    );
                                    ui.label(
                                        egui::RichText::new("切换浅色或深色工作区外观")
                                            .size(11.0)
                                            .color(muted()),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        egui::Frame::new()
                                            .fill(surface())
                                            .stroke(egui::Stroke::new(1.0_f32, input_border()))
                                            .corner_radius(egui::CornerRadius::same(7))
                                            .inner_margin(egui::Margin::same(2))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 2.0;
                                                    if icon_btn(
                                                        ui,
                                                        Icon::None,
                                                        "深色",
                                                        true,
                                                        if dark {
                                                            BtnStyle::Primary
                                                        } else {
                                                            BtnStyle::Ghost
                                                        },
                                                        48.0,
                                                        24.0,
                                                        12.0,
                                                    )
                                                    .clicked()
                                                        && !dark
                                                    {
                                                        dark = true;
                                                        dark_changed = true;
                                                    }
                                                    if icon_btn(
                                                        ui,
                                                        Icon::None,
                                                        "浅色",
                                                        true,
                                                        if !dark {
                                                            BtnStyle::Primary
                                                        } else {
                                                            BtnStyle::Ghost
                                                        },
                                                        48.0,
                                                        24.0,
                                                        12.0,
                                                    )
                                                    .clicked()
                                                        && dark
                                                    {
                                                        dark = false;
                                                        dark_changed = true;
                                                    }
                                                });
                                            });
                                    },
                                );
                            });

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(6.0);

                            // Batch default output dir row
                            ui.label(
                                egui::RichText::new("批量默认输出目录")
                                    .size(13.0)
                                    .strong()
                                    .color(text_color()),
                            );
                            ui.label(
                                egui::RichText::new("导入多个子文件夹时的默认视频保存位置")
                                    .size(11.0)
                                    .color(muted()),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let has_dir = !self.batch_output_dir.trim().is_empty();
                                let extra_w = if has_dir { 108.0 } else { 76.0 };
                                let w = (ui.available_width() - extra_w).max(160.0);
                                let resp = ui.add_sized(
                                    [w, 30.0],
                                    egui::TextEdit::singleline(&mut self.batch_output_dir)
                                        .hint_text(
                                            egui::RichText::new("留空则默认输出到批量根目录")
                                                .color(muted()),
                                        )
                                        .vertical_align(egui::Align::Center),
                                );
                                if resp.changed() {
                                    batch_out_changed = true;
                                }
                                if has_dir
                                    && icon_btn(
                                        ui,
                                        Icon::Cancel,
                                        "",
                                        true,
                                        BtnStyle::Secondary,
                                        28.0,
                                        30.0,
                                        11.0,
                                    )
                                    .on_hover_text("清空自定义目录")
                                    .clicked()
                                {
                                    clear_batch_out = true;
                                }
                                if icon_btn(
                                    ui,
                                    Icon::Folder,
                                    "选择",
                                    true,
                                    BtnStyle::Secondary,
                                    66.0,
                                    30.0,
                                    12.0,
                                )
                                .clicked()
                                {
                                    pick_batch_out = true;
                                }
                            });
                        });

                        ui.add_space(12.0);

                        // Group 2: Shortcuts (2x2 Keycap Grid)
                        section_heading(ui, "快捷键");
                        ui.add_space(4.0);
                        group_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let (k_open, k_run) = if cfg!(target_os = "macos") {
                                ("⌘ O", "⌘ ↵")
                            } else {
                                ("Ctrl+O", "Ctrl+Enter")
                            };
                            let rows = [
                                ("添加目录", k_open, "开始导出", k_run),
                                ("取消 / 关闭", "Esc", "逐帧预览", "← / →"),
                            ];
                            for (row_idx, (l1, k1, l2, k2)) in rows.iter().enumerate() {
                                if row_idx > 0 {
                                    ui.add_space(4.0);
                                    ui.separator();
                                    ui.add_space(4.0);
                                }
                                ui.columns(2, |cols| {
                                    cols[0].horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(*l1).size(12.5).color(text_color()),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.add_space(6.0);
                                                draw_keycap(ui, k1);
                                            },
                                        );
                                    });
                                    cols[1].horizontal(|ui| {
                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new(*l2).size(12.5).color(text_color()),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                draw_keycap(ui, k2);
                                            },
                                        );
                                    });
                                });
                            }
                        });

                        ui.add_space(12.0);

                        // Group 3: Storage
                        section_heading(ui, "存储");
                        ui.add_space(4.0);
                        group_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                egui::RichText::new("配置文件位置")
                                    .size(13.0)
                                    .strong()
                                    .color(text_color()),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let w = (ui.available_width() - 92.0).max(160.0);
                                egui::Frame::new()
                                    .fill(input_bg())
                                    .stroke(egui::Stroke::new(1.0_f32, input_border()))
                                    .corner_radius(egui::CornerRadius::same(6))
                                    .inner_margin(egui::Margin::symmetric(8, 6))
                                    .show(ui, |ui| {
                                        ui.set_width((w - 18.0).max(120.0));
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&config_path)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(text_color()),
                                            )
                                            .truncate()
                                            .selectable(true),
                                        )
                                        .on_hover_text(&config_path);
                                    });
                                if icon_btn(
                                    ui,
                                    Icon::Folder,
                                    "打开目录",
                                    true,
                                    BtnStyle::Secondary,
                                    82.0,
                                    28.0,
                                    12.0,
                                )
                                .clicked()
                                {
                                    open_config_dir = true;
                                }
                            });
                        });
                    });

                // Footer strip
                let (fdiv_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 1.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(fdiv_rect, 0.0, border());
                egui::Frame::new()
                    .fill(surface_alt())
                    .corner_radius(egui::CornerRadius {
                        nw: 0,
                        ne: 0,
                        sw: 12,
                        se: 12,
                    })
                    .inner_margin(egui::Margin::symmetric(18, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("TIF → AVI Converter")
                                    .size(12.0)
                                    .strong()
                                    .color(text_color()),
                            );
                            ui.label(egui::RichText::new("· v0.2.0").size(12.0).color(muted()));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if icon_btn(
                                        ui,
                                        Icon::Refresh,
                                        "恢复默认参数",
                                        true,
                                        BtnStyle::Secondary,
                                        0.0,
                                        28.0,
                                        12.0,
                                    )
                                    .clicked()
                                    {
                                        reset = true;
                                    }
                                },
                            );
                        });
                    });
            });

        self.settings_open = open;
        if dark_changed {
            self.config.dark_mode = dark;
            set_dark_mode(dark);
            configure_style(ctx);
            save_config(&self.config, None);
            ctx.request_repaint();
        }
        if batch_out_changed {
            self.config.batch_output_dir = self.batch_output_dir.clone();
            save_config(&self.config, None);
        }
        if clear_batch_out {
            self.batch_output_dir.clear();
            self.config.batch_output_dir.clear();
            save_config(&self.config, None);
        }
        if pick_batch_out {
            self.browse_batch_output_dir();
        }
        if open_config_dir {
            Self::open_in_explorer(&config_path);
        }
        if reset {
            self.reset_defaults();
        }
    }

    fn draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        let mut close = false;
        let mut exit = false;
        egui::Window::new(&dialog.title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                let color = match dialog.kind {
                    DialogKind::Error => error(),
                    DialogKind::Warn => warn(),
                    _ => text_color(),
                };
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        ui.add(egui::Label::new(
                            egui::RichText::new(&dialog.message).color(color),
                        ));
                    });
                ui.add_space(10.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if dialog.kind == DialogKind::ConfirmExit {
                        if icon_btn(ui, Icon::Cancel, "退出", true, BtnStyle::Danger, 0.0, 30.0, 12.5)
                            .clicked()
                        {
                            exit = true;
                        }
                        if icon_btn(ui, Icon::None, "取消", true, BtnStyle::Secondary, 0.0, 30.0, 12.5)
                            .clicked()
                        {
                            close = true;
                        }
                    } else if icon_btn(ui, Icon::None, "确定", true, BtnStyle::Primary, 72.0, 30.0, 12.5)
                        .clicked()
                    {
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
            self.show_dialog(
                DialogKind::ConfirmExit,
                "确认退出",
                "当前仍有视频导出任务正在运行，确定要取消并退出吗？",
            );
        }
    }
}

// ------------------------- eframe::App -------------------------

impl eframe::App for TifToAviApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Drag & drop (supports single folder, batch root, or multiple folders at once)
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && !self.running {
            let mut dirs: Vec<PathBuf> = Vec::new();
            for p in dropped {
                let d = if p.is_dir() {
                    Some(p)
                } else {
                    p.parent().map(|x| x.to_path_buf())
                };
                if let Some(d) = d {
                    if !dirs.contains(&d) {
                        dirs.push(d);
                    }
                }
            }
            for d in dirs {
                self.import_folder_smart(d);
            }
        }
        self.drag_hover = !ctx.input(|i| i.raw.hovered_files.is_empty());

        self.poll_scans(ctx);
        self.poll_worker();
        self.handle_close_request(ctx);

        // Keyboard shortcuts
        if !ctx.wants_keyboard_input() {
            let cmd = ctx.input(|i| i.modifiers.command);
            if cmd && ctx.input(|i| i.key_pressed(egui::Key::O)) && !self.running {
                self.browse_add_folder();
            }
            if cmd && ctx.input(|i| i.key_pressed(egui::Key::Enter)) && !self.running {
                self.start_export(false);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                if self.running {
                    self.cancel_export();
                } else if self.enlarge_preview {
                    self.enlarge_preview = false;
                } else if self.settings_open {
                    self.settings_open = false;
                }
            }
        }

        // Debounced preview frame loading
        if let Some((item_id, idx, since)) = self.pending_preview {
            if since.elapsed() >= Duration::from_millis(90) {
                self.pending_preview = None;
                self.request_preview_frame(item_id, idx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(35));
            }
        }

        // Arrow keys step frames
        if self.selected_id.is_some()
            && !self.running
            && !ctx.wants_keyboard_input()
            && ctx.memory(|m| m.focused().is_none())
        {
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                self.step_preview_frame(-1);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                self.step_preview_frame(1);
            }
        }

        if self.running || self.importing || self.items.iter().any(|i| i.scanning) {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // 1. Top Unified Header Bar
        egui::TopBottomPanel::top("header_bar")
            .exact_height(46.0)
            .frame(
                egui::Frame::new()
                    .fill(surface())
                    .stroke(egui::Stroke::new(1.0_f32, border()))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| self.draw_header_bar(ui));

        // 2. Bottom Slim Status & Action Bar (+ collapsible Log Drawer)
        let (panel_id, default_h, min_h, max_h) = if self.log_open {
            ("bottom_log_open", 200.0, 150.0, 420.0)
        } else {
            ("bottom_log_closed", 52.0, 50.0, 64.0)
        };
        egui::TopBottomPanel::bottom(panel_id)
            .resizable(self.log_open)
            .default_height(default_h)
            .min_height(min_h)
            .max_height(max_h)
            .frame(
                egui::Frame::new()
                    .fill(surface())
                    .stroke(egui::Stroke::new(1.0_f32, border()))
                    .inner_margin(egui::Margin::symmetric(14, 9)),
            )
            .show(ctx, |ui| self.draw_bottom_bar(ui));

        // 3. Left Collapsible Queue Sidebar
        if self.sidebar_open {
            egui::SidePanel::left("queue_sidebar")
                .resizable(true)
                .default_width(232.0)
                .min_width(196.0)
                .max_width(320.0)
                .frame(
                    egui::Frame::new()
                        .fill(surface())
                        .stroke(egui::Stroke::new(1.0_f32, border()))
                        .inner_margin(egui::Margin::same(10)),
                )
                .show(ctx, |ui| self.draw_queue_sidebar(ui));
        }

        // 4. Right Collapsible Output Inspector
        if self.inspector_open {
            egui::SidePanel::right("output_inspector")
                .resizable(true)
                .default_width(276.0)
                .min_width(248.0)
                .max_width(350.0)
                .frame(
                    egui::Frame::new()
                        .fill(surface())
                        .stroke(egui::Stroke::new(1.0_f32, border()))
                        .inner_margin(egui::Margin::same(12)),
                )
                .show(ctx, |ui| self.draw_inspector(ui));
        }

        // 5. Center Frameless Viewport + Timeline
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(canvas_bg()).inner_margin(0.0))
            .show(ctx, |ui| self.draw_center_viewport(ui));

        // Modals
        self.draw_settings_window(ctx);
        self.draw_enlarge_preview(ctx);
        self.draw_dialog(ctx);

        // Full-window drag overlay
        if self.drag_hover && !self.running {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drag_hover_overlay"),
            ));
            let scrim = if is_dark() {
                egui::Color32::from_rgba_unmultiplied(15, 23, 42, 185)
            } else {
                egui::Color32::from_rgba_unmultiplied(239, 246, 255, 210)
            };
            painter.rect_filled(screen, 0.0, scrim);
            painter.rect_stroke(
                screen.shrink(16.0),
                12.0,
                egui::Stroke::new(2.5_f32, primary()),
                egui::StrokeKind::Inside,
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "松开鼠标以载入 TIF 序列或批量目录",
                egui::FontId::proportional(20.0),
                primary(),
            );
        }
    }
}

/// Launch the desktop GUI.
pub fn run_gui() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([920.0, 600.0])
            .with_title("TIF 图像序列转 AVI 视频工具"),
        ..Default::default()
    };
    eframe::run_native(
        "TIF 图像序列转 AVI 视频工具",
        options,
        Box::new(|cc| Ok(Box::new(TifToAviApp::new(cc)))),
    )
}
