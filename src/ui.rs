//! Modern desktop GUI for TIF to AVI Converter (egui/eframe).

use crate::config::{get_config_path, load_config, save_config, AppConfig};
use crate::converter::{
    convert_tif_to_avi, format_duration, read_preview_rgba, scan_batch_root, scan_tif_folder,
    suggest_output_path, BatchFolderInfo, ConversionOptions, ConversionResult, ConvertError,
    ScanResult,
};
use chrono::Local;
use eframe::egui;
use egui_extras::{Column, TableBuilder};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const ALL_PREFIX_LABEL: &str = "全部 .tif/.tiff 文件（不限前缀）";

// Palette: cool gray-white + tech blue + dark preview area, with optional dark theme.
static DARK_MODE: AtomicBool = AtomicBool::new(false);

fn is_dark() -> bool {
    DARK_MODE.load(Ordering::Relaxed)
}

fn set_dark_mode(dark: bool) {
    DARK_MODE.store(dark, Ordering::Relaxed);
}

fn bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x0F, 0x14, 0x1B)
    } else {
        egui::Color32::from_rgb(0xF5, 0xF7, 0xFA)
    }
}
fn panel() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x16, 0x1D, 0x27)
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    }
}
fn input_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x10, 0x17, 0x20)
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    }
}
fn primary() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x3B, 0x82, 0xF6)
    } else {
        egui::Color32::from_rgb(0x25, 0x63, 0xEB)
    }
}
fn primary_disabled() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x25, 0x3A, 0x55)
    } else {
        egui::Color32::from_rgb(0x93, 0xC5, 0xFD)
    }
}
fn text_color() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0xE6, 0xED, 0xF7)
    } else {
        egui::Color32::from_rgb(0x18, 0x22, 0x30)
    }
}
fn muted() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x94, 0xA3, 0xB8)
    } else {
        egui::Color32::from_rgb(0x66, 0x70, 0x85)
    }
}
fn border() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x2A, 0x36, 0x46)
    } else {
        egui::Color32::from_rgb(0xE2, 0xE8, 0xF0)
    }
}
fn preview_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x0B, 0x0F, 0x14)
    } else {
        egui::Color32::from_rgb(0x17, 0x1C, 0x24)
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
        egui::Color32::from_rgb(0xB4, 0x53, 0x09)
    }
}
fn error() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0xF8, 0x71, 0x71)
    } else {
        egui::Color32::from_rgb(0xB9, 0x1C, 0x1C)
    }
}
fn log_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x11, 0x18, 0x21)
    } else {
        egui::Color32::from_rgb(0xFA, 0xFB, 0xFD)
    }
}
fn soft_blue_bg() -> egui::Color32 {
    if is_dark() {
        egui::Color32::from_rgb(0x1D, 0x2B, 0x3F)
    } else {
        egui::Color32::from_rgb(0xEF, 0xF6, 0xFF)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Single,
    Batch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveJob {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutcomeKind {
    SingleDone,
    BatchDone,
    SingleFailed,
}

#[derive(Debug, Clone)]
struct Outcome {
    kind: OutcomeKind,
    main: String,
    detail: String,
    output_video: String,
    batch_output_dir: String,
    failed_count: usize,
}

struct SingleScanPayload {
    scan: ScanResult,
    preview: Option<(u32, u32, Vec<u8>)>,
}

enum ScanMsg {
    Single {
        token: u64,
        force_auto_prefix: bool,
        silent: bool,
        result: Result<SingleScanPayload, String>,
    },
    Batch {
        token: u64,
        silent: bool,
        root: String,
        result: Result<Vec<BatchFolderInfo>, String>,
    },
    FramePreview {
        token: u64,
        scan_token: u64,
        index: usize,
        result: Result<(u32, u32, Vec<u8>), String>,
    },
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
        item_index: usize,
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

    // Single folder state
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
    preview_filename: String,
    preview_error: Option<String>,
    stat_count: String,
    stat_range: String,
    stat_missing: String,
    stat_resolution: String,
    stat_duration: String,
    single_scanning: bool,
    single_scan_token: u64,
    preview_index: usize,
    preview_loading: bool,
    preview_request_token: u64,
    preview_cache: HashMap<usize, egui::TextureHandle>,
    preview_cache_order: VecDeque<usize>,
    pending_preview: Option<(usize, Instant)>,

    // Batch state
    batch_root: String,
    batch_output_dir: String,
    batch_fps_text: String,
    batch_codec: String,
    batch_resize: bool,
    batch_verify: bool,
    batch_items: Vec<BatchItem>,
    batch_scanning: bool,
    batch_scan_token: u64,
    batch_scan_error: Option<String>,

    // Background scan channel
    scan_tx: Sender<ScanMsg>,
    scan_rx: Receiver<ScanMsg>,

    // Progress / log
    progress: f32,
    progress_text: String,
    log_entries: Vec<LogEntry>,
    log_open: bool,

    // Conversion worker
    running: Option<ActiveJob>,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerMsg>>,
    worker: Option<JoinHandle<()>>,
    job_start: Option<Instant>,
    last_output_video: String,
    last_batch_output_dir: String,
    outcome: Option<Outcome>,

    // Windows / dialogs
    dialog: Option<Dialog>,
    settings_open: bool,
    enlarge_preview: bool,
    allow_close: bool,
    drag_hover: bool,
}

fn format_fps_value(fps: f64) -> String {
    if fps.fract() == 0.0 {
        format!("{}", fps as i64)
    } else {
        format!("{fps}")
    }
}

fn format_fps_display(fps: f64) -> String {
    format_fps_value(fps)
}

fn codec_display(codec: &str) -> &'static str {
    match codec.to_uppercase().as_str() {
        "MJPG" => "MJPG",
        "DIVX" => "DIVX（需 ffmpeg）",
        "IYUV" => "IYUV（无压缩）",
        "XVID" => "XVID（需 ffmpeg）",
        _ => "自动推荐",
    }
}

const CODEC_OPTIONS: [(&str, &str); 5] = [
    ("自动推荐", "AUTO"),
    ("MJPG", "MJPG"),
    ("DIVX（需 ffmpeg）", "DIVX"),
    ("IYUV（无压缩）", "IYUV"),
    ("XVID（需 ffmpeg）", "XVID"),
];

fn configure_fonts(ctx: &egui::Context) {
    // CJK face candidates with explicit TTC face index where needed.
    // Prefer a medium-weight face so Chinese UI text stays crisp at small sizes.
    let cjk_candidates: [(&str, u32); 16] = [
        // Windows
        ("C:\\Windows\\Fonts\\msyh.ttc", 0),
        ("C:\\Windows\\Fonts\\msyh.ttf", 0),
        ("C:\\Windows\\Fonts\\simhei.ttf", 0),
        ("C:\\Windows\\Fonts\\simsun.ttc", 0),
        // macOS: Heiti SC Medium (index 1) gives a balanced medium weight.
        ("/System/Library/Fonts/STHeiti Medium.ttc", 1),
        ("/System/Library/Fonts/PingFang.ttc", 0),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 2),
        ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
        ("/System/Library/Fonts/Supplemental/Arial Unicode.ttf", 0),
        // Linux
        ("/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf", 0),
        ("/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", 2),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", 0),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", 0),
        ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
        ("/System/Library/Fonts/STHeiti Light.ttc", 1),
    ];

    let latin_candidates = [
        // Windows
        "C:\\Windows\\Fonts\\segoeui.ttf",
        // macOS system font
        "/System/Library/Fonts/SFNS.ttf",
        // Linux
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];

    let mut fonts = egui::FontDefinitions::default();

    // Latin/UI font first, so ASCII, digits and arrows use the native-looking face.
    for path in latin_candidates {
        if let Ok(bytes) = fs::read(path) {
            if !bytes.is_empty() {
                fonts.font_data.insert(
                    "latin".to_owned(),
                    egui::FontData::from_owned(bytes).into(),
                );
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .insert(0, "latin".to_owned());
                break;
            }
        }
    }

    // CJK fallback font for Chinese labels and messages.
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
    visuals.window_fill = panel();
    visuals.extreme_bg_color = input_bg();
    visuals.faint_bg_color = if dark {
        egui::Color32::from_rgb(0x1A, 0x22, 0x30)
    } else {
        egui::Color32::from_rgb(0xF1, 0xF5, 0xF9)
    };
    visuals.window_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.override_text_color = Some(text_color());
    visuals.selection.bg_fill = primary();
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);

    visuals.widgets.noninteractive.bg_fill = panel();
    visuals.widgets.noninteractive.weak_bg_fill = panel();
    visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, border());
    visuals.widgets.noninteractive.fg_stroke =
        egui::Stroke::new(1.0_f32, muted());
    visuals.widgets.noninteractive.corner_radius = egui::CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = if dark {
        input_bg()
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    };
    visuals.widgets.inactive.weak_bg_fill = if dark {
        egui::Color32::from_rgb(0x1B, 0x24, 0x30)
    } else {
        egui::Color32::from_rgb(0xF8, 0xFA, 0xFC)
    };
    visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, border());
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
    style.spacing.item_spacing = egui::vec2(10.0, 8.0);
    style.spacing.button_padding = egui::vec2(12.0, 7.0);
    style.spacing.interact_size.y = 34.0;
    style.text_styles.insert(
        egui::TextStyle::Body,
        egui::FontId::new(15.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Button,
        egui::FontId::new(14.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Small,
        egui::FontId::new(12.5, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Heading,
        egui::FontId::new(20.0, egui::FontFamily::Proportional),
    );
    style.text_styles.insert(
        egui::TextStyle::Monospace,
        egui::FontId::new(13.5, egui::FontFamily::Monospace),
    );
    ctx.set_style(style);
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .stroke(egui::Stroke::new(1.0_f32, border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::same(18))
}

fn compact_card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(panel())
        .stroke(egui::Stroke::new(1.0_f32, border()))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(14, 10))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    None,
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
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnStyle {
    Primary,
    Secondary,
    Danger,
    Ghost,
}

fn paint_icon(
    painter: &egui::Painter,
    icon: Icon,
    rect: egui::Rect,
    color: egui::Color32,
) {
    let c = rect.center();
    let scale = (rect.width().min(rect.height()) / 16.0).max(0.6);
    let p = |x: f32, y: f32| egui::pos2(c.x + x * scale, c.y + y * scale);
    let stroke = egui::Stroke::new((1.6 * scale).max(1.1), color);

    match icon {
        Icon::None => {}
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![p(-3.8, -5.6), p(6.0, 0.0), p(-3.8, 5.6)],
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Folder => {
            let pts = [
                p(-7.0, -5.0),
                p(-2.4, -5.0),
                p(-0.8, -2.8),
                p(7.0, -2.8),
                p(7.0, 5.5),
                p(-7.0, 5.5),
                p(-7.0, -5.0),
            ];
            for w in pts.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
        }
        Icon::Cancel => {
            painter.line_segment([p(-5.0, -5.0), p(5.0, 5.0)], stroke);
            painter.line_segment([p(5.0, -5.0), p(-5.0, 5.0)], stroke);
        }
        Icon::Settings => {
            for (y, knob) in [(-5.0, -2.8), (0.0, 3.0), (5.0, -0.8)] {
                painter.line_segment([p(-7.0, y), p(7.0, y)], stroke);
                painter.circle_filled(p(knob, y), 1.8 * scale, color);
            }
        }
        Icon::Refresh => {
            let mut points = Vec::new();
            let start = -std::f32::consts::FRAC_PI_2;
            let end = start + std::f32::consts::PI * 1.45;
            for i in 0..=20 {
                let t = i as f32 / 20.0;
                let a = start + (end - start) * t;
                points.push(egui::pos2(
                    c.x + a.cos() * 6.0 * scale,
                    c.y + a.sin() * 6.0 * scale,
                ));
            }
            for w in points.windows(2) {
                painter.line_segment([w[0], w[1]], stroke);
            }
            if let Some(end_pt) = points.last().copied() {
                painter.line_segment(
                    [end_pt, egui::pos2(end_pt.x - 3.4 * scale, end_pt.y - 1.6 * scale)],
                    stroke,
                );
                painter.line_segment(
                    [end_pt, egui::pos2(end_pt.x + 0.8 * scale, end_pt.y - 3.8 * scale)],
                    stroke,
                );
            }
        }
        Icon::Expand => {
            painter.line_segment([p(-6.0, 6.0), p(-1.5, 1.5)], stroke);
            painter.line_segment([p(-6.0, 6.0), p(-6.0, 1.5)], stroke);
            painter.line_segment([p(-6.0, 6.0), p(-1.5, 6.0)], stroke);
            painter.line_segment([p(6.0, -6.0), p(1.5, -1.5)], stroke);
            painter.line_segment([p(6.0, -6.0), p(6.0, -1.5)], stroke);
            painter.line_segment([p(6.0, -6.0), p(1.5, -6.0)], stroke);
        }
        Icon::List => {
            for y in [-4.8, 0.0, 4.8] {
                painter.line_segment([p(-6.0, y), p(6.0, y)], stroke);
            }
        }
        Icon::More => {
            for x in [-5.0, 0.0, 5.0] {
                painter.circle_filled(p(x, 0.0), 1.3 * scale, color);
            }
        }
        Icon::ChevronLeft => {
            painter.line_segment([p(2.0, -5.0), p(-3.0, 0.0)], stroke);
            painter.line_segment([p(-3.0, 0.0), p(2.0, 5.0)], stroke);
        }
        Icon::ChevronRight => {
            painter.line_segment([p(-2.0, -5.0), p(3.0, 0.0)], stroke);
            painter.line_segment([p(3.0, 0.0), p(-2.0, 5.0)], stroke);
        }
        Icon::Download => {
            painter.line_segment([p(0.0, -6.0), p(0.0, 2.5)], stroke);
            painter.line_segment([p(-3.5, -0.8), p(0.0, 2.7)], stroke);
            painter.line_segment([p(3.5, -0.8), p(0.0, 2.7)], stroke);
            painter.line_segment([p(-6.0, 4.2), p(-6.0, 6.0)], stroke);
            painter.line_segment([p(-6.0, 6.0), p(6.0, 6.0)], stroke);
            painter.line_segment([p(6.0, 4.2), p(6.0, 6.0)], stroke);
        }
    }
}

fn icon_button_response(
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
    let text_color = match style {
        BtnStyle::Primary => egui::Color32::WHITE,
        BtnStyle::Danger => error(),
        BtnStyle::Secondary | BtnStyle::Ghost => {
            if enabled {
                text_color()
            } else {
                muted()
            }
        }
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font, text_color);
    let icon_w = if icon == Icon::None { 0.0 } else { 16.0 };
    let gap = if icon == Icon::None || text.is_empty() { 0.0 } else { 6.0 };
    let pad_x = match style {
        BtnStyle::Ghost => 6.0,
        _ => 12.0,
    };
    let content_w = icon_w + gap + galley.size().x;
    let desired = egui::vec2(
        (content_w + pad_x * 2.0).max(min_width),
        min_height.max(if style == BtnStyle::Ghost { 24.0 } else { 30.0 }),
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
                    primary_disabled()
                } else if hovered {
                    if is_dark() {
                        egui::Color32::from_rgb(0x25, 0x63, 0xEB)
                    } else {
                        egui::Color32::from_rgb(0x1D, 0x4E, 0xD8)
                    }
                } else {
                    primary()
                }
            }
            BtnStyle::Secondary => {
                if hovered {
                    soft_blue_bg()
                } else {
                    panel()
                }
            }
            BtnStyle::Danger => {
                if hovered {
                    if is_dark() {
                        egui::Color32::from_rgb(0x3A, 0x1D, 0x20)
                    } else {
                        egui::Color32::from_rgb(0xFE, 0xE2, 0xE2)
                    }
                } else if is_dark() {
                    egui::Color32::from_rgb(0x2A, 0x17, 0x19)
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
        };
        let painter = ui.painter();
        painter.rect_filled(rect, egui::CornerRadius::same(6), fill);
        if matches!(style, BtnStyle::Secondary | BtnStyle::Danger) {
            let stroke_color = if hovered {
                primary()
            } else if style == BtnStyle::Danger {
                if is_dark() {
                    egui::Color32::from_rgb(0x7F, 0x1D, 0x1D)
                } else {
                    egui::Color32::from_rgb(0xFE, 0xCA, 0xCA)
                }
            } else {
                border()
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
            paint_icon(painter, icon, icon_rect, text_color);
        }
        painter.galley(
            egui::pos2(
                start_x + icon_w + gap,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            text_color,
        );
    }
    response
}

fn primary_icon_button(ui: &mut egui::Ui, icon: Icon, text: &str, enabled: bool) -> bool {
    icon_button_response(
        ui,
        icon,
        text,
        enabled,
        BtnStyle::Primary,
        132.0,
        42.0,
        14.5,
    )
    .clicked()
}

fn secondary_button(ui: &mut egui::Ui, text: &str) -> bool {
    secondary_icon_button(ui, Icon::None, text)
}

fn secondary_icon_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> bool {
    icon_button_response(ui, icon, text, true, BtnStyle::Secondary, 0.0, 36.0, 14.0).clicked()
}

fn compact_secondary_icon_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> bool {
    icon_button_response(ui, icon, text, true, BtnStyle::Secondary, 0.0, 30.0, 13.0).clicked()
}

fn danger_icon_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> bool {
    icon_button_response(ui, icon, text, true, BtnStyle::Danger, 0.0, 36.0, 14.0).clicked()
}

fn ghost_button(ui: &mut egui::Ui, icon: Icon, text: &str) -> bool {
    icon_button_response(ui, icon, text, true, BtnStyle::Ghost, 0.0, 24.0, 12.5).clicked()
}

fn field_label(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(12.5).color(muted()));
}

fn tab_button(ui: &mut egui::Ui, icon: Icon, text: &str, active: bool) -> bool {
    let style = if active {
        BtnStyle::Primary
    } else {
        BtnStyle::Ghost
    };
    icon_button_response(ui, icon, text, true, style, 104.0, 32.0, 13.5).clicked()
}

fn shorten_text(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let head: String = text.chars().take(max_chars.saturating_sub(3)).collect();
        format!("{head}...")
    }
}

fn batch_status_display(item: &BatchItem) -> (String, egui::Color32) {
    if item.status == "待转换" && item.info.missing_indices_count > 0 {
        (
            format!("跳号 {} 帧", item.info.missing_indices_count),
            warn(),
        )
    } else {
        match item.status.as_str() {
            "已完成" => ("已完成".to_string(), success()),
            "失败" => ("失败".to_string(), error()),
            "已取消" => ("已取消".to_string(), muted()),
            "排队中" => ("等待中".to_string(), muted()),
            s if s.starts_with("转换中") => (s.to_string(), primary()),
            s => (s.to_string(), text_color()),
        }
    }
}

impl TifToAviApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        configure_fonts(&cc.egui_ctx);
        let config = load_config(None);
        set_dark_mode(config.dark_mode);
        configure_style(&cc.egui_ctx);
        let (scan_tx, scan_rx) = mpsc::channel();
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
            preview_filename: String::new(),
            preview_error: None,
            stat_count: "-".to_string(),
            stat_range: "-".to_string(),
            stat_missing: "-".to_string(),
            stat_resolution: "-".to_string(),
            stat_duration: "-".to_string(),
            single_scanning: false,
            single_scan_token: 0,
            preview_index: 0,
            preview_loading: false,
            preview_request_token: 0,
            preview_cache: HashMap::new(),
            preview_cache_order: VecDeque::new(),
            pending_preview: None,
            batch_root: config.batch_root.clone(),
            batch_output_dir: config.batch_output_dir.clone(),
            batch_fps_text: format_fps_value(config.fps),
            batch_codec: config.codec.clone(),
            batch_resize: config.resize_to_first,
            batch_verify: config.verify_output,
            batch_items: Vec::new(),
            batch_scanning: false,
            batch_scan_token: 0,
            batch_scan_error: None,
            scan_tx,
            scan_rx,
            progress: 0.0,
            progress_text: String::new(),
            log_entries: Vec::new(),
            log_open: false,
            running: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            worker: None,
            job_start: None,
            last_output_video: String::new(),
            last_batch_output_dir: String::new(),
            outcome: None,
            dialog: None,
            settings_open: false,
            enlarge_preview: false,
            allow_close: false,
            drag_hover: false,
            tab: Tab::Single,
            config,
        };

        let mut app = app;
        app.load_initial_state();
        app
    }

    fn load_initial_state(&mut self) {
        if !self.config.input_folder.is_empty() && Path::new(&self.config.input_folder).is_dir() {
            self.request_single_scan(false, true);
        }
        if !self.config.batch_root.is_empty() && Path::new(&self.config.batch_root).is_dir() {
            self.request_batch_scan(true);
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

    fn effective_batch_codec(&self) -> String {
        let c = self.batch_codec.trim().to_uppercase();
        match c.as_str() {
            "AUTO" | "MJPG" | "DIVX" | "IYUV" | "XVID" => c,
            _ => "AUTO".to_string(),
        }
    }

    fn append_log(&mut self, level: &str, message: &str) {
        let tag = match level {
            "INFO" | "warn()" | "error()" | "success()" => level,
            _ => "INFO",
        };
        if tag == "error()" {
            self.log_open = true;
        }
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
        self.preview_filename.clear();
        self.preview_error = None;
        self.preview_cache.clear();
        self.preview_cache_order.clear();
        self.preview_index = 0;
        self.preview_loading = false;
        self.pending_preview = None;
        self.preview_request_token += 1;
    }

    // ------------------------- Async scanning -------------------------

    fn request_single_scan(&mut self, force_auto_prefix: bool, silent: bool) {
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
        let prefix_arg: Option<String> = if force_auto_prefix || raw_prefix.is_empty() {
            None
        } else if raw_prefix == ALL_PREFIX_LABEL {
            Some(String::new())
        } else {
            Some(raw_prefix)
        };

        self.outcome = None;
        self.single_scan_token += 1;
        let token = self.single_scan_token;
        self.single_scanning = true;
        self.preview_error = None;
        self.preview_request_token += 1;
        self.preview_loading = false;
        self.pending_preview = None;

        let folder_path = PathBuf::from(folder);
        let tx = self.scan_tx.clone();
        thread::spawn(move || {
            let result = (|| -> Result<SingleScanPayload, String> {
                let scan = scan_tif_folder(&folder_path, prefix_arg.as_deref())
                    .map_err(|e| e.to_string())?;
                let preview = read_preview_rgba(&scan.frames[0].filepath, (960, 600)).ok();
                Ok(SingleScanPayload { scan, preview })
            })();
            let _ = tx.send(ScanMsg::Single {
                token,
                force_auto_prefix,
                silent,
                result,
            });
        });
    }

    fn request_batch_scan(&mut self, silent: bool) {
        let root = self.batch_root.trim().to_string();
        if root.is_empty() || !Path::new(&root).is_dir() {
            if !silent {
                self.show_warn("路径无效", "请先选择有效的批量根目录。");
            }
            return;
        }
        self.outcome = None;
        self.batch_scan_token += 1;
        let token = self.batch_scan_token;
        self.batch_scanning = true;
        self.batch_scan_error = None;

        let out_dir = if self.batch_output_dir.trim().is_empty() {
            None
        } else {
            Some(PathBuf::from(self.batch_output_dir.trim()))
        };
        let tx = self.scan_tx.clone();
        let root_for_msg = root.clone();
        thread::spawn(move || {
            let result = scan_batch_root(Path::new(&root), out_dir.as_deref())
                .map_err(|e| e.to_string());
            let _ = tx.send(ScanMsg::Batch {
                token,
                silent,
                root: root_for_msg,
                result,
            });
        });
    }

    fn poll_scans(&mut self, ctx: &egui::Context) {
        let mut messages = Vec::new();
        while let Ok(msg) = self.scan_rx.try_recv() {
            messages.push(msg);
        }
        for msg in messages {
            match msg {
                ScanMsg::Single {
                    token,
                    force_auto_prefix,
                    silent,
                    result,
                } => {
                    if token != self.single_scan_token {
                        continue;
                    }
                    self.single_scanning = false;
                    match result {
                        Ok(payload) => {
                            let scan = payload.scan;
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

                            self.preview_cache.clear();
                            self.preview_cache_order.clear();
                            self.preview_index = 0;
                            self.preview_loading = false;
                            self.pending_preview = None;
                            if let Some((w, h, rgba)) = payload.preview {
                                let image = egui::ColorImage::from_rgba_unmultiplied(
                                    [w as usize, h as usize],
                                    &rgba,
                                );
                                let texture = ctx.load_texture(
                                    format!("preview_{token}_0"),
                                    image,
                                    egui::TextureOptions::LINEAR,
                                );
                                self.insert_preview_cache(0, texture.clone());
                                self.preview_texture = Some(texture);
                                self.preview_error = None;
                            } else {
                                self.preview_texture = None;
                                self.preview_error = Some("首帧预览加载失败".to_string());
                            }
                            self.preview_filename = scan.frames[0].filename.clone();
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
                        Err(msg) => {
                            self.current_scan = None;
                            self.clear_scan_summary();
                            self.preview_error = Some(msg.clone());
                            if !silent {
                                self.append_log("error()", &format!("扫描失败: {msg}"));
                            }
                        }
                    }
                }
                ScanMsg::Batch {
                    token,
                    silent,
                    root,
                    result,
                } => {
                    if token != self.batch_scan_token {
                        continue;
                    }
                    self.batch_scanning = false;
                    match result {
                        Ok(folders) => {
                            self.batch_scan_error = None;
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
                                        "warn()",
                                        &format!(
                                            "目录 {root} 下未发现包含 .tif 文件的直接子文件夹"
                                        ),
                                    );
                                }
                            }
                        }
                        Err(msg) => {
                            self.batch_scan_error = Some(msg.clone());
                            if !silent {
                                self.append_log("error()", &format!("批量扫描失败: {msg}"));
                            }
                        }
                    }
                }
                ScanMsg::FramePreview {
                    token,
                    scan_token,
                    index,
                    result,
                } => {
                    if token != self.preview_request_token || scan_token != self.single_scan_token {
                        continue;
                    }
                    self.preview_loading = false;
                    match result {
                        Ok((w, h, rgba)) => {
                            let image = egui::ColorImage::from_rgba_unmultiplied(
                                [w as usize, h as usize],
                                &rgba,
                            );
                            let texture = ctx.load_texture(
                                format!("preview_frame_{index}_{token}"),
                                image,
                                egui::TextureOptions::LINEAR,
                            );
                            self.insert_preview_cache(index, texture.clone());
                            self.preview_texture = Some(texture);
                            self.preview_error = None;
                        }
                        Err(msg) => {
                            self.preview_error = Some(format!("第 {} 帧预览加载失败: {msg}", index + 1));
                        }
                    }
                }
            }
        }
    }

    fn insert_preview_cache(&mut self, index: usize, texture: egui::TextureHandle) {
        if !self.preview_cache.contains_key(&index) {
            self.preview_cache_order.push_back(index);
        }
        self.preview_cache.insert(index, texture);
        while self.preview_cache_order.len() > 6 {
            if let Some(old) = self.preview_cache_order.pop_front() {
                if old == self.preview_index {
                    self.preview_cache_order.push_back(old);
                    break;
                }
                self.preview_cache.remove(&old);
            }
        }
    }

    fn update_preview_filename_for_index(&mut self, index: usize) {
        if let Some(scan) = &self.current_scan {
            if let Some(frame) = scan.frames.get(index) {
                self.preview_filename = frame.filename.clone();
            }
        }
    }

    fn request_preview_frame(&mut self, index: usize) {
        let scan = match &self.current_scan {
            Some(scan) => scan,
            None => return,
        };
        let frame = match scan.frames.get(index) {
            Some(frame) => frame,
            None => return,
        };
        let path = frame.filepath.clone();
        let scan_token = self.single_scan_token;
        self.preview_request_token += 1;
        let token = self.preview_request_token;
        self.preview_loading = true;
        let tx = self.scan_tx.clone();
        thread::spawn(move || {
            let result = read_preview_rgba(&path, (960, 600))
                .map(|(w, h, rgba)| (w, h, rgba))
                .map_err(|e| e.to_string());
            let _ = tx.send(ScanMsg::FramePreview {
                token,
                scan_token,
                index,
                result,
            });
        });
    }

    fn schedule_preview_frame(&mut self, index: usize) {
        let scan = match &self.current_scan {
            Some(scan) => scan,
            None => return,
        };
        if scan.frames.is_empty() {
            return;
        }
        let index = index.min(scan.frames.len() - 1);
        self.preview_index = index;
        self.update_preview_filename_for_index(index);
        self.pending_preview = None;
        self.preview_request_token += 1;
        if let Some(texture) = self.preview_cache.get(&index) {
            self.preview_texture = Some(texture.clone());
            self.preview_loading = false;
            self.preview_error = None;
        } else {
            self.preview_loading = true;
            self.pending_preview = Some((index, Instant::now()));
        }
    }

    fn step_preview_frame(&mut self, delta: i64) {
        let count = self
            .current_scan
            .as_ref()
            .map(|scan| scan.frames.len())
            .unwrap_or(0);
        if count == 0 {
            return;
        }
        let current = self.preview_index as i64;
        let next = (current + delta).clamp(0, count as i64 - 1) as usize;
        if next != self.preview_index {
            self.schedule_preview_frame(next);
        }
    }

    // ------------------------- File dialog helpers -------------------------

    fn browse_input_folder(&mut self) {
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
            self.output_video = if !self.config.output_folder.is_empty()
                && Path::new(&self.config.output_folder).is_dir()
            {
                Path::new(&self.config.output_folder)
                    .join(format!("{folder_name}_output_video.avi"))
                    .to_string_lossy()
                    .to_string()
            } else {
                suggest_output_path(&chosen).to_string_lossy().to_string()
            };
            self.prefix.clear();
            self.request_single_scan(true, false);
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
            let in_dir = Path::new(self.input_folder.trim());
            if in_dir.is_dir() {
                in_dir.parent().map(|p| p.to_path_buf())
            } else {
                None
            }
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
            self.output_video = chosen.to_string_lossy().to_string();
            self.outcome = None;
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
            self.request_batch_scan(false);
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
            self.outcome = None;
            if !self.batch_root.trim().is_empty() && Path::new(self.batch_root.trim()).is_dir() {
                self.request_batch_scan(true);
            }
        }
    }

    fn handle_dropped_folder(&mut self, dir: PathBuf) {
        if self.running.is_some() {
            return;
        }
        match self.tab {
            Tab::Single => {
                self.input_folder = dir.to_string_lossy().to_string();
                self.output_video = suggest_output_path(&dir).to_string_lossy().to_string();
                self.prefix.clear();
                self.request_single_scan(true, false);
            }
            Tab::Batch => {
                self.batch_root = dir.to_string_lossy().to_string();
                self.request_batch_scan(false);
            }
        }
    }

    // ------------------------- Conversions -------------------------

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

    fn begin_job(&mut self, job: ActiveJob, progress_text: &str) {
        self.cancel_flag.store(false, Ordering::SeqCst);
        self.progress = 0.0;
        self.progress_text = progress_text.to_string();
        self.running = Some(job);
        self.job_start = Some(Instant::now());
        self.outcome = None;
    }

    fn start_single_conversion(&mut self) {
        if self.running.is_some() {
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

        self.begin_job(ActiveJob::Single, "正在准备转换...");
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

    fn launch_batch(&mut self, jobs: Vec<(usize, ConversionOptions)>) {
        let total_jobs = jobs.len();
        self.begin_job(
            ActiveJob::Batch,
            &format!("正在批量转换（共 {total_jobs} 个任务）..."),
        );
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        let cancel = self.cancel_flag.clone();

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
                        item_index: item_idx,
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
                            level: "error()".to_string(),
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

    fn start_batch_conversion(&mut self) {
        if self.running.is_some() {
            return;
        }
        let fps = match Self::parse_fps(&self.batch_fps_text) {
            Ok(v) => v,
            Err(e) => {
                self.show_warn("参数错误", &e);
                return;
            }
        };
        let selected_indices: Vec<usize> = self
            .batch_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.selected)
            .map(|(idx, _)| idx)
            .collect();
        if selected_indices.is_empty() {
            self.show_warn("无选中项", "请先扫描并在队列中勾选至少一个子文件夹。");
            return;
        }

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
        self.launch_batch(jobs);
    }

    fn retry_failed_batch(&mut self) {
        if self.running.is_some() {
            return;
        }
        let failed_indices: Vec<usize> = self
            .batch_items
            .iter()
            .enumerate()
            .filter(|(_, item)| item.status == "失败")
            .map(|(idx, _)| idx)
            .collect();
        if failed_indices.is_empty() {
            self.show_info("提示", "没有失败的任务需要重试。");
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

        let mut jobs: Vec<(usize, ConversionOptions)> = Vec::new();
        for &idx in &failed_indices {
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
        self.launch_batch(jobs);
    }

    fn cancel_conversion(&mut self) {
        if self.running.is_none() {
            return;
        }
        self.cancel_flag.store(true, Ordering::SeqCst);
        self.progress_text = "正在取消，等待当前帧安全退出...".to_string();
        self.append_log("warn()", "已请求取消转换，正在清理临时文件...");
        self.log_open = true;
    }

    fn finish_worker(&mut self) {
        self.running = None;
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
                    "{current} / {total} 帧 · 已用 {} · 剩余约 {} · {filename}",
                    format_duration(elapsed),
                    format_duration(eta)
                );
            }
            WorkerMsg::BatchProgress {
                item_index,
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
                    "任务 {job_index}/{total_jobs} · 帧 {current}/{total} · 已用 {} · {label}",
                    format_duration(elapsed)
                );
                if let Some(item) = self.batch_items.get_mut(item_index) {
                    item.status = format!("转换中 {:.0}%", job_frac * 100.0);
                }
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
                let detail = format!(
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
                self.outcome = Some(Outcome {
                    kind: OutcomeKind::SingleDone,
                    main: format!(
                        "转换完成 · {:.1} MB",
                        result.file_size_bytes as f64 / (1024.0 * 1024.0)
                    ),
                    detail,
                    output_video: result.output_video.clone(),
                    batch_output_dir: String::new(),
                    failed_count: 0,
                });
            }
            WorkerMsg::BatchDone {
                succeeded,
                failed,
                total_jobs,
            } => {
                self.finish_worker();
                self.progress = 100.0;
                let main = if failed > 0 {
                    format!("批量完成 · 成功 {succeeded} · 失败 {failed}")
                } else {
                    format!("批量完成 · {succeeded} 个任务全部成功")
                };
                if failed > 0 {
                    self.log_open = true;
                }
                self.outcome = Some(Outcome {
                    kind: OutcomeKind::BatchDone,
                    main,
                    detail: format!("成功: {succeeded}\n失败: {failed}\n总计: {total_jobs}"),
                    output_video: String::new(),
                    batch_output_dir: self.last_batch_output_dir.clone(),
                    failed_count: failed,
                });
            }
            WorkerMsg::Cancelled(message) => {
                self.finish_worker();
                self.append_log("warn()", &message);
                self.log_open = true;
                self.outcome = None;
                self.progress_text.clear();
            }
            WorkerMsg::Error(message) => {
                self.finish_worker();
                self.append_log("error()", &format!("转换异常: {message}"));
                self.log_open = true;
                self.outcome = Some(Outcome {
                    kind: OutcomeKind::SingleFailed,
                    main: format!("转换失败 · {message}"),
                    detail: message,
                    output_video: self.last_output_video.clone(),
                    batch_output_dir: String::new(),
                    failed_count: 0,
                });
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
                    self.show_error_dialog("导出失败", &format!("无法写入日志文件: {err}"));
                }
            }
        }
    }

    fn show_error_dialog(&mut self, title: &str, message: &str) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Error,
            title: title.to_string(),
            message: message.to_string(),
        });
    }

    fn reset_default_parameters(&mut self) {
        let defaults = AppConfig::default();
        self.fps_text = format_fps_value(defaults.fps);
        self.codec = defaults.codec.clone();
        self.resize_to_first = defaults.resize_to_first;
        self.verify_output = defaults.verify_output;
        self.batch_fps_text = format_fps_value(defaults.fps);
        self.batch_codec = defaults.codec.clone();
        self.batch_resize = defaults.resize_to_first;
        self.batch_verify = defaults.verify_output;
        self.config.fps = defaults.fps;
        self.config.codec = defaults.codec;
        self.config.resize_to_first = defaults.resize_to_first;
        self.config.verify_output = defaults.verify_output;
        save_config(&self.config, None);
        self.outcome = None;
        self.refresh_duration_estimate();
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
                    path.parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or(path.clone())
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
                    path.parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or(path.clone())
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
                path.parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or(path.clone())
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

    // ------------------------- Rendering: windows & overlays -------------------------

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
                ui.set_max_width(540.0);
                ui.add_space(4.0);
                let color = match dialog.kind {
                    DialogKind::Error => error(),
                    DialogKind::Warn => warn(),
                    _ => text_color(),
                };
                ui.add(egui::Label::new(egui::RichText::new(&dialog.message).color(color)));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if dialog.kind == DialogKind::ConfirmExit {
                        if secondary_button(ui, "取消") {
                            close = true;
                        }
                        if danger_icon_button(ui, Icon::Cancel, "退出") {
                            exit = true;
                        }
                    } else if secondary_button(ui, "确定") {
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

    fn draw_settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let mut open = true;
        let mut reset = false;
        let mut dark = self.config.dark_mode;
        let mut dark_changed = false;
        let config_path = get_config_path().to_string_lossy().to_string();
        egui::Window::new("设置")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("外观")
                        .size(12.5)
                        .color(muted()),
                );
                if ui.checkbox(&mut dark, "深色模式").changed() {
                    dark_changed = true;
                }
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("快捷键")
                        .size(12.5)
                        .color(muted()),
                );
                ui.label(
                    egui::RichText::new(
                        "Ctrl/Cmd+O 选择目录 · Ctrl/Cmd+Enter 开始转换 · Esc 取消转换 · 左右方向键逐帧预览",
                    )
                    .size(12.0)
                    .color(muted()),
                );
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("配置文件")
                        .size(12.5)
                        .color(muted()),
                );
                ui.add(egui::Label::new(
                    egui::RichText::new(&config_path).monospace().size(12.0),
                ));
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("TIF → AVI Converter 0.2.0")
                        .strong()
                        .color(text_color()),
                );
                ui.label(
                    egui::RichText::new("Rust + egui 重构版 · 单文件夹与批量转换")
                        .size(12.0)
                        .color(muted()),
                );
                ui.add_space(10.0);
                if secondary_icon_button(ui, Icon::Refresh, "恢复默认参数") {
                    reset = true;
                }
            });
        self.settings_open = open;
        if dark_changed {
            self.config.dark_mode = dark;
            set_dark_mode(dark);
            configure_style(ctx);
            save_config(&self.config, None);
            ctx.request_repaint();
        }
        if reset {
            self.reset_default_parameters();
        }
    }

    fn draw_enlarge_preview(&mut self, ctx: &egui::Context) {
        if !self.enlarge_preview {
            return;
        }
        let mut open = true;
        let texture = self.preview_texture.clone();
        let filename = self.preview_filename.clone();
        egui::Window::new(format!("序列预览 · {filename}"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_size(egui::vec2(920.0, 640.0))
            .show(ctx, |ui| {
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(880.0, 560.0),
                    egui::Sense::hover(),
                );
                let painter = ui.painter_at(rect);
                painter.rect_filled(rect, 8.0, preview_bg());
                if let Some(tex) = &texture {
                    let size = tex.size_vec2();
                    let scale = ((rect.width() - 16.0) / size.x)
                        .min((rect.height() - 16.0) / size.y)
                        .min(1.0);
                    let draw_size = size * scale;
                    let img_rect = egui::Rect::from_center_size(rect.center(), draw_size);
                    painter.image(
                        tex.id(),
                        img_rect,
                        egui::Rect::from_min_max(
                            egui::pos2(0.0, 0.0),
                            egui::pos2(1.0, 1.0),
                        ),
                        egui::Color32::WHITE,
                    );
                }
            });
        self.enlarge_preview = open;
    }

    fn draw_preview_texture(
        rect: egui::Rect,
        texture: &egui::TextureHandle,
        painter: &egui::Painter,
    ) {
        let size = texture.size_vec2();
        let max_w = (rect.width() - 24.0).max(1.0);
        let max_h = (rect.height() - 24.0).max(1.0);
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

    // ------------------------- Top toolbar -------------------------

    fn draw_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("TIF → AVI")
                    .size(18.0)
                    .strong()
                    .color(text_color()),
            );
            ui.add_space(18.0);
            if tab_button(ui, Icon::Folder, "单文件夹", self.tab == Tab::Single) {
                self.tab = Tab::Single;
            }
            if tab_button(ui, Icon::List, "批量转换", self.tab == Tab::Batch) {
                self.tab = Tab::Batch;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(ui, Icon::Settings, "设置") {
                    self.settings_open = true;
                }
            });
        });
    }

    // ------------------------- Single tab -------------------------

    fn draw_single_tab(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui) {
        let viewport_h = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("single_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut pick_input = false;
                let mut scan_now = false;

                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(62.0, 36.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                egui::RichText::new("输入目录")
                                    .size(13.0)
                                    .color(muted()),
                            );
                        },
                    );
                    let field_w = (ui.available_width() - 100.0).max(160.0);
                    let full_input = self.input_folder.trim().to_string();
                    let resp = ui
                        .add_sized(
                            [field_w, 36.0],
                            egui::TextEdit::singleline(&mut self.input_folder)
                                .hint_text("选择或拖入包含 TIF 序列的文件夹")
                                .vertical_align(egui::Align::Center),
                        )
                        .on_hover_text(if full_input.is_empty() {
                            "输入目录"
                        } else {
                            &full_input
                        });
                    if resp.changed() {
                        self.outcome = None;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        scan_now = true;
                    }
                    if secondary_icon_button(ui, Icon::Folder, "选择目录") {
                        pick_input = true;
                    }
                });

                if pick_input {
                    self.browse_input_folder();
                }
                if scan_now {
                    self.request_single_scan(false, false);
                }

                if self.drag_hover {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("松开鼠标即可载入文件夹")
                            .color(primary())
                            .strong(),
                    );
                }

                ui.add_space(10.0);

                let workspace_h = (viewport_h - 64.0).max(420.0);
                let total_w = ui.available_width();
                let spacing = ui.spacing().item_spacing.x;
                let gap = 16.0;
                let usable = (total_w - gap - spacing * 2.0 - 2.0).max(600.0);
                let left_w = (usable * 0.36).floor().max(300.0);
                let right_w = (usable - left_w).max(300.0);

                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(left_w, workspace_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(left_w);
                            ui.set_max_width(left_w);
                            self.draw_single_settings(ui, workspace_h);
                        },
                    );
                    ui.add_space(gap);
                    ui.allocate_ui_with_layout(
                        egui::vec2(right_w, workspace_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(right_w);
                            ui.set_max_width(right_w);
                            self.draw_single_preview(ui);
                        },
                    );
                });
            });
    }

    fn draw_single_settings(&mut self, ui: &mut egui::Ui, workspace_h: f32) {
        let mut pick_output = false;
        let mut chosen_prefix: Option<String> = None;
        let mut scan_prefix = false;
        let mut fps_preset: Option<&'static str> = None;
        let mut chosen_codec: Option<String> = None;

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height((workspace_h - 40.0).max(280.0));
            ui.label(
                egui::RichText::new("转换设置")
                    .size(15.5)
                    .strong()
                    .color(text_color()),
            );
            ui.add_space(6.0);

            field_label(ui, "文件前缀");
            ui.horizontal(|ui| {
                let edit_w = (ui.available_width() - 40.0).max(120.0);
                let resp = ui.add_sized(
                    [edit_w, 34.0],
                    egui::TextEdit::singleline(&mut self.prefix)
                        .hint_text("自动识别")
                        .vertical_align(egui::Align::Center),
                );
                if resp.changed() {
                    self.outcome = None;
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    scan_prefix = true;
                }
                egui::ComboBox::from_id_salt("prefix_pick")
                    .width(32.0)
                    .selected_text("")
                    .show_ui(ui, |ui| {
                        for p in &self.detected_prefixes.clone() {
                            if ui.selectable_label(self.prefix == *p, p).clicked() {
                                chosen_prefix = Some(p.clone());
                            }
                        }
                        if ui
                            .selectable_label(
                                self.prefix == ALL_PREFIX_LABEL,
                                ALL_PREFIX_LABEL,
                            )
                            .clicked()
                        {
                            chosen_prefix = Some(ALL_PREFIX_LABEL.to_string());
                        }
                    });
            });

            ui.add_space(8.0);
            field_label(ui, "视频帧率");
            ui.horizontal(|ui| {
                let resp = ui.add_sized(
                    [86.0, 34.0],
                    egui::TextEdit::singleline(&mut self.fps_text)
                        .vertical_align(egui::Align::Center),
                );
                if resp.changed() {
                    self.outcome = None;
                    self.refresh_duration_estimate();
                }
                egui::ComboBox::from_id_salt("fps_pick")
                    .width(32.0)
                    .selected_text("")
                    .show_ui(ui, |ui| {
                        for p in ["10", "15", "24", "25", "30", "60"] {
                            if ui
                                .selectable_label(self.fps_text.trim() == p, p)
                                .clicked()
                            {
                                fps_preset = Some(p);
                            }
                        }
                    });
                ui.label(egui::RichText::new("FPS").size(12.5).color(muted()));
            });

            ui.add_space(8.0);
            field_label(ui, "视频编码");
            egui::ComboBox::from_id_salt("codec_pick")
                .selected_text(codec_display(&self.codec))
                .width(ui.available_width().max(160.0))
                .show_ui(ui, |ui| {
                    for (label, value) in CODEC_OPTIONS {
                        if ui
                            .selectable_label(self.codec == value, label)
                            .clicked()
                        {
                            chosen_codec = Some(value.to_string());
                        }
                    }
                });

            ui.add_space(6.0);
            egui::CollapsingHeader::new(
                egui::RichText::new("高级设置").size(13.0).color(text_color()),
            )
            .default_open(false)
            .show(ui, |ui| {
                if ui
                    .checkbox(&mut self.resize_to_first, "尺寸不一致时自动缩放")
                    .changed()
                {
                    self.outcome = None;
                }
                if ui
                    .checkbox(&mut self.verify_output, "转换后校验视频完整性")
                    .changed()
                {
                    self.outcome = None;
                }
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("编码策略")
                        .size(12.0)
                        .color(muted()),
                );
                ui.label(
                    egui::RichText::new("MJPG → DIVX → IYUV → XVID")
                        .monospace()
                        .size(12.0)
                        .color(muted()),
                );
            });

            ui.add_space(6.0);
            field_label(ui, "输出文件");
            let full_path = self.output_video.trim().to_string();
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
                let edit_w = (ui.available_width() - 42.0).max(120.0);
                let tooltip = if full_path.is_empty() {
                    "输出文件完整路径".to_string()
                } else {
                    full_path.clone()
                };
                let resp = ui
                    .add_sized(
                        [edit_w, 34.0],
                        egui::TextEdit::singleline(&mut filename)
                            .hint_text("输出文件名.avi")
                            .vertical_align(egui::Align::Center),
                    )
                    .on_hover_text(tooltip);
                if resp.changed() {
                    let new_name = filename.trim();
                    if new_name.is_empty() {
                        self.output_video.clear();
                    } else {
                        let parent = Path::new(&full_path).parent();
                        self.output_video = match parent {
                            Some(p) if !p.as_os_str().is_empty() => {
                                p.join(new_name).to_string_lossy().to_string()
                            }
                            _ => new_name.to_string(),
                        };
                    }
                    self.outcome = None;
                }
                if icon_button_response(
                    ui,
                    Icon::More,
                    "",
                    true,
                    BtnStyle::Secondary,
                    34.0,
                    34.0,
                    12.0,
                )
                .on_hover_text("选择输出位置")
                .clicked()
                {
                    pick_output = true;
                }
            });
        });

        if let Some(p) = chosen_prefix {
            self.prefix = p;
            self.outcome = None;
            self.request_single_scan(false, false);
        }
        if scan_prefix {
            self.request_single_scan(false, false);
        }
        if let Some(p) = fps_preset {
            self.fps_text = p.to_string();
            self.outcome = None;
            self.refresh_duration_estimate();
        }
        if let Some(codec) = chosen_codec {
            self.codec = codec;
            self.outcome = None;
        }
        if pick_output {
            self.browse_output_video();
        }
    }

    fn draw_single_preview(&mut self, ui: &mut egui::Ui) {
        let mut pick_input = false;
        let mut enlarge = false;
        let mut new_preview_index = self.preview_index;
        let frame_total = self
            .current_scan
            .as_ref()
            .map(|scan| scan.frames.len())
            .unwrap_or(0);
        let full_filename = self.preview_filename.clone();

        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("序列预览")
                        .size(15.5)
                        .strong()
                        .color(text_color()),
                );
                if self.preview_loading && !self.single_scanning {
                    ui.spinner();
                }
                if !full_filename.is_empty() {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(shorten_text(&full_filename, 34))
                                .size(12.0)
                                .color(muted()),
                        )
                        .truncate(),
                    )
                    .on_hover_text(&full_filename);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let enabled = self.preview_texture.is_some() && !self.single_scanning;
                    if icon_button_response(
                        ui,
                        Icon::Expand,
                        "放大",
                        enabled,
                        BtnStyle::Ghost,
                        0.0,
                        24.0,
                        12.0,
                    )
                    .on_hover_text("放大预览")
                    .clicked()
                    {
                        enlarge = true;
                    }
                });
            });

            ui.add_space(4.0);
            let preview_h = (ui.available_height() - 122.0).max(220.0);
            let width = ui.available_width().max(200.0);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(width, preview_h),
                egui::Sense::hover(),
            );
            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 8.0, preview_bg());

            if self.drag_hover {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "松开以载入 TIF 文件夹",
                    egui::FontId::proportional(17.0),
                    primary_disabled(),
                );
            } else if self.single_scanning {
                let y_offset = rect.center().y - 10.0;
                painter.text(
                    egui::pos2(rect.center().x, y_offset),
                    egui::Align2::CENTER_CENTER,
                    "正在扫描序列...",
                    egui::FontId::proportional(14.0),
                    egui::Color32::from_rgb(0xC7, 0xD2, 0xE0),
                );
            } else if let Some(texture) = &self.preview_texture {
                Self::draw_preview_texture(rect, texture, &painter);
            } else {
                let center = rect.center();
                let message = if let Some(err) = &self.preview_error {
                    format!("无法加载预览\n{err}")
                } else if self.preview_loading {
                    "正在加载预览...".to_string()
                } else {
                    "将 TIF 文件夹拖放到这里".to_string()
                };
                if self.preview_error.is_none() {
                    let icon_center = center + egui::vec2(0.0, -46.0);
                    let icon_color = egui::Color32::from_rgb(0x8A, 0x96, 0xA8);
                    let stroke = egui::Stroke::new(2.0_f32, icon_color);
                    painter.circle_stroke(icon_center, 22.0, stroke);
                    painter.line_segment(
                        [
                            icon_center + egui::vec2(0.0, -10.0),
                            icon_center + egui::vec2(0.0, 10.0),
                        ],
                        stroke,
                    );
                    painter.line_segment(
                        [
                            icon_center + egui::vec2(-7.0, 3.0),
                            icon_center + egui::vec2(0.0, 10.0),
                        ],
                        stroke,
                    );
                    painter.line_segment(
                        [
                            icon_center + egui::vec2(7.0, 3.0),
                            icon_center + egui::vec2(0.0, 10.0),
                        ],
                        stroke,
                    );
                }
                painter.text(
                    center,
                    egui::Align2::CENTER_CENTER,
                    message,
                    egui::FontId::proportional(15.0),
                    egui::Color32::from_rgb(0xE2, 0xE8, 0xF0),
                );
                if self.preview_error.is_none() && !self.preview_loading {
                    let btn_rect = egui::Rect::from_center_size(
                        center + egui::vec2(0.0, 52.0),
                        egui::vec2(136.0, 38.0),
                    );
                    let resp = ui.put(
                        btn_rect,
                        egui::Button::new(
                            egui::RichText::new("选择文件夹")
                                .color(egui::Color32::WHITE)
                                .strong(),
                        )
                        .fill(primary())
                        .stroke(egui::Stroke::NONE)
                        .min_size(egui::vec2(136.0, 38.0)),
                    );
                    if resp.clicked() {
                        pick_input = true;
                    }
                    painter.text(
                        center + egui::vec2(0.0, 94.0),
                        egui::Align2::CENTER_CENTER,
                        "支持 .tif / .tiff 图像序列",
                        egui::FontId::proportional(12.0),
                        egui::Color32::from_rgb(0x8A, 0x96, 0xA8),
                    );
                }
            }

            ui.add_space(6.0);

            // Frame slider row
            if frame_total > 0 {
                let last = frame_total - 1;
                new_preview_index = new_preview_index.min(last);
                let mut slider_changed = false;
                let enabled = frame_total > 1 && !self.single_scanning;
                ui.horizontal(|ui| {
                    if icon_button_response(
                        ui,
                        Icon::ChevronLeft,
                        "",
                        enabled && new_preview_index > 0,
                        BtnStyle::Secondary,
                        28.0,
                        28.0,
                        12.0,
                    )
                    .on_hover_text("上一帧 (←)")
                    .clicked()
                    {
                        new_preview_index = new_preview_index.saturating_sub(1);
                        slider_changed = true;
                    }
                    let slider_w = (ui.available_width() - 118.0).max(100.0);
                    ui.scope(|ui| {
                        ui.spacing_mut().slider_width = slider_w;
                        ui.spacing_mut().interact_size.y = 14.0;
                        ui.visuals_mut().widgets.inactive.bg_fill = border();
                        ui.visuals_mut().widgets.inactive.fg_stroke =
                            egui::Stroke::new(1.5_f32, primary());
                        ui.visuals_mut().widgets.hovered.bg_fill = primary();
                        ui.visuals_mut().widgets.hovered.fg_stroke =
                            egui::Stroke::new(1.5_f32, egui::Color32::WHITE);
                        ui.visuals_mut().widgets.active.bg_fill = primary();
                        ui.visuals_mut().widgets.active.fg_stroke =
                            egui::Stroke::new(1.5_f32, egui::Color32::WHITE);
                        let resp = ui.add_enabled(
                            enabled,
                            egui::Slider::new(&mut new_preview_index, 0..=last)
                                .show_value(false)
                                .trailing_fill(true),
                        );
                        if resp.changed() {
                            slider_changed = true;
                        }
                    });
                    if icon_button_response(
                        ui,
                        Icon::ChevronRight,
                        "",
                        enabled && new_preview_index < last,
                        BtnStyle::Secondary,
                        28.0,
                        28.0,
                        12.0,
                    )
                    .on_hover_text("下一帧 (→)")
                    .clicked()
                    {
                        new_preview_index = (new_preview_index + 1).min(last);
                        slider_changed = true;
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "{} / {}",
                            new_preview_index + 1,
                            frame_total
                        ))
                        .monospace()
                        .size(12.0)
                        .color(muted()),
                    );
                });
                if slider_changed {
                    self.pending_preview = Some((new_preview_index, Instant::now()));
                    self.preview_index = new_preview_index;
                    self.update_preview_filename_for_index(new_preview_index);
                    self.preview_request_token += 1;
                    if let Some(texture) = self.preview_cache.get(&new_preview_index) {
                        self.preview_texture = Some(texture.clone());
                        self.preview_loading = false;
                        self.preview_error = None;
                        self.pending_preview = None;
                    } else {
                        self.preview_loading = true;
                    }
                }
            } else {
                ui.add_space(28.0);
            }

            ui.add_space(6.0);

            // Equal-width metrics row
            let stats: [(&str, String); 3] = [
                ("帧数", self.stat_count.clone()),
                ("分辨率", self.stat_resolution.clone()),
                ("预计时长", self.stat_duration.clone()),
            ];
            ui.columns(3, |columns| {
                for (idx, (key, value)) in stats.iter().enumerate() {
                    columns[idx].vertical(|ui| {
                        ui.label(
                            egui::RichText::new(value)
                                .size(18.0)
                                .strong()
                                .monospace()
                                .color(text_color()),
                        );
                        ui.label(
                            egui::RichText::new(*key)
                                .size(12.0)
                                .color(muted()),
                        );
                    });
                }
            });

            ui.add_space(4.0);
            let (status_text, status_color) = if self.single_scanning {
                ("正在扫描序列...".to_string(), muted())
            } else if self.current_scan.is_some() {
                let scan = self.current_scan.as_ref().unwrap();
                if scan.missing_indices_count > 0 {
                    (
                        format!(
                            "检测到 {} 个索引跳号（{} ~ {}）",
                            scan.missing_indices_count, scan.start_index, scan.end_index
                        ),
                        warn(),
                    )
                } else {
                    (
                        format!(
                            "序列连续，未检测到跳号（索引 {} ~ {}）",
                            scan.start_index, scan.end_index
                        ),
                        success(),
                    )
                }
            } else if let Some(err) = &self.preview_error {
                (format!("扫描失败: {err}"), error())
            } else {
                ("等待选择输入目录".to_string(), muted())
            };
            ui.label(
                egui::RichText::new(status_text)
                    .size(12.5)
                    .color(status_color),
            );
        });

        if pick_input {
            self.browse_input_folder();
        }
        if enlarge {
            self.enlarge_preview = true;
        }
    }

    // ------------------------- Batch tab -------------------------

    fn draw_batch_tab(&mut self, ui: &mut egui::Ui) {
        let viewport_h = ui.available_height();
        egui::ScrollArea::vertical()
            .id_salt("batch_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut pick_root = false;
                let mut pick_output = false;
                let mut scan_now = false;
                let mut chosen_codec: Option<String> = None;
                let mut fps_preset: Option<&'static str> = None;

                compact_card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui.label(
                        egui::RichText::new("批量目录设置")
                            .size(15.0)
                            .strong()
                            .color(text_color()),
                    );
                    ui.add_space(0.0);
                    let running = self.running.is_some();

                    ui.add_enabled_ui(!running, |ui| {
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(56.0, 30.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("根目录")
                                            .size(13.0)
                                            .color(muted()),
                                    );
                                },
                            );
                            let field_w = (ui.available_width() - 98.0).max(160.0);
                            let resp = ui.add_sized(
                                [field_w, 30.0],
                                egui::TextEdit::singleline(&mut self.batch_root)
                                    .hint_text("选择包含多个 TIF 序列子文件夹的根目录")
                                    .vertical_align(egui::Align::Center),
                            );
                            if resp.changed() {
                                self.outcome = None;
                            }
                            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                                scan_now = true;
                            }
                            if compact_secondary_icon_button(ui, Icon::Folder, "选择目录") {
                                pick_root = true;
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.allocate_ui_with_layout(
                                egui::vec2(56.0, 30.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new("输出到")
                                            .size(13.0)
                                            .color(muted()),
                                    );
                                },
                            );
                            let field_w = (ui.available_width() - 112.0).max(160.0);
                            let resp = ui.add_sized(
                                [field_w, 30.0],
                                egui::TextEdit::singleline(&mut self.batch_output_dir)
                                    .hint_text("默认输出到根目录")
                                    .vertical_align(egui::Align::Center),
                            );
                            if resp.changed() {
                                self.outcome = None;
                            }
                            if compact_secondary_icon_button(ui, Icon::Folder, "更改位置") {
                                pick_output = true;
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(egui::RichText::new("帧率").size(13.0).color(muted()));
                            let resp = ui.add_sized(
                                [70.0, 30.0],
                                egui::TextEdit::singleline(&mut self.batch_fps_text)
                                    .vertical_align(egui::Align::Center),
                            );
                            if resp.changed() {
                                self.outcome = None;
                            }
                            egui::ComboBox::from_id_salt("batch_fps_pick")
                                .width(30.0)
                                .selected_text("")
                                .show_ui(ui, |ui| {
                                    for p in ["10", "15", "24", "25", "30", "60"] {
                                        if ui
                                            .selectable_label(self.batch_fps_text.trim() == p, p)
                                            .clicked()
                                        {
                                            fps_preset = Some(p);
                                        }
                                    }
                                });
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new("编码").size(13.0).color(muted()));
                            egui::ComboBox::from_id_salt("batch_codec_pick")
                                .selected_text(codec_display(&self.batch_codec))
                                .width(160.0)
                                .show_ui(ui, |ui| {
                                    for (label, value) in CODEC_OPTIONS {
                                        if ui
                                            .selectable_label(
                                                self.batch_codec == value,
                                                label,
                                            )
                                            .clicked()
                                        {
                                            chosen_codec = Some(value.to_string());
                                        }
                                    }
                                });
                            ui.add_space(4.0);
                            egui::CollapsingHeader::new(
                                egui::RichText::new("高级设置").size(13.0).color(text_color()),
                            )
                            .default_open(false)
                            .show(ui, |ui| {
                                if ui
                                    .checkbox(
                                        &mut self.batch_resize,
                                        "尺寸不一致时自动缩放",
                                    )
                                    .changed()
                                {
                                    self.outcome = None;
                                }
                                if ui
                                    .checkbox(
                                        &mut self.batch_verify,
                                        "转换后校验视频完整性",
                                    )
                                    .changed()
                                {
                                    self.outcome = None;
                                }
                            });
                        });
                    });
                });

                if pick_root {
                    self.browse_batch_root();
                }
                if pick_output {
                    self.browse_batch_output();
                }
                if scan_now {
                    self.request_batch_scan(false);
                }
                if let Some(p) = fps_preset {
                    self.batch_fps_text = p.to_string();
                    self.outcome = None;
                }
                if let Some(codec) = chosen_codec {
                    self.batch_codec = codec;
                    self.outcome = None;
                }

                ui.add_space(8.0);

                let total_tasks = self.batch_items.len();
                let selected_count = self.batch_items.iter().filter(|i| i.selected).count();
                let mut select_all = false;
                let mut invert_selection = false;
                let mut remove_selected = false;
                let mut retry_failed = false;

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!("转换队列  {total_tasks} 个任务"))
                            .size(15.5)
                            .strong()
                            .color(text_color()),
                    );
                    if selected_count > 0 {
                        ui.label(
                            egui::RichText::new(format!("已选 {selected_count}"))
                                .size(12.0)
                                .color(muted()),
                        );
                    }
                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| {
                            let enabled = self.running.is_none() && !self.batch_scanning;
                            if ui
                                .add_enabled(
                                    enabled && !self.batch_items.is_empty(),
                                    egui::Button::new(
                                        egui::RichText::new("移除").size(12.0),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                remove_selected = true;
                            }
                            if ui
                                .add_enabled(
                                    enabled && !self.batch_items.is_empty(),
                                    egui::Button::new(
                                        egui::RichText::new("反选").size(12.0),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                invert_selection = true;
                            }
                            if ui
                                .add_enabled(
                                    enabled && !self.batch_items.is_empty(),
                                    egui::Button::new(
                                        egui::RichText::new("全选").size(12.0),
                                    )
                                    .frame(false),
                                )
                                .clicked()
                            {
                                select_all = true;
                            }
                            if self.batch_items.iter().any(|i| i.status == "失败") {
                                if ui
                                    .add_enabled(
                                        enabled,
                                        egui::Button::new(
                                            egui::RichText::new("仅重试失败")
                                                .size(12.0)
                                                .color(primary()),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    retry_failed = true;
                                }
                            }
                        },
                    );
                });

                ui.add_space(4.0);

                let queue_height = (viewport_h - 206.0).max(200.0);
                let batch_scanning = self.batch_scanning;
                let batch_scan_error = self.batch_scan_error.clone();
                let batch_empty = self.batch_items.is_empty();
                let enabled = self.running.is_none();
                let fps_for_estimate = Self::parse_fps(&self.batch_fps_text).unwrap_or(30.0);
                let row_count = self.batch_items.len();
                let items = &self.batch_items;
                let mut toggle: Option<usize> = None;

                compact_card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if batch_scanning {
                        ui.add_space(20.0);
                        ui.vertical_centered(|ui| {
                            ui.spinner();
                            ui.add_space(6.0);
                            ui.label(
                                egui::RichText::new("正在扫描子文件夹...")
                                    .color(muted()),
                            );
                        });
                        ui.add_space(20.0);
                    } else if let Some(err) = &batch_scan_error {
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(format!("扫描失败: {err}"))
                                .color(error()),
                        );
                        ui.add_space(12.0);
                    } else if batch_empty {
                        ui.add_space(24.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                egui::RichText::new(
                                    "选择根目录后自动扫描包含 TIF 序列的子文件夹",
                                )
                                .color(muted()),
                            );
                        });
                        ui.add_space(24.0);
                    } else {
                        TableBuilder::new(ui)
                            .striped(true)
                            .resizable(false)
                            .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                            .column(Column::exact(46.0))
                            .column(Column::remainder().at_least(150.0))
                            .column(Column::exact(84.0))
                            .column(Column::exact(124.0))
                            .column(Column::exact(88.0))
                            .column(Column::remainder().at_least(110.0))
                            .min_scrolled_height(queue_height)
                            .max_scroll_height(queue_height)
                            .header(28.0, |mut header| {
                                let header_text = |text: &str| {
                                    egui::RichText::new(text)
                                        .size(12.0)
                                        .color(muted())
                                };
                                header.col(|ui| {
                                    ui.label(header_text("选择"));
                                });
                                header.col(|ui| {
                                    ui.label(header_text("文件夹名称"));
                                });
                                header.col(|ui| {
                                    ui.label(header_text("图像数量"));
                                });
                                header.col(|ui| {
                                    ui.label(header_text("分辨率"));
                                });
                                header.col(|ui| {
                                    ui.label(header_text("预计时长"));
                                });
                                header.col(|ui| {
                                    ui.label(header_text("状态"));
                                });
                            })
                            .body(|body| {
                                body.rows(32.0, row_count, |mut row| {
                                    let idx = row.index();
                                    let item = &items[idx];
                                    row.col(|ui| {
                                        let mut selected = item.selected;
                                        if ui
                                            .add_enabled(
                                                enabled,
                                                egui::Checkbox::without_text(&mut selected),
                                            )
                                            .changed()
                                        {
                                            toggle = Some(idx);
                                        }
                                    });
                                    row.col(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&item.info.folder_name)
                                                    .strong()
                                                    .color(text_color()),
                                            )
                                            .truncate(),
                                        )
                                        .on_hover_text(&item.info.folder_name);
                                    });
                                    row.col(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}",
                                                item.info.file_count
                                            ))
                                            .monospace(),
                                        );
                                    });
                                    row.col(|ui| {
                                        let res = if item.info.width > 0
                                            && item.info.height > 0
                                        {
                                            format!(
                                                "{} × {}",
                                                item.info.width, item.info.height
                                            )
                                        } else {
                                            "-".to_string()
                                        };
                                        ui.label(
                                            egui::RichText::new(res).monospace(),
                                        );
                                    });
                                    row.col(|ui| {
                                        let seconds =
                                            item.info.file_count as f64 / fps_for_estimate;
                                        ui.label(
                                            egui::RichText::new(format!("{seconds:.1} s"))
                                                .monospace(),
                                        );
                                    });
                                    row.col(|ui| {
                                        let (status_text, color) =
                                            batch_status_display(item);
                                        ui.horizontal(|ui| {
                                            let (dot_rect, _) = ui.allocate_exact_size(
                                                egui::vec2(8.0, 8.0),
                                                egui::Sense::hover(),
                                            );
                                            ui.painter().circle_filled(
                                                dot_rect.center(),
                                                4.0,
                                                color,
                                            );
                                            ui.label(
                                                egui::RichText::new(status_text)
                                                    .color(color),
                                            );
                                        });
                                    });
                                });
                            });
                    }
                });

                if let Some(idx) = toggle {
                    if let Some(item) = self.batch_items.get_mut(idx) {
                        item.selected = !item.selected;
                    }
                }
                if select_all {
                    for item in &mut self.batch_items {
                        item.selected = true;
                    }
                }
                if invert_selection {
                    for item in &mut self.batch_items {
                        item.selected = !item.selected;
                    }
                }
                if remove_selected {
                    self.batch_items.retain(|item| !item.selected);
                    self.outcome = None;
                }
                if retry_failed {
                    self.retry_failed_batch();
                }
            });
    }

    // ------------------------- Bottom status bar & log -------------------------

    fn single_ready_summary(&self) -> String {
        if let Some(scan) = &self.current_scan {
            let fps = Self::parse_fps(&self.fps_text).ok();
            let duration = fps
                .map(|f| format!("{:.1} 秒", scan.frames.len() as f64 / f))
                .unwrap_or_else(|| "--".to_string());
            let fps_text = fps
                .map(format_fps_display)
                .unwrap_or_else(|| "--".to_string());
            format!(
                "{} 帧 · 预计时长 {} · {} FPS · {}",
                scan.frames.len(),
                duration,
                fps_text,
                self.effective_codec()
            )
        } else {
            "请选择包含 TIF 序列的文件夹".to_string()
        }
    }

    fn draw_bottom_bar(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<&'static str> = None;
        let mut clear_log = false;
        let mut export_log = false;

        let running_kind = self.running;
        let outcome = self.outcome.clone();

        if let Some(kind) = running_kind {
            let pct = self.progress.clamp(0.0, 100.0);
            ui.horizontal(|ui| {
                let label = match kind {
                    ActiveJob::Single => "正在转换",
                    ActiveJob::Batch => "正在批量转换",
                };
                ui.label(
                    egui::RichText::new(label)
                        .size(14.0)
                        .strong()
                        .color(text_color()),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if danger_icon_button(ui, Icon::Cancel, "取消转换") {
                        action = Some("cancel");
                    }
                    ui.label(
                        egui::RichText::new(format!("{pct:.0}%"))
                            .monospace()
                            .strong()
                            .color(primary()),
                    );
                });
            });
            ui.add_space(4.0);
            let bar_width = ui.available_width();
            ui.add_sized(
                [bar_width, 10.0],
                egui::ProgressBar::new(pct / 100.0)
                    .fill(primary())
                    .corner_radius(5),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(&self.progress_text)
                    .size(12.0)
                    .color(muted()),
            );
        } else if let Some(out) = outcome {
            ui.horizontal(|ui| {
                let color = match out.kind {
                    OutcomeKind::SingleDone | OutcomeKind::BatchDone => success(),
                    OutcomeKind::SingleFailed => error(),
                };
                ui.label(
                    egui::RichText::new(&out.main)
                        .size(14.0)
                        .strong()
                        .color(color),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    match out.kind {
                        OutcomeKind::SingleDone => {
                            if primary_icon_button(ui, Icon::Play, "播放视频", true) {
                                action = Some("play");
                            }
                            if secondary_icon_button(ui, Icon::Folder, "打开文件夹") {
                                action = Some("open_single");
                            }
                        }
                        OutcomeKind::BatchDone => {
                            if out.failed_count > 0 {
                                if primary_icon_button(ui, Icon::Refresh, "仅重试失败任务", true) {
                                    action = Some("retry_failed");
                                }
                            } else if primary_icon_button(ui, Icon::Play, "开始批量转换", true) {
                                action = Some("start_batch");
                            }
                            if secondary_icon_button(ui, Icon::Folder, "打开文件夹") {
                                action = Some("open_batch");
                            }
                        }
                        OutcomeKind::SingleFailed => {
                            if primary_icon_button(ui, Icon::Refresh, "重新转换", true) {
                                action = Some("start_single");
                            }
                            if secondary_icon_button(ui, Icon::List, "查看详情") {
                                action = Some("view_details");
                            }
                        }
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                let batch_mode = self.tab == Tab::Batch;
                let scanning = if batch_mode {
                    self.batch_scanning
                } else {
                    self.single_scanning
                };
                if scanning {
                    ui.spinner();
                    let text = if batch_mode {
                        "正在扫描子文件夹..."
                    } else {
                        "正在扫描序列..."
                    };
                    ui.label(egui::RichText::new(text).color(muted()));
                } else if batch_mode {
                    let selected = self.batch_items.iter().filter(|i| i.selected).count();
                    let ready = !self.batch_items.is_empty() && selected > 0;
                    let color = if ready { success() } else { muted() };
                    ui.label(
                        egui::RichText::new("已就绪")
                            .strong()
                            .color(color),
                    );
                    let summary = if self.batch_items.is_empty() {
                        "请选择批量根目录".to_string()
                    } else {
                        format!(
                            "{} 个子文件夹 · 已选 {} 个",
                            self.batch_items.len(),
                            selected
                        )
                    };
                    ui.label(egui::RichText::new(summary).size(12.5).color(muted()));
                } else {
                    let ready = self
                        .current_scan
                        .is_some()
                        && Path::new(self.input_folder.trim()).is_dir();
                    let color = if ready { success() } else { muted() };
                    ui.label(
                        egui::RichText::new("已就绪")
                            .strong()
                            .color(color),
                    );
                    ui.label(
                        egui::RichText::new(self.single_ready_summary())
                            .size(12.5)
                            .color(muted()),
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if batch_mode {
                        let selected = self.batch_items.iter().filter(|i| i.selected).count();
                        let enabled = !self.batch_scanning
                            && self.running.is_none()
                            && selected > 0
                            && Path::new(self.batch_root.trim()).is_dir();
                        if primary_icon_button(ui, Icon::Play, "开始批量转换", enabled) {
                            action = Some("start_batch");
                        }
                    } else {
                        let enabled = !self.single_scanning
                            && self.running.is_none()
                            && Path::new(self.input_folder.trim()).is_dir();
                        if primary_icon_button(ui, Icon::Play, "开始转换", enabled) {
                            action = Some("start_single");
                        }
                    }
                });
            });
        }

        ui.add_space(4.0);
        ui.separator();
        ui.horizontal(|ui| {
            let log_label = if self.log_open {
                format!("运行日志 ({}) · 收起", self.log_entries.len())
            } else {
                format!("运行日志 ({}) · 展开", self.log_entries.len())
            };
            if ghost_button(ui, Icon::List, &log_label) {
                self.log_open = !self.log_open;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(ui, Icon::Download, "导出日志") {
                    export_log = true;
                }
                if ghost_button(ui, Icon::Cancel, "清空日志") {
                    clear_log = true;
                }
            });
        });

        if self.log_open {
            ui.add_space(2.0);
            egui::Frame::new()
                .fill(log_bg())
                .corner_radius(egui::CornerRadius::same(6))
                .inner_margin(egui::Margin::same(8))
                .show(ui, |ui| {
                    let height = (ui.available_height() - 16.0).max(40.0);
                    egui::ScrollArea::vertical()
                        .id_salt("log_scroll")
                        .stick_to_bottom(true)
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.log_entries.is_empty() {
                                ui.label(
                                    egui::RichText::new("暂无日志")
                                        .size(12.0)
                                        .color(muted()),
                                );
                            }
                            for entry in &self.log_entries {
                                let color = match entry.level.as_str() {
                                    "warn()" => warn(),
                                    "error()" => error(),
                                    "success()" => success(),
                                    _ => text_color(),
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
        }

        // Apply actions after UI closures end.
        if clear_log {
            self.log_entries.clear();
        }
        if export_log {
            self.export_log();
        }
        if let Some(action) = action {
            match action {
                "start_single" => self.start_single_conversion(),
                "start_batch" => self.start_batch_conversion(),
                "cancel" => self.cancel_conversion(),
                "retry_failed" => self.retry_failed_batch(),
                "play" => {
                    let path = if let Some(out) = &self.outcome {
                        if !out.output_video.is_empty() {
                            out.output_video.clone()
                        } else {
                            self.last_output_video.clone()
                        }
                    } else {
                        self.last_output_video.clone()
                    };
                    if let Err(e) = Self::play_video(&path) {
                        self.show_warn("提示", &e);
                    }
                }
                "open_single" => {
                    let target = if let Some(out) = &self.outcome {
                        if !out.output_video.is_empty() {
                            out.output_video.clone()
                        } else {
                            self.last_output_video.clone()
                        }
                    } else {
                        self.last_output_video.clone()
                    };
                    Self::open_in_explorer(&target);
                }
                "open_batch" => {
                    let target = if let Some(out) = &self.outcome {
                        if !out.batch_output_dir.is_empty() {
                            out.batch_output_dir.clone()
                        } else {
                            self.last_batch_output_dir.clone()
                        }
                    } else {
                        self.last_batch_output_dir.clone()
                    };
                    let target = if target.is_empty() {
                        if !self.batch_output_dir.trim().is_empty() {
                            self.batch_output_dir.trim().to_string()
                        } else {
                            self.batch_root.trim().to_string()
                        }
                    } else {
                        target
                    };
                    Self::open_in_explorer(&target);
                }
                "view_details" => {
                    if let Some(out) = &self.outcome {
                        let detail = out.detail.clone();
                        self.show_error_dialog("转换失败详情", &detail);
                    }
                }
                _ => {}
            }
        }
    }
}

impl eframe::App for TifToAviApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Handle folder drag & drop.
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(path) = dropped.into_iter().next() {
            let dir = if path.is_dir() {
                Some(path)
            } else {
                path.parent().map(|p| p.to_path_buf())
            };
            if let Some(dir) = dir {
                self.handle_dropped_folder(dir);
            }
        }
        self.drag_hover = !ctx.input(|i| i.raw.hovered_files.is_empty());

        self.poll_scans(ctx);
        self.poll_worker();
        self.handle_close_request(ctx);

        // Global keyboard shortcuts.
        if !ctx.wants_keyboard_input() {
            let cmd = ctx.input(|i| i.modifiers.command);
            if cmd && ctx.input(|i| i.key_pressed(egui::Key::O)) && self.running.is_none() {
                match self.tab {
                    Tab::Single => self.browse_input_folder(),
                    Tab::Batch => self.browse_batch_root(),
                }
            }
            if cmd && ctx.input(|i| i.key_pressed(egui::Key::Enter)) && self.running.is_none() {
                match self.tab {
                    Tab::Single if !self.single_scanning => self.start_single_conversion(),
                    Tab::Batch if !self.batch_scanning => self.start_batch_conversion(),
                    _ => {}
                }
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && self.running.is_some() {
                self.cancel_conversion();
            }
        }

        // Debounced frame preview loading while dragging the slider.
        if let Some((idx, since)) = self.pending_preview {
            if since.elapsed() >= Duration::from_millis(110) {
                self.pending_preview = None;
                self.request_preview_frame(idx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(40));
            }
        }

        // Arrow keys step through frames when no text field is focused.
        if self.tab == Tab::Single
            && self.current_scan.is_some()
            && self.running.is_none()
            && !self.single_scanning
            && !ctx.wants_keyboard_input()
            && ctx.memory(|m| m.focused().is_none())
        {
            let left = ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft));
            let right = ctx.input(|i| i.key_pressed(egui::Key::ArrowRight));
            if left {
                self.step_preview_frame(-1);
            }
            if right {
                self.step_preview_frame(1);
            }
        }

        if self.running.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // Top toolbar
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::new()
                    .fill(panel())
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                self.draw_toolbar(ui);
            });

        // Bottom status bar + collapsible, resizable log panel.
        let (panel_id, default_h, min_h, max_h) = match (self.log_open, self.running.is_some()) {
            (false, false) => ("bottom_collapsed_idle", 98.0, 84.0, 180.0),
            (false, true) => ("bottom_collapsed_running", 140.0, 120.0, 200.0),
            (true, false) => ("bottom_open_idle", 190.0, 150.0, 420.0),
            (true, true) => ("bottom_open_running", 224.0, 170.0, 440.0),
        };
        egui::TopBottomPanel::bottom(panel_id)
            .resizable(true)
            .default_height(default_h)
            .min_height(min_h)
            .max_height(max_h)
            .frame(
                egui::Frame::new()
                    .fill(panel())
                    .inner_margin(egui::Margin::symmetric(20, 10)),
            )
            .show(ctx, |ui| {
                self.draw_bottom_bar(ui);
            });

        // Central workspace
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(bg())
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| match self.tab {
                Tab::Single => self.draw_single_tab(ctx, ui),
                Tab::Batch => self.draw_batch_tab(ui),
            });

        self.draw_settings_window(ctx);
        self.draw_enlarge_preview(ctx);
        self.draw_dialog(ctx);

        if self.pending_preview.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
}

impl TifToAviApp {
    fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && self.running.is_some()
            && !self.allow_close
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dialog = Some(Dialog {
                kind: DialogKind::ConfirmExit,
                title: "确认退出".to_string(),
                message: "当前仍有视频转换任务正在运行，确定要取消并退出吗？".to_string(),
            });
        }
    }
}

/// Launch the desktop GUI.
pub fn run_gui() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1080.0, 720.0])
            .with_min_inner_size([960.0, 640.0])
            .with_title("TIF 图像序列转 AVI 视频工具"),
        ..Default::default()
    };
    eframe::run_native(
        "TIF 图像序列转 AVI 视频工具",
        options,
        Box::new(|cc| Ok(Box::new(TifToAviApp::new(cc)))),
    )
}
