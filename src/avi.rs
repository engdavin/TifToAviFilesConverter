//! Native AVI writers (MJPG / IYUV) plus an optional ffmpeg backend for DIVX/XVID,
//! and a standalone AVI parser used to verify generated files.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeCodec {
    Mjpg,
    Iyuv,
}

fn push_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn patch_u32(file: &mut File, pos: u64, value: u32) -> io::Result<()> {
    file.seek(SeekFrom::Start(pos))?;
    file.write_all(&value.to_le_bytes())?;
    Ok(())
}

fn fourcc(text: &str) -> [u8; 4] {
    let bytes = text.as_bytes();
    [bytes[0], bytes[1], bytes[2], bytes[3]]
}

const RIFF_SIZE_POS: u64 = 4;
const MAX_BYTES_PER_SEC_POS: u64 = 36;
const TOTAL_FRAMES_POS: u64 = 48;
const SUGGESTED_BUFFER_POS: u64 = 60;
const STRH_LENGTH_POS: u64 = 140;
const STRH_BUFFER_POS: u64 = 144;
const MOVI_SIZE_POS: u64 = 216;
const MOVI_FOURCC_POS: u64 = 220;
const HEADER_LEN: u64 = 224;

pub struct AviWriter {
    file: File,
    width: u32,
    height: u32,
    fps: f64,
    codec: NativeCodec,
    frames: u32,
    pos: u64,
    max_frame_size: u32,
    entries: Vec<([u8; 4], u32, u32)>, // id, offset, size
}

impl AviWriter {
    pub fn new(
        path: &Path,
        width: u32,
        height: u32,
        fps: f64,
        codec: NativeCodec,
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err(format!("非法视频分辨率: {width}x{height}"));
        }
        if !(fps.is_finite() && fps > 0.0) {
            return Err("帧率 FPS 必须大于 0".to_string());
        }
        if codec == NativeCodec::Iyuv && (width % 2 != 0 || height % 2 != 0) {
            return Err(format!("IYUV 需要偶数分辨率，当前为 {width}x{height}"));
        }

        let handler = match codec {
            NativeCodec::Mjpg => b"MJPG",
            NativeCodec::Iyuv => b"IYUV",
        };
        let bit_count: u16 = match codec {
            NativeCodec::Mjpg => 24,
            NativeCodec::Iyuv => 12,
        };
        let size_image = match codec {
            NativeCodec::Mjpg => width
                .checked_mul(height)
                .and_then(|v| v.checked_mul(3))
                .ok_or_else(|| "视频分辨率过大".to_string())?,
            NativeCodec::Iyuv => width
                .checked_mul(height)
                .and_then(|v| v.checked_mul(3))
                .map(|v| v / 2)
                .ok_or_else(|| "视频分辨率过大".to_string())?,
        };

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(path)
            .map_err(|e| format!("无法创建临时视频文件: {e}"))?;

        let rate = ((fps * 1000.0).round() as u64).clamp(1, u32::MAX as u64) as u32;
        let micro_per_frame =
            ((1_000_000.0 / fps).round() as u64).clamp(1, u32::MAX as u64) as u32;

        let mut header = Vec::with_capacity(HEADER_LEN as usize);
        header.extend_from_slice(b"RIFF");
        push_u32(&mut header, 0);
        header.extend_from_slice(b"AVI ");

        header.extend_from_slice(b"LIST");
        push_u32(&mut header, 192);
        header.extend_from_slice(b"hdrl");

        header.extend_from_slice(b"avih");
        push_u32(&mut header, 56);
        push_u32(&mut header, micro_per_frame);
        push_u32(&mut header, 0); // max bytes/sec
        push_u32(&mut header, 0); // padding granularity
        push_u32(&mut header, 0x10); // AVIF_HASINDEX
        push_u32(&mut header, 0); // total frames
        push_u32(&mut header, 0); // initial frames
        push_u32(&mut header, 1); // streams
        push_u32(&mut header, 0); // suggested buffer
        push_u32(&mut header, width);
        push_u32(&mut header, height);
        header.extend_from_slice(&[0u8; 16]);

        header.extend_from_slice(b"LIST");
        push_u32(&mut header, 116);
        header.extend_from_slice(b"strl");

        header.extend_from_slice(b"strh");
        push_u32(&mut header, 56);
        header.extend_from_slice(b"vids");
        header.extend_from_slice(handler);
        push_u32(&mut header, 0); // flags
        push_u16(&mut header, 0); // priority
        push_u16(&mut header, 0); // language
        push_u32(&mut header, 0); // initial frames
        push_u32(&mut header, 1000); // scale
        push_u32(&mut header, rate);
        push_u32(&mut header, 0); // start
        push_u32(&mut header, 0); // length
        push_u32(&mut header, 0); // suggested buffer
        push_u32(&mut header, 0xFFFF_FFFF); // quality
        push_u32(&mut header, 0); // sample size
        push_u16(&mut header, 0);
        push_u16(&mut header, 0);
        push_u16(&mut header, width.min(i16::MAX as u32) as u16);
        push_u16(&mut header, height.min(i16::MAX as u32) as u16);

        header.extend_from_slice(b"strf");
        push_u32(&mut header, 40);
        push_u32(&mut header, 40);
        push_u32(&mut header, width);
        push_u32(&mut header, height);
        push_u16(&mut header, 1);
        push_u16(&mut header, bit_count);
        header.extend_from_slice(handler);
        push_u32(&mut header, size_image);
        push_u32(&mut header, 0);
        push_u32(&mut header, 0);
        push_u32(&mut header, 0);
        push_u32(&mut header, 0);

        header.extend_from_slice(b"LIST");
        push_u32(&mut header, 0); // movi size patched at finish
        header.extend_from_slice(b"movi");

        debug_assert_eq!(header.len() as u64, HEADER_LEN);

        let mut writer = Self {
            file,
            width,
            height,
            fps,
            codec,
            frames: 0,
            pos: HEADER_LEN,
            max_frame_size: 0,
            entries: Vec::new(),
        };
        writer
            .file
            .write_all(&header)
            .map_err(|e| format!("写入 AVI 头失败: {e}"))?;
        Ok(writer)
    }

    pub fn write_frame(&mut self, bgr: &[u8]) -> Result<(), String> {
        let expected = self.width as usize * self.height as usize * 3;
        if bgr.len() != expected {
            return Err(format!(
                "视频帧数据长度不匹配: 期望 {expected}，实际 {}",
                bgr.len()
            ));
        }

        let (chunk_id, payload): ([u8; 4], Vec<u8>) = match self.codec {
            NativeCodec::Mjpg => (fourcc("00dc"), encode_jpeg(bgr, self.width, self.height)?),
            NativeCodec::Iyuv => (
                fourcc("00db"),
                bgr_to_i420(bgr, self.width as usize, self.height as usize),
            ),
        };
        if payload.len() > u32::MAX as usize {
            return Err("单帧数据过大，无法写入 AVI".to_string());
        }
        let chunk_start = self.pos;
        let offset = chunk_start
            .checked_sub(MOVI_FOURCC_POS)
            .ok_or_else(|| "AVI 内部偏移错误".to_string())?;
        if offset > u32::MAX as u64 {
            return Err("输出视频超过 AVI 4GB 限制".to_string());
        }
        let size = payload.len() as u32;

        self.file
            .write_all(&chunk_id)
            .and_then(|_| self.file.write_all(&size.to_le_bytes()))
            .and_then(|_| self.file.write_all(&payload))
            .map_err(|e| format!("写入视频帧失败: {e}"))?;
        let mut written = 8u64 + payload.len() as u64;
        if payload.len() % 2 == 1 {
            self.file
                .write_all(&[0u8])
                .map_err(|e| format!("写入 AVI 填充字节失败: {e}"))?;
            written += 1;
        }

        self.pos += written;
        self.frames = self
            .frames
            .checked_add(1)
            .ok_or_else(|| "视频帧数溢出".to_string())?;
        self.max_frame_size = self.max_frame_size.max(size);
        self.entries.push((chunk_id, offset as u32, size));
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        let movi_end = self.pos;
        let movi_size = movi_end
            .checked_sub(MOVI_FOURCC_POS)
            .ok_or_else(|| "AVI movi 大小错误".to_string())?;
        if movi_size > u32::MAX as u64 {
            return Err("输出视频超过 AVI 4GB 限制".to_string());
        }

        patch_u32(&mut self.file, MOVI_SIZE_POS, movi_size as u32)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;
        self.file
            .seek(SeekFrom::Start(movi_end))
            .map_err(|e| format!("定位 AVI 索引失败: {e}"))?;

        self.file
            .write_all(b"idx1")
            .and_then(|_| {
                let size = (self.entries.len() as u32) * 16;
                self.file.write_all(&size.to_le_bytes())
            })
            .map_err(|e| format!("写入 AVI 索引失败: {e}"))?;

        for (id, offset, size) in &self.entries {
            self.file
                .write_all(id)
                .and_then(|_| self.file.write_all(&0x10u32.to_le_bytes()))
                .and_then(|_| self.file.write_all(&offset.to_le_bytes()))
                .and_then(|_| self.file.write_all(&size.to_le_bytes()))
                .map_err(|e| format!("写入 AVI 索引项失败: {e}"))?;
        }

        let file_len = movi_end + 8 + (self.entries.len() as u64) * 16;
        let riff_size = file_len
            .checked_sub(8)
            .ok_or_else(|| "AVI 文件大小错误".to_string())?;
        if riff_size > u32::MAX as u64 {
            return Err("输出视频超过 AVI 4GB 限制".to_string());
        }

        patch_u32(&mut self.file, RIFF_SIZE_POS, riff_size as u32)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;
        patch_u32(&mut self.file, TOTAL_FRAMES_POS, self.frames)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;
        patch_u32(&mut self.file, STRH_LENGTH_POS, self.frames)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;
        patch_u32(&mut self.file, SUGGESTED_BUFFER_POS, self.max_frame_size)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;
        patch_u32(&mut self.file, STRH_BUFFER_POS, self.max_frame_size)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;

        let max_bytes_per_sec = if self.frames > 0 {
            ((file_len as f64 * self.fps / self.frames as f64).round() as u64)
                .min(u32::MAX as u64) as u32
        } else {
            0
        };
        patch_u32(&mut self.file, MAX_BYTES_PER_SEC_POS, max_bytes_per_sec)
            .map_err(|e| format!("修正 AVI 头失败: {e}"))?;

        self.file
            .seek(SeekFrom::Start(file_len))
            .map_err(|e| format!("定位 AVI 文件末尾失败: {e}"))?;
        self.file
            .flush()
            .map_err(|e| format!("刷新视频文件失败: {e}"))?;
        Ok(())
    }
}

fn encode_jpeg(bgr: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    if width > u16::MAX as u32 || height > u16::MAX as u32 {
        return Err("MJPG 编码不支持超过 65535 像素的分辨率".to_string());
    }
    let mut rgb = Vec::with_capacity(bgr.len());
    for px in bgr.chunks_exact(3) {
        rgb.push(px[2]);
        rgb.push(px[1]);
        rgb.push(px[0]);
    }
    let mut buffer = Vec::new();
    {
        let mut encoder = jpeg_encoder::Encoder::new(&mut buffer, 90);
        encoder.set_progressive(false);
        encoder
            .encode(
                &rgb,
                width as u16,
                height as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .map_err(|e| format!("JPEG 编码失败: {e}"))?;
    }
    Ok(buffer)
}

fn clamp_u8(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

fn bgr_to_i420(bgr: &[u8], width: usize, height: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(width * height * 3 / 2);
    for y in 0..height {
        for x in 0..width {
            let i = (y * width + x) * 3;
            let b = bgr[i] as i32;
            let g = bgr[i + 1] as i32;
            let r = bgr[i + 2] as i32;
            let yy = ((66 * r + 129 * g + 25 * b + 128) >> 8) + 16;
            out.push(clamp_u8(yy));
        }
    }

    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let mut u_sum = 0i32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let px = y + dy;
                    let py = x + dx;
                    let i = (px.min(height - 1) * width + py.min(width - 1)) * 3;
                    let b = bgr[i] as i32;
                    let g = bgr[i + 1] as i32;
                    let r = bgr[i + 2] as i32;
                    u_sum += ((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128;
                }
            }
            out.push(clamp_u8(u_sum / 4));
        }
    }
    for y in (0..height).step_by(2) {
        for x in (0..width).step_by(2) {
            let mut v_sum = 0i32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let px = y + dy;
                    let py = x + dx;
                    let i = (px.min(height - 1) * width + py.min(width - 1)) * 3;
                    let b = bgr[i] as i32;
                    let g = bgr[i + 1] as i32;
                    let r = bgr[i + 2] as i32;
                    v_sum += ((112 * r - 94 * g - 18 * b + 128) >> 8) + 128;
                }
            }
            out.push(clamp_u8(v_sum / 4));
        }
    }
    out
}

/// ffmpeg-based encoder used for DIVX / XVID codecs.
pub struct FfmpegEncoder {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
}

impl FfmpegEncoder {
    pub fn spawn(
        output: &Path,
        width: u32,
        height: u32,
        fps: f64,
        tag: &str,
    ) -> Result<Self, String> {
        Self::spawn_with_bin(Path::new("ffmpeg"), output, width, height, fps, tag)
    }

    pub fn spawn_with_bin(
        ffmpeg_bin: &Path,
        output: &Path,
        width: u32,
        height: u32,
        fps: f64,
        tag: &str,
    ) -> Result<Self, String> {
        let mut cmd = Command::new(ffmpeg_bin);
        cmd.args([
            "-y",
            "-hide_banner",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "bgr24",
            "-s",
            &format!("{width}x{height}"),
            "-r",
            &format!("{fps}"),
            "-i",
            "-",
            "-an",
            "-c:v",
            "mpeg4",
            "-vtag",
            tag,
            "-pix_fmt",
            "yuv420p",
            "-q:v",
            "5",
        ])
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("无法启动 ffmpeg: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "无法获取 ffmpeg 标准输入".to_string())?;
        Ok(Self {
            child: Some(child),
            stdin: Some(stdin),
        })
    }

    pub fn write_frame(&mut self, bgr: &[u8]) -> Result<(), String> {
        let stdin = self
            .stdin
            .as_mut()
            .ok_or_else(|| "ffmpeg 输入流已关闭".to_string())?;
        stdin
            .write_all(bgr)
            .map_err(|e| format!("向 ffmpeg 写入帧失败: {e}"))
    }

    pub fn finish(mut self) -> Result<(), String> {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let status = child.wait().map_err(|e| format!("等待 ffmpeg 失败: {e}"))?;
            if !status.success() {
                return Err(format!("ffmpeg 编码失败（退出码: {status}）"));
            }
        }
        Ok(())
    }
}

impl Drop for FfmpegEncoder {
    fn drop(&mut self) {
        drop(self.stdin.take());
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn clean_ffmpeg_path_str(raw: &str) -> String {
    raw.trim()
        .trim_matches('"')
        .trim_matches('\'')
        .trim()
        .to_string()
}

fn run_ffmpeg_version(bin: &Path) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .output()
        .map_err(|e| format!("无法执行 ffmpeg ({}): {e}", bin.display()))?;
    if !output.status.success() {
        return Err(format!("ffmpeg 返回异常状态: {}", output.status));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let first_line = stdout
        .lines()
        .next()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ffmpeg 可用".to_string());
    Ok(first_line)
}

/// Resolve an executable path for ffmpeg:
/// 1) explicit custom_path if it points to an existing file
/// Return the managed local cache path where one-click downloaded ffmpeg is stored.
pub fn get_managed_ffmpeg_path() -> PathBuf {
    let bin_name = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    if cfg!(windows) {
        for var in ["LOCALAPPDATA", "APPDATA"] {
            if let Ok(base) = std::env::var(var) {
                let trimmed = base.trim();
                if !trimmed.is_empty() {
                    return PathBuf::from(trimmed)
                        .join("TifToAviConverter")
                        .join("bin")
                        .join(bin_name);
                }
            }
        }
    }
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".tif_to_avi_converter")
        .join("bin")
        .join(bin_name)
}

/// Verify an ffmpeg executable by running `ffmpeg -version` and returning its first line.
pub fn verify_ffmpeg_binary(path: &Path) -> Result<String, String> {
    run_ffmpeg_version(path)
}

/// Resolve ffmpeg executable in order:
/// 1) user-specified custom_path (if non-empty and exists)
/// 2) ffmpeg(.exe) placed beside the current application binary
/// 3) managed local cache path returned by `get_managed_ffmpeg_path()`
/// 4) "ffmpeg" available on system PATH
pub fn resolve_ffmpeg_executable(custom_path: Option<&str>) -> Option<PathBuf> {
    if let Some(raw) = custom_path {
        let cleaned = clean_ffmpeg_path_str(raw);
        if !cleaned.is_empty() {
            let p = PathBuf::from(&cleaned);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let candidate = if cfg!(windows) {
                dir.join("ffmpeg.exe")
            } else {
                dir.join("ffmpeg")
            };
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    let managed = get_managed_ffmpeg_path();
    if managed.is_file() {
        return Some(managed);
    }
    let path_bin = PathBuf::from("ffmpeg");
    if run_ffmpeg_version(&path_bin).is_ok() {
        return Some(path_bin);
    }
    None
}

/// Probe ffmpeg availability and return (resolved_path, first_version_line).
pub fn probe_ffmpeg(custom_path: Option<&str>) -> Result<(PathBuf, String), String> {
    if let Some(raw) = custom_path {
        let cleaned = clean_ffmpeg_path_str(raw);
        if !cleaned.is_empty() {
            let p = PathBuf::from(&cleaned);
            if !p.is_file() {
                return Err(format!("指定的 ffmpeg 文件不存在: {cleaned}"));
            }
            let ver = run_ffmpeg_version(&p)?;
            return Ok((p, ver));
        }
    }
    let bin = resolve_ffmpeg_executable(None).ok_or_else(|| {
        "未检测到 ffmpeg（未在程序目录、本地缓存或系统 PATH 中找到）。可点击「一键自动下载」自动安装，或在「设置」中手动指定路径。"
            .to_string()
    })?;
    let ver = run_ffmpeg_version(&bin)?;
    Ok((bin, ver))
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct AviInfo {
    pub frame_count: usize,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub codec: String,
    pub has_audio: bool,
    pub file_size_bytes: u64,
}

struct ParseState {
    width: u32,
    height: u32,
    fps: f64,
    codec_strh: String,
    codec_strf: String,
    has_audio: bool,
    in_video_strl: bool,
    frame_count: usize,
    idx_entries: usize,
}

fn parse_fourcc_printable(bytes: &[u8]) -> Option<String> {
    if bytes.len() < 4 {
        return None;
    }
    let slice = &bytes[0..4];
    if slice.iter().all(|&b| b.is_ascii_graphic() || b == b' ') {
        let s = std::str::from_utf8(slice).ok()?.trim().to_ascii_uppercase();
        if !s.is_empty() {
            return Some(s);
        }
    }
    None
}

fn parse_avi_range(
    file: &mut File,
    start: u64,
    end: u64,
    state: &mut ParseState,
) -> io::Result<()> {
    let file_len = file.metadata()?.len();
    let end = end.min(file_len);
    let mut pos = start;
    if pos >= end {
        return Ok(());
    }
    file.seek(SeekFrom::Start(pos))?;
    while pos + 8 <= end {
        let mut hdr = [0u8; 8];
        if file.read_exact(&mut hdr).is_err() {
            break;
        }
        let id = [hdr[0], hdr[1], hdr[2], hdr[3]];
        let size = u32::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7]]) as u64;
        let data_start = pos + 8;
        let data_end = data_start.saturating_add(size);

        if &id == b"LIST" && data_start + 4 <= end {
            let mut typ = [0u8; 4];
            file.read_exact(&mut typ)?;
            let prev_in_video = state.in_video_strl;
            if &typ == b"strl" {
                state.in_video_strl = false;
            }
            parse_avi_range(file, data_start + 4, data_end, state)?;
            if &typ == b"strl" {
                state.in_video_strl = prev_in_video;
            }
        } else if &id == b"avih" {
            let take = size.min(56) as usize;
            let mut data = vec![0u8; take];
            file.read_exact(&mut data)?;
            if data.len() >= 4 {
                let micro_per_frame = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
                if micro_per_frame > 0 && state.fps == 0.0 {
                    state.fps = 1_000_000.0 / micro_per_frame as f64;
                }
            }
            if data.len() >= 40 {
                let w = u32::from_le_bytes([data[32], data[33], data[34], data[35]]);
                let h = u32::from_le_bytes([data[36], data[37], data[38], data[39]]);
                if state.width == 0 {
                    state.width = w;
                }
                if state.height == 0 {
                    state.height = h;
                }
            }
        } else if &id == b"strh" {
            let take = size.min(56) as usize;
            let mut data = vec![0u8; take];
            file.read_exact(&mut data)?;
            if data.len() >= 4 {
                let fcc_type = &data[0..4];
                if fcc_type == b"auds" {
                    state.has_audio = true;
                    state.in_video_strl = false;
                } else if fcc_type == b"vids" {
                    state.in_video_strl = true;
                    if data.len() >= 8 && state.codec_strh.is_empty() {
                        if let Some(cc) = parse_fourcc_printable(&data[4..8]) {
                            state.codec_strh = cc;
                        }
                    }
                    if data.len() >= 28 {
                        let scale = u32::from_le_bytes([data[20], data[21], data[22], data[23]]);
                        let rate = u32::from_le_bytes([data[24], data[25], data[26], data[27]]);
                        if scale > 0 && rate > 0 {
                            state.fps = rate as f64 / scale as f64;
                        }
                    }
                }
            }
        } else if &id == b"strf" {
            let take = size.min(40) as usize;
            let mut data = vec![0u8; take];
            file.read_exact(&mut data)?;
            if state.in_video_strl || (state.width == 0 && state.height == 0) {
                if data.len() >= 12 {
                    let w = i32::from_le_bytes([data[4], data[5], data[6], data[7]]);
                    let h = i32::from_le_bytes([data[8], data[9], data[10], data[11]]);
                    if w > 0 {
                        state.width = w as u32;
                    }
                    if h != 0 {
                        state.height = h.unsigned_abs();
                    }
                }
                if data.len() >= 20 && state.in_video_strl {
                    let comp = &data[16..20];
                    if comp == [0, 0, 0, 0] {
                        if state.codec_strf.is_empty() {
                            state.codec_strf = "RGB".to_string();
                        }
                    } else if let Some(cc) = parse_fourcc_printable(comp) {
                        state.codec_strf = cc;
                    }
                }
            }
        } else if id[2] == b'd'
            && (id[3] == b'c' || id[3] == b'd' || id[3] == b'b')
            && id[0].is_ascii_digit()
            && id[1].is_ascii_digit()
        {
            state.frame_count += 1;
        } else if &id == b"idx1" {
            state.idx_entries = (size / 16) as usize;
        }

        pos = data_start.saturating_add(size).saturating_add(size & 1);
        if pos >= end || pos >= file_len {
            break;
        }
        file.seek(SeekFrom::Start(pos))?;
    }
    Ok(())
}

/// Parse an AVI file and return real frame count, resolution, fps, codec FourCC, audio flag, and size.
pub fn parse_avi(path: &Path) -> Result<AviInfo, String> {
    let mut file = File::open(path).map_err(|e| format!("无法打开视频文件: {e}"))?;
    let file_len = file
        .metadata()
        .map_err(|e| format!("无法读取文件信息: {e}"))?
        .len();
    let mut head = [0u8; 12];
    file.read_exact(&mut head)
        .map_err(|_| "视频文件过小或已损坏".to_string())?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"AVI " {
        return Err("不是有效的 AVI 文件".to_string());
    }

    let mut state = ParseState {
        width: 0,
        height: 0,
        fps: 0.0,
        codec_strh: String::new(),
        codec_strf: String::new(),
        has_audio: false,
        in_video_strl: false,
        frame_count: 0,
        idx_entries: 0,
    };
    parse_avi_range(&mut file, 12, file_len, &mut state)
        .map_err(|e| format!("解析 AVI 文件失败: {e}"))?;
    let frame_count = if state.frame_count > 0 {
        state.frame_count
    } else {
        state.idx_entries
    };
    let codec = if !state.codec_strf.is_empty() && state.codec_strf != "RGB" {
        state.codec_strf
    } else if !state.codec_strh.is_empty() {
        state.codec_strh
    } else if !state.codec_strf.is_empty() {
        state.codec_strf
    } else {
        "UNKNOWN".to_string()
    };
    Ok(AviInfo {
        frame_count,
        width: state.width,
        height: state.height,
        fps: if state.fps.is_finite() && state.fps > 0.0 {
            state.fps
        } else {
            0.0
        },
        codec: codec.trim().to_ascii_uppercase(),
        has_audio: state.has_audio,
        file_size_bytes: file_len,
    })
}

/// Verify AVI readability, frame count, and resolution.
pub fn verify_video_file(
    video_path: &Path,
    expected_frames: usize,
    expected_size: (u32, u32),
) -> (bool, Option<usize>, String) {
    match std::fs::metadata(video_path) {
        Ok(meta) if meta.len() > 0 => {}
        _ => return (false, None, "输出视频文件不存在或为空".to_string()),
    }

    let info = match parse_avi(video_path) {
        Ok(info) => info,
        Err(_) => return (false, None, "无法打开生成的视频文件".to_string()),
    };

    let frame_count = info.frame_count;
    if frame_count != expected_frames {
        return (
            false,
            Some(frame_count),
            format!("视频帧数不一致: 期望 {expected_frames}，实际 {frame_count}"),
        );
    }
    if (info.width, info.height) != expected_size {
        return (
            false,
            Some(frame_count),
            format!(
                "视频分辨率不一致: 期望 {}x{}，实际 {}x{}",
                expected_size.0, expected_size.1, info.width, info.height
            ),
        );
    }

    (
        true,
        Some(frame_count),
        format!(
            "视频校验通过（帧数: {frame_count}, 分辨率: {}x{}）",
            info.width, info.height
        ),
    )
}

/// Used by the self-test to create an ASCII-safe temp path.
pub fn temp_output_path(temp_dir: &Path) -> PathBuf {
    temp_dir.join("output.avi")
}
