//! Core TIF image sequence to AVI video conversion engine.

use crate::avi::{self, AviWriter, FfmpegEncoder, NativeCodec};
use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;
use thiserror::Error;

pub const SUPPORTED_EXTENSIONS: [&str; 2] = [".tif", ".tiff"];
pub const DEFAULT_CODECS: [&str; 4] = ["MJPG", "DIVX", "IYUV", "XVID"];

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("转换已取消: {0}")]
    Cancelled(String),
    #[error("{0}")]
    Message(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

impl ConvertError {
    pub fn msg(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FrameItem {
    pub filename: String,
    pub index: usize,
    pub filepath: PathBuf,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ScanResult {
    pub input_folder: PathBuf,
    pub prefix: String,
    pub detected_prefixes: Vec<(String, usize)>,
    pub frames: Vec<FrameItem>,
    pub start_index: usize,
    pub end_index: usize,
    pub missing_indices_count: usize,
    pub width: u32,
    pub height: u32,
}

impl ScanResult {
    /// Return normalized timeline positions (0.0..=1.0), missing frame counts,
    /// previous frame index, and next frame index for each index gap.
    pub fn missing_gap_details(&self) -> Vec<(f32, usize, usize, usize)> {
        if self.frames.len() < 2 || self.missing_indices_count == 0 {
            return Vec::new();
        }
        let denom = (self.frames.len() - 1) as f32;
        let mut gaps = Vec::new();
        for (i, w) in self.frames.windows(2).enumerate() {
            if w[1].index > w[0].index + 1 {
                let missing = w[1].index - w[0].index - 1;
                let pos = ((i as f32) + 0.5) / denom;
                gaps.push((pos.clamp(0.0, 1.0), missing, w[0].index, w[1].index));
            }
        }
        gaps
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mp4Mode {
    VisualLossless,
    MathLossless,
    RemuxCopy,
}

impl Mp4Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mp4Mode::VisualLossless => "visual_lossless",
            Mp4Mode::MathLossless => "math_lossless",
            Mp4Mode::RemuxCopy => "remux_copy",
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Mp4Mode::VisualLossless => "视觉无损 · 高兼容（推荐）",
            Mp4Mode::MathLossless => "数学无损 · 科研存档（CRF 0）",
            Mp4Mode::RemuxCopy => "极速无损封装（零重编码）",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Mp4Mode::VisualLossless => "视觉无损",
            Mp4Mode::MathLossless => "数学无损",
            Mp4Mode::RemuxCopy => "极速封装",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Mp4Options {
    pub input_avi: String,
    pub output_mp4: String,
    pub mode: Mp4Mode,
    pub preset: String,
    pub faststart: bool,
    pub keep_audio: bool,
    pub keep_source_avi: bool,
    pub ffmpeg_path: String,
}

impl Default for Mp4Options {
    fn default() -> Self {
        Self {
            input_avi: String::new(),
            output_mp4: String::new(),
            mode: Mp4Mode::VisualLossless,
            preset: "medium".to_string(),
            faststart: true,
            keep_audio: true,
            keep_source_avi: true,
            ffmpeg_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct Mp4Result {
    pub input_avi: String,
    pub output_mp4: String,
    pub mode: Mp4Mode,
    pub source_codec: String,
    pub width: u32,
    pub height: u32,
    pub frame_count: usize,
    pub source_size_bytes: u64,
    pub output_size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ConversionOptions {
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

impl Default for ConversionOptions {
    fn default() -> Self {
        Self {
            input_folder: String::new(),
            output_video: String::new(),
            prefix: String::new(),
            fps: 30.0,
            codec: "AUTO".to_string(),
            resize_to_first: true,
            verify_output: true,
            also_export_mp4: false,
            mp4_mode: Mp4Mode::VisualLossless,
            mp4_preset: "medium".to_string(),
            mp4_faststart: true,
            ffmpeg_path: String::new(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ConversionResult {
    pub output_video: String,
    pub codec_used: String,
    pub total_matched: usize,
    pub added_frames: usize,
    pub skipped_frames: usize,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration_seconds: f64,
    pub file_size_bytes: u64,
    pub verified: bool,
    pub verified_frame_count: Option<usize>,
    pub output_mp4: Option<String>,
    pub mp4_size_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct BatchFolderInfo {
    pub folder_name: String,
    pub folder_path: PathBuf,
    pub prefix: String,
    pub file_count: usize,
    pub output_path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub missing_indices_count: usize,
}

#[derive(Debug, Clone)]
pub struct BgrImage {
    pub width: u32,
    pub height: u32,
    /// Contiguous BGR24 pixel data.
    pub data: Vec<u8>,
}

impl BgrImage {
    fn to_rgb_image(&self) -> RgbImage {
        let mut rgb = Vec::with_capacity(self.data.len());
        for px in self.data.chunks_exact(3) {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        RgbImage::from_raw(self.width, self.height, rgb).expect("BGR->RGB buffer size mismatch")
    }

    fn from_rgb_image(img: &RgbImage) -> Self {
        let mut data = Vec::with_capacity(img.as_raw().len());
        for px in img.as_raw().chunks_exact(3) {
            data.push(px[2]);
            data.push(px[1]);
            data.push(px[0]);
        }
        Self {
            width: img.width(),
            height: img.height(),
            data,
        }
    }

    fn resize(&self, width: u32, height: u32) -> Self {
        let rgb = self.to_rgb_image();
        let resized = image::imageops::resize(&rgb, width, height, FilterType::Triangle);
        Self::from_rgb_image(&resized)
    }
}

fn specific_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(.*_T)\d+\.tiff?$").expect("valid regex"))
}

fn generic_prefix_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)^(.*?)(\d+)\.tiff?$").expect("valid regex"))
}

fn digits_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\d+").expect("valid regex"))
}

fn emit_log<L: FnMut(&str, &str)>(log: &mut L, level: &str, message: impl AsRef<str>) {
    log(level, message.as_ref());
}

fn natural_sort_key(text: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut current = String::new();
    let mut is_digits: Option<bool> = None;
    for ch in text.chars() {
        let digit = ch.is_ascii_digit();
        if is_digits.is_some() && is_digits != Some(digit) {
            push_natural_part(&mut key, &current, is_digits.unwrap());
            current.clear();
        }
        is_digits = Some(digit);
        current.push(ch);
    }
    if !current.is_empty() {
        push_natural_part(&mut key, &current, is_digits.unwrap_or(false));
    }
    key
}

fn push_natural_part(key: &mut Vec<(u8, u64, String)>, part: &str, is_digits: bool) {
    if is_digits {
        let value = part.parse::<u64>().unwrap_or(u64::MAX);
        key.push((0, value, String::new()));
    } else {
        key.push((1, 0, part.to_lowercase()));
    }
}

/// Lexically normalize an absolute path (resolves `.` and `..` without touching the filesystem).
fn absolute_lexical(path: &Path) -> PathBuf {
    let joined = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let mut out = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Suggest default AVI output path matching the original script convention.
pub fn suggest_output_path(input_folder: &Path) -> PathBuf {
    let clean = absolute_lexical(input_folder);
    let parent = clean.parent().map(|p| p.to_path_buf());
    let folder_name = clean.file_name().and_then(|n| n.to_str());
    match (parent, folder_name) {
        (Some(parent), Some(name)) if parent != clean => {
            parent.join(format!("{name}_output_video.avi"))
        }
        _ => clean.join("output_video.avi"),
    }
}

/// Detect common filename prefixes sorted by frequency descending.
pub fn detect_prefixes(tif_files: &[String]) -> Vec<(String, usize)> {
    let mut specific_counts: HashMap<String, usize> = HashMap::new();
    let mut generic_counts: HashMap<String, usize> = HashMap::new();

    for name in tif_files {
        if let Some(caps) = specific_prefix_re().captures(name) {
            if let Some(m) = caps.get(1) {
                *specific_counts.entry(m.as_str().to_string()).or_default() += 1;
                continue;
            }
        }
        if let Some(caps) = generic_prefix_re().captures(name) {
            if let Some(m) = caps.get(1) {
                if !m.as_str().is_empty() {
                    *generic_counts.entry(m.as_str().to_string()).or_default() += 1;
                }
            }
        }
    }

    let mut combined = if !specific_counts.is_empty() {
        let mut merged = specific_counts;
        for (k, v) in generic_counts {
            *merged.entry(k).or_default() += v;
        }
        merged
    } else {
        generic_counts
    };

    let mut list: Vec<(String, usize)> = combined.drain().collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list
}

/// Extract numeric frame index from filename given an optional prefix.
pub fn extract_number(filename: &str, prefix: &str) -> Option<usize> {
    if !prefix.is_empty() {
        if !filename.starts_with(prefix) {
            return None;
        }
        let rest = &filename[prefix.len()..];
        let m = digits_re().find(rest)?;
        return m.as_str().parse::<usize>().ok();
    }
    let stem = Path::new(filename).file_stem()?.to_str()?;
    let last = digits_re().find_iter(stem).last()?;
    last.as_str().parse::<usize>().ok()
}

fn normalize_u16_to_u8(values: &[u16]) -> Vec<u8> {
    let max_val = values.iter().copied().max().unwrap_or(0);
    values
        .iter()
        .map(|&v| {
            if max_val <= 255 {
                v as u8
            } else {
                (v >> 8) as u8
            }
        })
        .collect()
}

fn normalize_f32_to_u8(values: &[f32]) -> Vec<u8> {
    let finite: Vec<f32> = values
        .iter()
        .map(|&v| {
            if v.is_nan() {
                0.0
            } else if v == f32::INFINITY {
                255.0
            } else if v == f32::NEG_INFINITY {
                0.0
            } else {
                v
            }
        })
        .collect();
    let min_val = finite.iter().copied().fold(f32::INFINITY, f32::min);
    let max_val = finite.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    if 0.0 <= min_val && max_val <= 1.0 {
        finite
            .iter()
            .map(|&v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
            .collect()
    } else {
        finite
            .iter()
            .map(|&v| v.round().clamp(0.0, 255.0) as u8)
            .collect()
    }
}

fn gray_to_bgr(gray: &[u8], width: u32, height: u32) -> BgrImage {
    let mut data = Vec::with_capacity(gray.len() * 3);
    for &l in gray {
        data.push(l);
        data.push(l);
        data.push(l);
    }
    BgrImage {
        width,
        height,
        data,
    }
}

fn drop_alpha_gray_to_bgr(interleaved: &[u8], width: u32, height: u32) -> BgrImage {
    let mut gray = Vec::with_capacity(width as usize * height as usize);
    for chunk in interleaved.chunks_exact(2) {
        gray.push(chunk[0]);
    }
    gray_to_bgr(&gray, width, height)
}

fn rgb_like_to_bgr(interleaved: &[u8], channels: usize, width: u32, height: u32) -> BgrImage {
    let mut data = Vec::with_capacity(width as usize * height as usize * 3);
    for chunk in interleaved.chunks_exact(channels) {
        data.push(chunk[2]);
        data.push(chunk[1]);
        data.push(chunk[0]);
    }
    BgrImage {
        width,
        height,
        data,
    }
}

fn dynamic_image_to_bgr(img: DynamicImage) -> Result<BgrImage, ConvertError> {
    let (width, height) = (img.width(), img.height());
    let bgr = match img {
        DynamicImage::ImageLuma8(buf) => gray_to_bgr(buf.as_raw(), width, height),
        DynamicImage::ImageLumaA8(buf) => drop_alpha_gray_to_bgr(buf.as_raw(), width, height),
        DynamicImage::ImageRgb8(buf) => rgb_like_to_bgr(buf.as_raw(), 3, width, height),
        DynamicImage::ImageRgba8(buf) => rgb_like_to_bgr(buf.as_raw(), 4, width, height),
        DynamicImage::ImageLuma16(buf) => {
            let raw = buf.as_raw();
            let values: Vec<u16> = raw.to_vec();
            let u8s = normalize_u16_to_u8(&values);
            gray_to_bgr(&u8s, width, height)
        }
        DynamicImage::ImageLumaA16(buf) => {
            let raw = buf.as_raw();
            let u8s = normalize_u16_to_u8(raw);
            drop_alpha_gray_to_bgr(&u8s, width, height)
        }
        DynamicImage::ImageRgb16(buf) => {
            let raw = buf.as_raw();
            let u8s = normalize_u16_to_u8(raw);
            rgb_like_to_bgr(&u8s, 3, width, height)
        }
        DynamicImage::ImageRgba16(buf) => {
            let raw = buf.as_raw();
            let u8s = normalize_u16_to_u8(raw);
            rgb_like_to_bgr(&u8s, 4, width, height)
        }
        DynamicImage::ImageRgb32F(buf) => {
            let raw = buf.as_raw();
            let u8s = normalize_f32_to_u8(raw);
            rgb_like_to_bgr(&u8s, 3, width, height)
        }
        DynamicImage::ImageRgba32F(buf) => {
            let raw = buf.as_raw();
            let u8s = normalize_f32_to_u8(raw);
            rgb_like_to_bgr(&u8s, 4, width, height)
        }
        other => {
            let rgba = other.to_rgba8();
            rgb_like_to_bgr(rgba.as_raw(), 4, width, height)
        }
    };
    Ok(bgr)
}

fn read_tiff_dimensions_direct(filepath: &Path) -> Option<(u32, u32)> {
    let file = fs::File::open(filepath).ok()?;
    let mut decoder = tiff::decoder::Decoder::new(BufReader::new(file)).ok()?;
    let (w, h) = decoder.dimensions().ok()?;
    if w > 0 && h > 0 {
        Some((w, h))
    } else {
        None
    }
}

fn new_ffmpeg_cmd(ffmpeg_bin: &Path) -> Command {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

fn read_image_size_via_ffmpeg(filepath: &Path, custom_ffmpeg: Option<&str>) -> Option<(u32, u32)> {
    let ffmpeg_bin = avi::resolve_ffmpeg_executable(custom_ffmpeg)?;
    let out = new_ffmpeg_cmd(&ffmpeg_bin)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(filepath)
        .args(["-frames:v", "1", "-f", "image2pipe", "-vcodec", "bmp", "pipe:1"])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() < 26 || &out.stdout[0..2] != b"BM" {
        return None;
    }
    let w_raw = i32::from_le_bytes(out.stdout[18..22].try_into().ok()?);
    let h_raw = i32::from_le_bytes(out.stdout[22..26].try_into().ok()?);
    if w_raw <= 0 || h_raw == 0 {
        return None;
    }
    Some((w_raw as u32, h_raw.unsigned_abs()))
}

fn read_image_bgr_via_ffmpeg(
    filepath: &Path,
    custom_ffmpeg: Option<&str>,
) -> Result<BgrImage, ConvertError> {
    let (w, h) = read_tiff_dimensions_direct(filepath)
        .or_else(|| read_image_size_via_ffmpeg(filepath, custom_ffmpeg))
        .ok_or_else(|| ConvertError::msg("无法通过 FFmpeg 解析图像尺寸"))?;
    let ffmpeg_bin = avi::resolve_ffmpeg_executable(custom_ffmpeg)
        .ok_or_else(|| ConvertError::msg("未检测到可用 FFmpeg"))?;
    let out = new_ffmpeg_cmd(&ffmpeg_bin)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(filepath)
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "bgr24", "pipe:1"])
        .output()
        .map_err(|e| ConvertError::msg(format!("FFmpeg 解码启动失败: {e}")))?;
    if !out.status.success() {
        return Err(ConvertError::msg("FFmpeg 解码失败"));
    }
    let expected = (w as usize)
        .checked_mul(h as usize)
        .and_then(|px| px.checked_mul(3))
        .ok_or_else(|| ConvertError::msg("图像尺寸溢出"))?;
    if out.stdout.len() != expected {
        return Err(ConvertError::msg(format!(
            "FFmpeg 输出字节数不匹配: {} != {expected}",
            out.stdout.len()
        )));
    }
    Ok(BgrImage {
        width: w,
        height: h,
        data: out.stdout,
    })
}

/// Read an image via the `image` crate (falling back to FFmpeg for unsupported TIFF colorspaces)
/// and return contiguous uint8 BGR.
pub fn read_image_bgr_with_ffmpeg(
    filepath: &Path,
    custom_ffmpeg: Option<&str>,
) -> Result<BgrImage, ConvertError> {
    let filename = filepath
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("<unknown>");
    match image::open(filepath) {
        Ok(img) => dynamic_image_to_bgr(img),
        Err(orig_err) => {
            if let Ok(bgr) = read_image_bgr_via_ffmpeg(filepath, custom_ffmpeg) {
                return Ok(bgr);
            }
            Err(ConvertError::msg(format!("无法读取 {filename}: {orig_err}")))
        }
    }
}

/// Read an image via the `image` crate (with automatic FFmpeg fallback) and return contiguous uint8 BGR.
pub fn read_image_bgr(filepath: &Path) -> Result<BgrImage, ConvertError> {
    read_image_bgr_with_ffmpeg(filepath, None)
}

/// Read (width, height) of an image.
pub fn read_image_size(filepath: &Path) -> Result<(u32, u32), ConvertError> {
    if let Ok((w, h)) = image::image_dimensions(filepath) {
        if w > 0 && h > 0 {
            return Ok((w, h));
        }
        return Err(ConvertError::msg(format!("非法图像尺寸: {w}x{h}")));
    }
    if let Some((w, h)) = read_tiff_dimensions_direct(filepath) {
        return Ok((w, h));
    }
    let img = match image::open(filepath) {
        Ok(img) => img,
        Err(e) => {
            if let Some((w, h)) = read_image_size_via_ffmpeg(filepath, None) {
                return Ok((w, h));
            }
            return Err(ConvertError::msg(format!(
                "无法解析图像尺寸: {} ({e})",
                filepath.display()
            )));
        }
    };
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err(ConvertError::msg(format!("非法图像尺寸: {w}x{h}")));
    }
    Ok((w, h))
}

/// Read a frame and encode it as a compact JPEG preview suitable for binary IPC transfer.
/// Returns (width, height, jpeg_bytes).
pub fn read_preview_jpeg(
    filepath: &Path,
    max_size: (u32, u32),
    quality: u8,
) -> Result<(u32, u32, Vec<u8>), ConvertError> {
    let bgr = read_image_bgr(filepath)?;
    let rgb = bgr.to_rgb_image();
    let (w, h) = (rgb.width(), rgb.height());
    let scale = ((max_size.0 as f64 / w as f64).min(max_size.1 as f64 / h as f64)).min(1.0);
    let img = if scale < 1.0 {
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        image::imageops::resize(&rgb, nw, nh, FilterType::Triangle)
    } else {
        rgb
    };
    let (iw, ih) = (img.width(), img.height());
    if iw > u16::MAX as u32 || ih > u16::MAX as u32 {
        return Err(ConvertError::msg("预览分辨率超出 JPEG 编码上限"));
    }
    let mut jpeg = Vec::new();
    {
        let mut encoder = jpeg_encoder::Encoder::new(&mut jpeg, quality.clamp(40, 98));
        encoder.set_progressive(false);
        encoder
            .encode(
                img.as_raw(),
                iw as u16,
                ih as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| ConvertError::msg(format!("JPEG 预览编码失败: {e}")))?;
    }
    Ok((iw, ih, jpeg))
}

/// Scan folder for TIF/TIFF files, detect prefixes, sort frames, and read dimensions.
pub fn scan_tif_folder(
    input_folder: &Path,
    prefix: Option<&str>,
) -> Result<ScanResult, ConvertError> {
    let folder = absolute_lexical(input_folder);
    if !folder.is_dir() {
        return Err(ConvertError::msg(format!(
            "输入文件夹不存在: {}",
            folder.display()
        )));
    }

    let mut tif_files: Vec<String> = Vec::new();
    for entry in fs::read_dir(&folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if SUPPORTED_EXTENSIONS
            .iter()
            .any(|ext| lower.ends_with(ext))
        {
            tif_files.push(name);
        }
    }
    if tif_files.is_empty() {
        return Err(ConvertError::msg(format!(
            "文件夹中未找到 .tif/.tiff 图像文件: {}",
            folder.display()
        )));
    }
    tif_files.sort();

    let detected_prefixes = detect_prefixes(&tif_files);
    let effective_prefix = match prefix {
        None => detected_prefixes
            .first()
            .map(|(p, _)| p.clone())
            .unwrap_or_default(),
        Some(p) => p.to_string(),
    };

    let frames: Vec<FrameItem>;
    let start_index: usize;
    let end_index: usize;
    let missing_indices_count: usize;

    if !effective_prefix.is_empty() {
        let matched_files: Vec<&String> = tif_files
            .iter()
            .filter(|f| f.starts_with(&effective_prefix))
            .collect();
        if matched_files.is_empty() {
            return Err(ConvertError::msg(format!(
                "未找到匹配前缀 '{effective_prefix}' 的 .tif 文件"
            )));
        }

        let mut matched: Vec<FrameItem> = Vec::new();
        for fname in matched_files {
            if let Some(idx) = extract_number(fname, &effective_prefix) {
                matched.push(FrameItem {
                    filename: fname.clone(),
                    index: idx,
                    filepath: folder.join(fname),
                });
            }
        }
        if matched.is_empty() {
            return Err(ConvertError::msg(format!(
                "无法从匹配前缀 '{effective_prefix}' 的文件名中提取数字索引号"
            )));
        }
        matched.sort_by(|a, b| a.index.cmp(&b.index).then_with(|| a.filename.cmp(&b.filename)));
        start_index = matched[0].index;
        end_index = matched[matched.len() - 1].index;
        let unique: HashSet<usize> = matched.iter().map(|f| f.index).collect();
        missing_indices_count = (end_index - start_index + 1).saturating_sub(unique.len());
        frames = matched;
    } else {
        let indexed_pairs: Vec<(Option<usize>, String)> = tif_files
            .iter()
            .map(|fname| (extract_number(fname, ""), fname.clone()))
            .collect();
        if indexed_pairs.iter().all(|(idx, _)| idx.is_some()) {
            let mut matched: Vec<FrameItem> = indexed_pairs
                .into_iter()
                .map(|(idx, fname)| FrameItem {
                    index: idx.unwrap(),
                    filepath: folder.join(&fname),
                    filename: fname,
                })
                .collect();
            matched
                .sort_by(|a, b| a.index.cmp(&b.index).then_with(|| a.filename.cmp(&b.filename)));
            start_index = matched[0].index;
            end_index = matched[matched.len() - 1].index;
            let unique: HashSet<usize> = matched.iter().map(|f| f.index).collect();
            missing_indices_count = (end_index - start_index + 1).saturating_sub(unique.len());
            frames = matched;
        } else {
            let mut sorted_names = tif_files.clone();
            sorted_names.sort_by_key(|name| natural_sort_key(name));
            frames = sorted_names
                .into_iter()
                .enumerate()
                .map(|(pos, fname)| FrameItem {
                    index: pos + 1,
                    filepath: folder.join(&fname),
                    filename: fname,
                })
                .collect();
            start_index = 1;
            end_index = frames.len();
            missing_indices_count = 0;
        }
    }

    let (width, height) = read_image_size(&frames[0].filepath)?;
    Ok(ScanResult {
        input_folder: folder,
        prefix: effective_prefix,
        detected_prefixes,
        frames,
        start_index,
        end_index,
        missing_indices_count,
        width,
        height,
    })
}

fn open_video_writer<L: FnMut(&str, &str)>(
    output_path: &Path,
    fps: f64,
    size: (u32, u32),
    codec: &str,
    ffmpeg_path: &str,
    log: &mut L,
) -> Result<(VideoEncoder, String), ConvertError> {
    let requested = codec.trim().to_uppercase();
    let requested = if requested.is_empty() {
        "AUTO".to_string()
    } else {
        requested
    };
    let candidates: Vec<String> = if requested == "AUTO" {
        DEFAULT_CODECS.iter().map(|s| s.to_string()).collect()
    } else {
        vec![requested]
    };

    for candidate in &candidates {
        match candidate.as_str() {
            "MJPG" => match AviWriter::new(output_path, size.0, size.1, fps, NativeCodec::Mjpg) {
                Ok(writer) => {
                    emit_log(log, "INFO", format!("使用编码器: {candidate}"));
                    return Ok((VideoEncoder::Native(writer), candidate.clone()));
                }
                Err(e) => {
                    emit_log(log, "WARN", format!("编码器 {candidate} 初始化异常: {e}"));
                }
            },
            "IYUV" => {
                if size.0 % 2 != 0 || size.1 % 2 != 0 {
                    emit_log(
                        log,
                        "WARN",
                        format!(
                            "编码器 IYUV 需要偶数分辨率（当前 {}x{}），尝试下一个",
                            size.0, size.1
                        ),
                    );
                    continue;
                }
                match AviWriter::new(output_path, size.0, size.1, fps, NativeCodec::Iyuv) {
                    Ok(writer) => {
                        emit_log(log, "INFO", format!("使用编码器: {candidate}"));
                        return Ok((VideoEncoder::Native(writer), candidate.clone()));
                    }
                    Err(e) => {
                        emit_log(log, "WARN", format!("编码器 {candidate} 初始化异常: {e}"));
                    }
                }
            }
            "DIVX" | "XVID" => {
                let bin = avi::resolve_ffmpeg_executable(Some(ffmpeg_path))
                    .unwrap_or_else(|| PathBuf::from("ffmpeg"));
                match FfmpegEncoder::spawn_with_bin(&bin, output_path, size.0, size.1, fps, candidate) {
                    Ok(enc) => {
                        emit_log(log, "INFO", format!("使用编码器: {candidate}"));
                        return Ok((VideoEncoder::Ffmpeg(enc), candidate.clone()));
                    }
                    Err(e) => {
                        emit_log(
                            log,
                            "WARN",
                            format!("编码器 {candidate} 不可用（{e}），尝试下一个"),
                        );
                    }
                }
            }
            _ => {
                emit_log(log, "WARN", format!("编码器 {candidate} 不可用，尝试下一个"));
            }
        }
    }

    Err(ConvertError::msg(format!(
        "没有可用的视频编码器（尝试列表: {}）",
        candidates.join(", ")
    )))
}

enum VideoEncoder {
    Native(AviWriter),
    Ffmpeg(FfmpegEncoder),
}

impl VideoEncoder {
    fn write_frame(&mut self, bgr: &[u8]) -> Result<(), ConvertError> {
        let result = match self {
            VideoEncoder::Native(w) => w.write_frame(bgr),
            VideoEncoder::Ffmpeg(f) => f.write_frame(bgr),
        };
        result.map_err(ConvertError::Message)
    }

    fn finish(self) -> Result<(), ConvertError> {
        let result = match self {
            VideoEncoder::Native(w) => w.finish(),
            VideoEncoder::Ffmpeg(f) => f.finish(),
        };
        result.map_err(ConvertError::Message)
    }
}

fn is_cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel
        .as_ref()
        .map(|c| c.load(Ordering::SeqCst))
        .unwrap_or(false)
}

fn move_file(src: &Path, dst: &Path) -> Result<(), ConvertError> {
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(_) => {
            fs::copy(src, dst)?;
            let _ = fs::remove_file(src);
            Ok(())
        }
    }
}

/// Verify AVI readability, frame count, and resolution using the built-in parser.
pub fn verify_video_file(
    video_path: &Path,
    expected_frames: usize,
    expected_size: (u32, u32),
) -> (bool, Option<usize>, String) {
    avi::verify_video_file(video_path, expected_frames, expected_size)
}

/// Convert a sequence of TIF images into an AVI video safely (ASCII-safe temp path).
pub fn convert_tif_to_avi<F, L>(
    options: &ConversionOptions,
    mut progress_cb: F,
    mut log_cb: L,
    cancel_event: Option<Arc<AtomicBool>>,
) -> Result<ConversionResult, ConvertError>
where
    F: FnMut(usize, usize, &str),
    L: FnMut(&str, &str),
{
    if !(options.fps.is_finite() && options.fps > 0.0) {
        return Err(ConvertError::msg("帧率 FPS 必须大于 0"));
    }

    let trimmed_output = options.output_video.trim();
    if trimmed_output.is_empty() {
        return Err(ConvertError::msg("输出视频路径不能为空"));
    }
    let output_abs = absolute_lexical(Path::new(trimmed_output));
    let mut output_video = output_abs.to_string_lossy().to_string();
    if !output_video.to_lowercase().ends_with(".avi") {
        output_video.push_str(".avi");
    }
    let output_path = PathBuf::from(&output_video);

    if is_cancelled(&cancel_event) {
        return Err(ConvertError::Cancelled("转换已取消".to_string()));
    }

    emit_log(
        &mut log_cb,
        "INFO",
        format!("扫描文件夹: {}", options.input_folder),
    );
    let scan = scan_tif_folder(Path::new(&options.input_folder), Some(&options.prefix))?;
    let total_files = scan.frames.len();
    emit_log(
        &mut log_cb,
        "INFO",
        format!(
            "找到 {total_files} 个图像文件 | 前缀: '{}' | 索引: {}..{} | 尺寸: {}x{}",
            if scan.prefix.is_empty() {
                "全部"
            } else {
                &scan.prefix
            },
            scan.start_index,
            scan.end_index,
            scan.width,
            scan.height
        ),
    );
    if scan.missing_indices_count > 0 {
        emit_log(
            &mut log_cb,
            "WARN",
            format!(
                "检测到索引存在 {} 个跳号（将按现有帧顺序连续编码）",
                scan.missing_indices_count
            ),
        );
    }

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let temp_dir = tempfile::Builder::new()
        .prefix("tif2avi_")
        .tempdir()
        .map_err(|e| ConvertError::msg(format!("无法创建临时目录: {e}")))?;
    let temp_video = temp_dir.path().join("output.avi");

    let (mut encoder, codec_used) = open_video_writer(
        &temp_video,
        options.fps,
        (scan.width, scan.height),
        &options.codec,
        &options.ffmpeg_path,
        &mut log_cb,
    )?;

    let mut added_frames = 0usize;
    let mut skipped_frames = 0usize;

    for (idx, item) in scan.frames.iter().enumerate() {
        if is_cancelled(&cancel_event) {
            return Err(ConvertError::Cancelled(
                "用户在编码过程中取消了转换".to_string(),
            ));
        }

        if !item.filepath.exists() {
            skipped_frames += 1;
            emit_log(
                &mut log_cb,
                "WARN",
                format!("文件缺失 {}，跳过", item.filename),
            );
            progress_cb(idx + 1, total_files, &item.filename);
            continue;
        }

        let img = match read_image_bgr_with_ffmpeg(&item.filepath, Some(&options.ffmpeg_path)) {
            Ok(img) => img,
            Err(e) => {
                skipped_frames += 1;
                emit_log(
                    &mut log_cb,
                    "ERROR",
                    format!("无法读取 {}，跳过: {e}", item.filename),
                );
                progress_cb(idx + 1, total_files, &item.filename);
                continue;
            }
        };

        let img = if img.width != scan.width || img.height != scan.height {
            if options.resize_to_first {
                emit_log(
                    &mut log_cb,
                    "INFO",
                    format!("调整尺寸至 {}x{}: {}", scan.width, scan.height, item.filename),
                );
                img.resize(scan.width, scan.height)
            } else {
                skipped_frames += 1;
                emit_log(
                    &mut log_cb,
                    "WARN",
                    format!(
                        "尺寸不匹配 {} ({}x{} != {}x{})，已跳过",
                        item.filename, img.width, img.height, scan.width, scan.height
                    ),
                );
                progress_cb(idx + 1, total_files, &item.filename);
                continue;
            }
        } else {
            img
        };

        encoder.write_frame(&img.data)?;
        added_frames += 1;
        progress_cb(idx + 1, total_files, &item.filename);
    }

    if added_frames == 0 {
        drop(encoder);
        return Err(ConvertError::msg("没有成功写入任何视频帧，转换失败"));
    }

    if is_cancelled(&cancel_event) {
        return Err(ConvertError::Cancelled("用户取消了转换".to_string()));
    }

    encoder.finish()?;

    let mut verified = true;
    let mut verified_frame_count: Option<usize> = None;
    if options.verify_output {
        let (ok, count, msg) = verify_video_file(
            &temp_video,
            added_frames,
            (scan.width, scan.height),
        );
        verified = ok;
        verified_frame_count = count;
        emit_log(
            &mut log_cb,
            if ok { "SUCCESS" } else { "WARN" },
            msg.clone(),
        );
        if !ok {
            return Err(ConvertError::msg(format!("视频校验失败: {msg}")));
        }
    }

    if output_path.exists() {
        let _ = fs::remove_file(&output_path);
    }
    move_file(&temp_video, &output_path)?;

    let file_size = fs::metadata(&output_path)?.len();
    let duration = added_frames as f64 / options.fps;
    emit_log(
        &mut log_cb,
        "SUCCESS",
        format!(
            "视频生成完成: {} | 总帧数: {added_frames} | 时长: {:.2}s | 大小: {:.2} MB",
            output_video,
            duration,
            file_size as f64 / (1024.0 * 1024.0)
        ),
    );

    let mut output_mp4: Option<String> = None;
    let mut mp4_size_bytes: Option<u64> = None;
    if options.also_export_mp4 {
        let mp4_path = suggest_mp4_path(&output_path, None);
        let mp4_opts = Mp4Options {
            input_avi: output_video.clone(),
            output_mp4: mp4_path.to_string_lossy().to_string(),
            mode: options.mp4_mode,
            preset: options.mp4_preset.clone(),
            faststart: options.mp4_faststart,
            keep_audio: false,
            keep_source_avi: true,
            ffmpeg_path: options.ffmpeg_path.clone(),
        };
        emit_log(
            &mut log_cb,
            "INFO",
            format!("同步生成 MP4（{}）: {}", options.mp4_mode.short_name(), mp4_opts.output_mp4),
        );
        let mp4_res = convert_avi_to_mp4(
            &mp4_opts,
            |cur, tot, name| {
                if tot > 0 {
                    progress_cb(cur.min(tot), tot, name);
                }
            },
            |lvl, msg| emit_log(&mut log_cb, lvl, msg.to_string()),
            cancel_event,
        )?;
        mp4_size_bytes = Some(mp4_res.output_size_bytes);
        output_mp4 = Some(mp4_res.output_mp4);
    }

    Ok(ConversionResult {
        output_video,
        codec_used,
        total_matched: total_files,
        added_frames,
        skipped_frames,
        width: scan.width,
        height: scan.height,
        fps: options.fps,
        duration_seconds: duration,
        file_size_bytes: file_size,
        verified,
        verified_frame_count,
        output_mp4,
        mp4_size_bytes,
    })
}

/// Return true if a video FourCC can generally be stream-copied into an MP4 container safely.
pub fn is_codec_mp4_remux_safe(codec: &str) -> bool {
    matches!(
        codec.trim().to_ascii_uppercase().as_str(),
        "H264"
            | "AVC1"
            | "X264"
            | "HEVC"
            | "H265"
            | "HVC1"
            | "DIVX"
            | "DX50"
            | "XVID"
            | "MP4V"
            | "FMP4"
            | "MPEG4"
    )
}

/// Return true if a video FourCC represents raw/uncompressed frames unsupported by MP4 copy muxing.
pub fn is_codec_raw_uncompressed(codec: &str) -> bool {
    matches!(
        codec.trim().to_ascii_uppercase().as_str(),
        "IYUV" | "I420" | "YV12" | "YUY2" | "RGB" | "RAW" | "DIB"
    )
}

/// Suggest an output `.mp4` path for a given `.avi` input.
pub fn suggest_mp4_path(avi_path: &Path, out_dir: Option<&Path>) -> PathBuf {
    let clean = absolute_lexical(avi_path);
    let stem = clean
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("output_video");
    let file_name = format!("{stem}.mp4");
    if let Some(dir) = out_dir {
        if !dir.as_os_str().is_empty() {
            return absolute_lexical(dir).join(file_name);
        }
    }
    match clean.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
        _ => PathBuf::from(file_name),
    }
}

/// Extract current frame number from a line of ffmpeg `-progress pipe:1` output.
pub fn parse_ffmpeg_progress_frame(line: &str) -> Option<usize> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("frame=")?;
    rest.trim().parse::<usize>().ok()
}

/// Build the ffmpeg command line argument list for converting an AVI file to MP4.
pub fn build_ffmpeg_mp4_args(
    input: &Path,
    output: &Path,
    options: &Mp4Options,
    info: Option<&avi::AviInfo>,
) -> Vec<String> {
    let preset = match options.preset.trim().to_lowercase().as_str() {
        "fast" | "slow" => options.preset.trim().to_lowercase(),
        _ => "medium".to_string(),
    };
    let mut args = vec![
        "-y".to_string(),
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-progress".to_string(),
        "pipe:1".to_string(),
        "-nostats".to_string(),
        "-i".to_string(),
        input.to_string_lossy().to_string(),
    ];

    match options.mode {
        Mp4Mode::VisualLossless => {
            if let Some(i) = info {
                if (i.width > 0 && i.width % 2 != 0) || (i.height > 0 && i.height % 2 != 0) {
                    args.push("-vf".to_string());
                    args.push("pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string());
                }
            }
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-crf".to_string(),
                "17".to_string(),
                "-preset".to_string(),
                preset,
                "-pix_fmt".to_string(),
                "yuv420p".to_string(),
            ]);
        }
        Mp4Mode::MathLossless => {
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-crf".to_string(),
                "0".to_string(),
                "-preset".to_string(),
                preset,
            ]);
        }
        Mp4Mode::RemuxCopy => {
            args.extend(["-c:v".to_string(), "copy".to_string()]);
        }
    }

    let copy_audio = options.keep_audio && info.map(|i| i.has_audio).unwrap_or(true);
    if !copy_audio {
        args.push("-an".to_string());
    } else if options.mode == Mp4Mode::RemuxCopy {
        args.extend(["-c:a".to_string(), "copy".to_string()]);
    } else {
        args.extend([
            "-c:a".to_string(),
            "aac".to_string(),
            "-b:a".to_string(),
            "192k".to_string(),
        ]);
    }

    if options.faststart {
        args.extend(["-movflags".to_string(), "+faststart".to_string()]);
    }
    args.push(output.to_string_lossy().to_string());
    args
}

/// Convert an AVI file to MP4 using ffmpeg with ASCII-safe temporary output, real progress, and cancel support.
pub fn convert_avi_to_mp4<F, L>(
    options: &Mp4Options,
    mut progress_cb: F,
    mut log_cb: L,
    cancel_event: Option<Arc<AtomicBool>>,
) -> Result<Mp4Result, ConvertError>
where
    F: FnMut(usize, usize, &str),
    L: FnMut(&str, &str),
{
    let input_trimmed = options.input_avi.trim();
    if input_trimmed.is_empty() {
        return Err(ConvertError::msg("输入 AVI 路径不能为空"));
    }
    let input_path = absolute_lexical(Path::new(input_trimmed));
    if !input_path.is_file() {
        return Err(ConvertError::msg(format!(
            "输入 AVI 文件不存在: {}",
            input_path.display()
        )));
    }

    let out_trimmed = options.output_mp4.trim();
    let mut output_path = if out_trimmed.is_empty() {
        suggest_mp4_path(&input_path, None)
    } else {
        absolute_lexical(Path::new(out_trimmed))
    };
    let mut out_str = output_path.to_string_lossy().to_string();
    if !out_str.to_lowercase().ends_with(".mp4") {
        out_str.push_str(".mp4");
        output_path = PathBuf::from(&out_str);
    }

    if is_cancelled(&cancel_event) {
        return Err(ConvertError::Cancelled("转换已取消".to_string()));
    }

    let info_opt = match avi::parse_avi(&input_path) {
        Ok(info) => Some(info),
        Err(e) => {
            emit_log(
                &mut log_cb,
                "WARN",
                format!("解析 AVI 头失败（仍尝试通过 ffmpeg 转换）: {e}"),
            );
            None
        }
    };

    let source_codec = info_opt
        .as_ref()
        .map(|i| i.codec.clone())
        .unwrap_or_else(|| "UNKNOWN".to_string());
    let total_frames = info_opt.as_ref().map(|i| i.frame_count).unwrap_or(0);
    let source_size_bytes = info_opt
        .as_ref()
        .map(|i| i.file_size_bytes)
        .or_else(|| fs::metadata(&input_path).ok().map(|m| m.len()))
        .unwrap_or(0);

    if options.mode == Mp4Mode::RemuxCopy {
        if is_codec_raw_uncompressed(&source_codec) {
            return Err(ConvertError::msg(format!(
                "源视频编码为无压缩 {source_codec}，MP4 容器不支持零重编码封装，请切换为「视觉无损」或「数学无损」模式。"
            )));
        }
        if !is_codec_mp4_remux_safe(&source_codec) {
            emit_log(
                &mut log_cb,
                "WARN",
                format!(
                    "源编码为 {source_codec}，强行零重编码封装至 MP4 后部分播放器可能无法播放，建议使用「视觉无损」或「数学无损」模式。"
                ),
            );
        }
    }

    let ffmpeg_bin = {
        let custom = options.ffmpeg_path.trim().trim_matches('"').trim_matches('\'');
        if !custom.is_empty() {
            let p = PathBuf::from(custom);
            if !p.is_file() {
                return Err(ConvertError::msg(format!(
                    "指定的 ffmpeg 文件不存在: {custom}"
                )));
            }
            p
        } else {
            avi::resolve_ffmpeg_executable(None).ok_or_else(|| {
                ConvertError::msg(
                    "未检测到 ffmpeg。可点击「一键自动下载」安装到本地缓存，或在「设置 → FFmpeg 引擎」中手动指定 ffmpeg.exe 路径。",
                )
            })?
        }
    };

    if let Some(parent) = output_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let temp_dir = tempfile::Builder::new()
        .prefix("avi2mp4_")
        .tempdir()
        .map_err(|e| ConvertError::msg(format!("无法创建临时目录: {e}")))?;
    let temp_mp4 = temp_dir.path().join("output.mp4");

    let args = build_ffmpeg_mp4_args(&input_path, &temp_mp4, options, info_opt.as_ref());
    let file_name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("video.avi")
        .to_string();

    emit_log(
        &mut log_cb,
        "INFO",
        format!(
            "开始转换 MP4: {file_name} | 模式: {} | 源编码: {source_codec}",
            options.mode.display_name()
        ),
    );

    let mut cmd = Command::new(&ffmpeg_bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let mut child = cmd
        .spawn()
        .map_err(|e| ConvertError::msg(format!("无法启动 ffmpeg ({}): {e}", ffmpeg_bin.display())))?;

    let stderr_handle = child.stderr.take().map(|mut stderr| {
        thread::spawn(move || {
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf);
            buf
        })
    });

    let (prog_tx, prog_rx) = mpsc::channel::<usize>();
    let stdout_handle = child.stdout.take().map(|stdout| {
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                if let Some(frame) = parse_ffmpeg_progress_frame(&line) {
                    if prog_tx.send(frame).is_err() {
                        break;
                    }
                }
            }
        })
    });

    let mut last_frame = 0usize;
    let status = loop {
        if is_cancelled(&cancel_event) {
            let _ = child.kill();
            let _ = child.wait();
            if let Some(h) = stdout_handle {
                let _ = h.join();
            }
            if let Some(h) = stderr_handle {
                let _ = h.join();
            }
            return Err(ConvertError::Cancelled("用户取消了 MP4 转换".to_string()));
        }

        match prog_rx.recv_timeout(Duration::from_millis(80)) {
            Ok(frame) => {
                last_frame = frame;
                progress_cb(frame, total_frames, &file_name);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {}
        }

        if let Some(st) = child
            .try_wait()
            .map_err(|e| ConvertError::msg(format!("等待 ffmpeg 失败: {e}")))?
        {
            break st;
        }
    };

    if let Some(h) = stdout_handle {
        let _ = h.join();
    }
    let stderr_text = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if !status.success() {
        let detail = stderr_text.trim();
        let msg = if detail.is_empty() {
            format!("ffmpeg 转换失败（退出码: {status}）")
        } else {
            format!("ffmpeg 转换失败: {detail}")
        };
        return Err(ConvertError::msg(msg));
    }

    let tmp_len = fs::metadata(&temp_mp4).map(|m| m.len()).unwrap_or(0);
    if tmp_len == 0 {
        return Err(ConvertError::msg("ffmpeg 结束但未生成有效的 MP4 文件"));
    }

    if output_path.exists() {
        let _ = fs::remove_file(&output_path);
    }
    move_file(&temp_mp4, &output_path)?;

    let output_size_bytes = fs::metadata(&output_path)?.len();
    progress_cb(
        total_frames.max(last_frame).max(1),
        total_frames.max(last_frame).max(1),
        &file_name,
    );

    if !options.keep_source_avi && input_path != output_path {
        match fs::remove_file(&input_path) {
            Ok(()) => emit_log(
                &mut log_cb,
                "INFO",
                format!("已删除源 AVI 文件: {}", input_path.display()),
            ),
            Err(e) => emit_log(
                &mut log_cb,
                "WARN",
                format!("MP4 已生成，但删除源 AVI 失败: {e}"),
            ),
        }
    }

    let final_frames = if last_frame > 0 { last_frame } else { total_frames };
    emit_log(
        &mut log_cb,
        "SUCCESS",
        format!(
            "MP4 生成完成: {} | 大小: {:.2} MB（原 AVI {:.2} MB）",
            output_path.display(),
            output_size_bytes as f64 / (1024.0 * 1024.0),
            source_size_bytes as f64 / (1024.0 * 1024.0)
        ),
    );

    Ok(Mp4Result {
        input_avi: input_path.to_string_lossy().to_string(),
        output_mp4: output_path.to_string_lossy().to_string(),
        mode: options.mode,
        source_codec,
        width: info_opt.as_ref().map(|i| i.width).unwrap_or(0),
        height: info_opt.as_ref().map(|i| i.height).unwrap_or(0),
        frame_count: final_frames,
        source_size_bytes,
        output_size_bytes,
    })
}

/// Scan immediate subdirectories under root_folder for batch conversion.
pub fn scan_batch_root(
    root_folder: &Path,
    output_dir: Option<&Path>,
) -> Result<Vec<BatchFolderInfo>, ConvertError> {
    let root = absolute_lexical(root_folder);
    if !root.is_dir() {
        return Err(ConvertError::msg(format!(
            "批量根目录不存在: {}",
            root.display()
        )));
    }
    let target_out_dir = match output_dir {
        Some(p) if !p.as_os_str().is_empty() => absolute_lexical(p),
        _ => root.clone(),
    };

    let mut subdirs: Vec<String> = Vec::new();
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            subdirs.push(entry.file_name().to_string_lossy().to_string());
        }
    }
    subdirs.sort();

    let mut results = Vec::new();
    for folder_name in subdirs {
        let folder_path = root.join(&folder_name);
        let mut tif_files: Vec<String> = Vec::new();
        for entry in fs::read_dir(&folder_path)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let lower = name.to_lowercase();
            if SUPPORTED_EXTENSIONS
                .iter()
                .any(|ext| lower.ends_with(ext))
            {
                tif_files.push(name);
            }
        }
        if tif_files.is_empty() {
            continue;
        }
        tif_files.sort();

        let prefixes = detect_prefixes(&tif_files);
        let prefix = prefixes
            .first()
            .map(|(p, _)| p.clone())
            .unwrap_or_default();
        let matched_count = if !prefix.is_empty() {
            tif_files.iter().filter(|f| f.starts_with(&prefix)).count()
        } else {
            tif_files.len()
        };

        let (width, height, missing_indices_count) =
            match scan_tif_folder(&folder_path, Some(&prefix)) {
                Ok(scan) => (scan.width, scan.height, scan.missing_indices_count),
                Err(_) => (0, 0, 0),
            };

        let output_path = target_out_dir.join(format!("{folder_name}_output_video.avi"));
        results.push(BatchFolderInfo {
            folder_name,
            folder_path,
            prefix,
            file_count: matched_count,
            output_path,
            width,
            height,
            missing_indices_count,
        });
    }
    Ok(results)
}

/// Small helper for tests/UI: format duration as mm:ss or hh:mm:ss.
pub fn format_duration(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as u64;
    let secs = total % 60;
    let mins = (total / 60) % 60;
    let hours = total / 3600;
    if hours > 0 {
        format!("{hours:02}:{mins:02}:{secs:02}")
    } else {
        format!("{mins:02}:{secs:02}")
    }
}
