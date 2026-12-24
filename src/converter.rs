//! Core TIF image sequence to AVI video conversion engine.

use crate::avi::{self, AviWriter, FfmpegEncoder, NativeCodec};
use crate::config::AppConfig;
use image::imageops::FilterType;
use image::{DynamicImage, RgbImage};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrameItem {
    pub filename: String,
    pub index: usize,
    pub filepath: PathBuf,
}

#[derive(Debug, Clone)]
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
    /// Return normalized timeline positions (0.0..=1.0) and missing frame counts
    /// for each index gap between consecutive frames.
    pub fn missing_gap_positions(&self) -> Vec<(f32, usize)> {
        if self.frames.len() < 2 || self.missing_indices_count == 0 {
            return Vec::new();
        }
        let denom = (self.frames.len() - 1) as f32;
        let mut gaps = Vec::new();
        for (i, w) in self.frames.windows(2).enumerate() {
            if w[1].index > w[0].index + 1 {
                let missing = w[1].index - w[0].index - 1;
                let pos = ((i as f32) + 0.5) / denom;
                gaps.push((pos.clamp(0.0, 1.0), missing));
            }
        }
        gaps
    }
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
        }
    }
}

#[derive(Debug, Clone)]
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

/// Read an image via the `image` crate and return contiguous uint8 BGR.
pub fn read_image_bgr(filepath: &Path) -> Result<BgrImage, ConvertError> {
    let filename = filepath
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("<unknown>");
    let img = image::open(filepath)
        .map_err(|e| ConvertError::msg(format!("无法读取 {filename}: {e}")))?;
    dynamic_image_to_bgr(img)
}

/// Read (width, height) of an image.
pub fn read_image_size(filepath: &Path) -> Result<(u32, u32), ConvertError> {
    if let Ok((w, h)) = image::image_dimensions(filepath) {
        if w > 0 && h > 0 {
            return Ok((w, h));
        }
        return Err(ConvertError::msg(format!("非法图像尺寸: {w}x{h}")));
    }
    let img = image::open(filepath)
        .map_err(|e| ConvertError::msg(format!("无法解析图像尺寸: {} ({e})", filepath.display())))?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err(ConvertError::msg(format!("非法图像尺寸: {w}x{h}")));
    }
    Ok((w, h))
}

/// Read a frame and convert it into an RGBA thumbnail suitable for GUI preview.
/// Returns (width, height, rgba_bytes).
pub fn read_preview_rgba(
    filepath: &Path,
    max_size: (u32, u32),
) -> Result<(u32, u32, Vec<u8>), ConvertError> {
    let bgr = read_image_bgr(filepath)?;
    let rgb = bgr.to_rgb_image();
    let (w, h) = (rgb.width(), rgb.height());
    let scale = ((max_size.0 as f64 / w as f64).min(max_size.1 as f64 / h as f64)).min(1.0);
    let img = if scale < 1.0 {
        let nw = ((w as f64 * scale).round() as u32).max(1);
        let nh = ((h as f64 * scale).round() as u32).max(1);
        image::imageops::resize(&rgb, nw, nh, FilterType::Lanczos3)
    } else {
        rgb
    };
    let (iw, ih) = (img.width(), img.height());
    let mut rgba = Vec::with_capacity((iw * ih * 4) as usize);
    for px in img.as_raw().chunks_exact(3) {
        rgba.push(px[0]);
        rgba.push(px[1]);
        rgba.push(px[2]);
        rgba.push(255);
    }
    Ok((iw, ih, rgba))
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
                match FfmpegEncoder::spawn(output_path, size.0, size.1, fps, candidate) {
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

        let img = match read_image_bgr(&item.filepath) {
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

/// Preferences saved by the GUI (kept here for API parity with the Python implementation).
pub fn save_preferences_to(config: &AppConfig) -> bool {
    crate::config::save_config(config, None)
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
