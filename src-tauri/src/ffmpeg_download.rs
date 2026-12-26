use serde::Serialize;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::ipc::Channel;
use tif_to_avi_converter::avi::get_managed_ffmpeg_path;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "event", content = "data", rename_all = "snake_case")]
pub enum FfmpegDownloadEvent {
    Progress {
        stage: String,
        downloaded_bytes: u64,
        total_bytes: u64,
        percent: f32,
        speed_bps: u64,
        source: String,
    },
    Finished {
        path: String,
        version: String,
    },
    Error {
        message: String,
    },
    Cancelled {
        message: String,
    },
}

/// Static Windows x64 FFmpeg 6.1.1 (Gyan.dev essentials GPL build with libx264), ~28.2 MB gzipped.
#[cfg(windows)]
const FFMPEG_MIRRORS: &[(&str, &str)] = &[
    (
        "国内镜像 (npmmirror CDN)",
        "https://cdn.npmmirror.com/binaries/ffmpeg-static/b6.1.1/ffmpeg-win32-x64.gz",
    ),
    (
        "国内镜像 (npmmirror)",
        "https://registry.npmmirror.com/-/binary/ffmpeg-static/b6.1.1/ffmpeg-win32-x64.gz",
    ),
    (
        "GitHub 官方源",
        "https://github.com/eugeneware/ffmpeg-static/releases/download/b6.1.1/ffmpeg-win32-x64.gz",
    ),
];

#[cfg(windows)]
const MIN_FFMPEG_EXE_BYTES: u64 = 5 * 1024 * 1024;

/// Parse an `https://host[:port]/path` URL into `(host, port, path)`.
pub fn parse_https_url(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("仅支持 HTTPS 下载地址: {url}"))?;
    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    if authority.is_empty() {
        return Err(format!("无效的下载主机: {url}"));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let parsed = p
                .parse::<u16>()
                .map_err(|_| format!("无效端口: {url}"))?;
            (h, parsed)
        }
        None => (authority, 443u16),
    };
    if host.is_empty() {
        return Err(format!("无效的下载主机: {url}"));
    }
    Ok((host.to_string(), port, path.to_string()))
}

fn cleanup_temp_files(gz_tmp: &Path, extract_tmp: &Path) {
    let _ = fs::remove_file(gz_tmp);
    let _ = fs::remove_file(extract_tmp);
}

#[cfg(windows)]
mod win_dl {
    use super::*;
    use flate2::read::GzDecoder;
    use std::ffi::c_void;
    use std::fs::File;
    use std::io::{BufWriter, Read, Write};
    use std::ptr;
    use std::time::{Duration, Instant};
    use tif_to_avi_converter::avi::verify_ffmpeg_binary;

    type HINTERNET = *mut c_void;

    const WINHTTP_ACCESS_TYPE_DEFAULT_PROXY: u32 = 0;
    const WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY: u32 = 4;
    const WINHTTP_FLAG_SECURE: u32 = 0x0080_0000;
    const WINHTTP_QUERY_CONTENT_LENGTH: u32 = 5;
    const WINHTTP_QUERY_STATUS_CODE: u32 = 19;
    const WINHTTP_QUERY_FLAG_NUMBER: u32 = 0x2000_0000;

    #[link(name = "winhttp")]
    extern "system" {
        fn WinHttpOpen(
            psz_agent_w: *const u16,
            dw_access_type: u32,
            psz_proxy_w: *const u16,
            psz_proxy_bypass_w: *const u16,
            dw_flags: u32,
        ) -> HINTERNET;
        fn WinHttpCloseHandle(h_internet: HINTERNET) -> i32;
        fn WinHttpSetTimeouts(
            h_internet: HINTERNET,
            n_resolve_timeout: i32,
            n_connect_timeout: i32,
            n_send_timeout: i32,
            n_receive_timeout: i32,
        ) -> i32;
        fn WinHttpConnect(
            h_session: HINTERNET,
            pswz_server_name: *const u16,
            n_server_port: u16,
            dw_reserved: u32,
        ) -> HINTERNET;
        fn WinHttpOpenRequest(
            h_connect: HINTERNET,
            pwsz_verb: *const u16,
            pwsz_object_name: *const u16,
            pwsz_version: *const u16,
            pwsz_referrer: *const u16,
            ppwsz_accept_types: *const *const u16,
            dw_flags: u32,
        ) -> HINTERNET;
        fn WinHttpSendRequest(
            h_request: HINTERNET,
            lpsz_headers: *const u16,
            dw_headers_length: u32,
            lp_optional: *mut c_void,
            dw_optional_length: u32,
            dw_total_length: u32,
            dw_context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(h_request: HINTERNET, lp_reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            h_request: HINTERNET,
            dw_info_level: u32,
            pwsz_name: *const u16,
            lp_buffer: *mut c_void,
            lpdw_buffer_length: *mut u32,
            lpdw_index: *mut u32,
        ) -> i32;
        fn WinHttpReadData(
            h_request: HINTERNET,
            lp_buffer: *mut c_void,
            dw_number_of_bytes_to_read: u32,
            lpdw_number_of_bytes_read: *mut u32,
        ) -> i32;
    }

    struct WinHttpHandle(HINTERNET);

    impl WinHttpHandle {
        fn new(raw: HINTERNET) -> Option<Self> {
            if raw.is_null() {
                None
            } else {
                Some(Self(raw))
            }
        }
    }

    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    enum AttemptOutcome {
        Ok(u64),
        Cancelled,
        Failed(String),
    }

    fn download_with_proxy_mode(
        url: &str,
        source_name: &str,
        dest: &Path,
        proxy_mode: u32,
        cancel_flag: &AtomicBool,
        on_event: &Channel<FfmpegDownloadEvent>,
    ) -> AttemptOutcome {
        let (host, port, path) = match parse_https_url(url) {
            Ok(v) => v,
            Err(e) => return AttemptOutcome::Failed(e),
        };

        let agent = to_wide("TifToAviConverter/0.3");
        let host_w = to_wide(&host);
        let verb_w = to_wide("GET");
        let path_w = to_wide(&path);

        let session = match WinHttpHandle::new(unsafe {
            WinHttpOpen(agent.as_ptr(), proxy_mode, ptr::null(), ptr::null(), 0)
        }) {
            Some(h) => h,
            None => {
                return AttemptOutcome::Failed(format!(
                    "WinHttpOpen 失败: {}",
                    std::io::Error::last_os_error()
                ))
            }
        };

        unsafe {
            WinHttpSetTimeouts(session.0, 15_000, 15_000, 30_000, 60_000);
        }

        let connect =
            match WinHttpHandle::new(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), port, 0) })
            {
                Some(h) => h,
                None => {
                    return AttemptOutcome::Failed(format!(
                        "WinHttpConnect 失败: {}",
                        std::io::Error::last_os_error()
                    ))
                }
            };

        let request = match WinHttpHandle::new(unsafe {
            WinHttpOpenRequest(
                connect.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        }) {
            Some(h) => h,
            None => {
                return AttemptOutcome::Failed(format!(
                    "WinHttpOpenRequest 失败: {}",
                    std::io::Error::last_os_error()
                ))
            }
        };

        if unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null_mut(), 0, 0, 0) } == 0 {
            return AttemptOutcome::Failed(format!(
                "发送请求失败: {}",
                std::io::Error::last_os_error()
            ));
        }

        if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
            return AttemptOutcome::Failed(format!(
                "接收响应失败: {}",
                std::io::Error::last_os_error()
            ));
        }

        let mut status_code: u32 = 0;
        let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
        if unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                ptr::null(),
                (&mut status_code as *mut u32).cast::<c_void>(),
                &mut status_size,
                ptr::null_mut(),
            )
        } == 0
        {
            return AttemptOutcome::Failed(format!(
                "读取状态码失败: {}",
                std::io::Error::last_os_error()
            ));
        }

        if !(200..=299).contains(&status_code) {
            return AttemptOutcome::Failed(format!("HTTP 状态码异常: {status_code}"));
        }

        // Content-Length is returned as UTF-16 string; buffer length is in bytes.
        let mut cl_buf = [0u16; 64];
        let mut cl_bytes = (cl_buf.len() * 2) as u32;
        let total_bytes: u64 = if unsafe {
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_CONTENT_LENGTH,
                ptr::null(),
                cl_buf.as_mut_ptr().cast::<c_void>(),
                &mut cl_bytes,
                ptr::null_mut(),
            )
        } != 0
        {
            let u16_len = (cl_bytes as usize) / 2;
            String::from_utf16_lossy(&cl_buf[..u16_len])
                .trim()
                .trim_end_matches('\0')
                .parse::<u64>()
                .unwrap_or(0)
        } else {
            0
        };

        let out_file = match File::create(dest) {
            Ok(f) => f,
            Err(e) => return AttemptOutcome::Failed(format!("创建临时下载文件失败: {e}")),
        };
        let mut writer = BufWriter::with_capacity(128 * 1024, out_file);
        let mut buf = vec![0u8; 64 * 1024];
        let mut downloaded: u64 = 0;
        let start = Instant::now();
        let mut last_emit = Instant::now() - Duration::from_secs(1);

        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                return AttemptOutcome::Cancelled;
            }
            let mut read_len: u32 = 0;
            let ok = unsafe {
                WinHttpReadData(
                    request.0,
                    buf.as_mut_ptr().cast::<c_void>(),
                    buf.len() as u32,
                    &mut read_len,
                )
            };
            if ok == 0 {
                return AttemptOutcome::Failed(format!(
                    "读取数据流失败: {}",
                    std::io::Error::last_os_error()
                ));
            }
            if read_len == 0 {
                break;
            }
            if let Err(e) = writer.write_all(&buf[..read_len as usize]) {
                return AttemptOutcome::Failed(format!("写入临时文件失败: {e}"));
            }
            downloaded += read_len as u64;

            if last_emit.elapsed() >= Duration::from_millis(120) {
                let elapsed = start.elapsed().as_secs_f64().max(0.05);
                let speed_bps = (downloaded as f64 / elapsed) as u64;
                let ratio = if total_bytes > 0 {
                    (downloaded as f64 / total_bytes as f64).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let _ = on_event.send(FfmpegDownloadEvent::Progress {
                    stage: "正在下载 FFmpeg 安装包...".to_string(),
                    downloaded_bytes: downloaded,
                    total_bytes,
                    percent: (ratio * 88.0) as f32,
                    speed_bps,
                    source: source_name.to_string(),
                });
                last_emit = Instant::now();
            }
        }

        if let Err(e) = writer.flush() {
            return AttemptOutcome::Failed(format!("刷新下载文件失败: {e}"));
        }
        if total_bytes > 0 && downloaded < total_bytes {
            return AttemptOutcome::Failed(format!(
                "下载不完整（已下载 {downloaded} / {total_bytes} 字节）"
            ));
        }
        if downloaded < 1024 * 1024 {
            return AttemptOutcome::Failed(format!("下载文件异常过小（仅 {downloaded} 字节）"));
        }

        let elapsed = start.elapsed().as_secs_f64().max(0.05);
        let speed_bps = (downloaded as f64 / elapsed) as u64;
        let _ = on_event.send(FfmpegDownloadEvent::Progress {
            stage: "下载完成，准备解压...".to_string(),
            downloaded_bytes: downloaded,
            total_bytes: downloaded,
            percent: 88.0,
            speed_bps,
            source: source_name.to_string(),
        });

        AttemptOutcome::Ok(downloaded)
    }

    pub fn run_download(cancel_flag: &AtomicBool, on_event: &Channel<FfmpegDownloadEvent>) {
        let target_path = get_managed_ffmpeg_path();
        let bin_dir = match target_path.parent() {
            Some(d) => d.to_path_buf(),
            None => {
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: "无法确定 FFmpeg 缓存目录".to_string(),
                });
                return;
            }
        };

        if let Err(e) = fs::create_dir_all(&bin_dir) {
            let _ = on_event.send(FfmpegDownloadEvent::Error {
                message: format!("创建缓存目录失败 ({}): {e}", bin_dir.display()),
            });
            return;
        }

        let gz_tmp = bin_dir.join("ffmpeg.download.gz.tmp");
        let extract_tmp = bin_dir.join("ffmpeg.extract.tmp");
        cleanup_temp_files(&gz_tmp, &extract_tmp);

        let mut mirror_errors = Vec::new();
        let mut active_source = String::new();
        let mut downloaded_gz_bytes: u64 = 0;

        for (source_name, url) in FFMPEG_MIRRORS {
            if cancel_flag.load(Ordering::SeqCst) {
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Cancelled {
                    message: "已取消 FFmpeg 下载".to_string(),
                });
                return;
            }

            let _ = on_event.send(FfmpegDownloadEvent::Progress {
                stage: format!("正在连接 {source_name}..."),
                downloaded_bytes: 0,
                total_bytes: 0,
                percent: 0.0,
                speed_bps: 0,
                source: (*source_name).to_string(),
            });

            let mut outcome = download_with_proxy_mode(
                url,
                source_name,
                &gz_tmp,
                WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
                cancel_flag,
                on_event,
            );
            if matches!(outcome, AttemptOutcome::Failed(_)) && !cancel_flag.load(Ordering::SeqCst) {
                let _ = fs::remove_file(&gz_tmp);
                outcome = download_with_proxy_mode(
                    url,
                    source_name,
                    &gz_tmp,
                    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                    cancel_flag,
                    on_event,
                );
            }

            match outcome {
                AttemptOutcome::Ok(bytes) => {
                    active_source = (*source_name).to_string();
                    downloaded_gz_bytes = bytes;
                    break;
                }
                AttemptOutcome::Cancelled => {
                    cleanup_temp_files(&gz_tmp, &extract_tmp);
                    let _ = on_event.send(FfmpegDownloadEvent::Cancelled {
                        message: "已取消 FFmpeg 下载".to_string(),
                    });
                    return;
                }
                AttemptOutcome::Failed(err) => {
                    let _ = fs::remove_file(&gz_tmp);
                    mirror_errors.push(format!("{source_name}: {err}"));
                }
            }
        }

        if downloaded_gz_bytes == 0 {
            cleanup_temp_files(&gz_tmp, &extract_tmp);
            let _ = on_event.send(FfmpegDownloadEvent::Error {
                message: format!(
                    "所有下载源均失败，请检查网络连接或手动指定 ffmpeg.exe。\n{}",
                    mirror_errors.join("\n")
                ),
            });
            return;
        }

        // Stream-decompress gzip -> extract_tmp
        let _ = on_event.send(FfmpegDownloadEvent::Progress {
            stage: "正在解压 ffmpeg.exe...".to_string(),
            downloaded_bytes: downloaded_gz_bytes,
            total_bytes: downloaded_gz_bytes,
            percent: 89.0,
            speed_bps: 0,
            source: active_source.clone(),
        });

        let gz_file = match File::open(&gz_tmp) {
            Ok(f) => f,
            Err(e) => {
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: format!("打开下载压缩包失败: {e}"),
                });
                return;
            }
        };
        let mut decoder = GzDecoder::new(gz_file);
        let out_exe = match File::create(&extract_tmp) {
            Ok(f) => f,
            Err(e) => {
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: format!("创建解压临时文件失败: {e}"),
                });
                return;
            }
        };
        let mut exe_writer = BufWriter::with_capacity(256 * 1024, out_exe);
        let mut dec_buf = vec![0u8; 128 * 1024];
        let mut extracted: u64 = 0;
        let mut pe_header = [0u8; 2];
        let mut header_filled = 0usize;
        let mut last_emit = Instant::now();

        loop {
            if cancel_flag.load(Ordering::SeqCst) {
                drop(exe_writer);
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Cancelled {
                    message: "已取消 FFmpeg 安装".to_string(),
                });
                return;
            }
            let n = match decoder.read(&mut dec_buf) {
                Ok(n) => n,
                Err(e) => {
                    drop(exe_writer);
                    cleanup_temp_files(&gz_tmp, &extract_tmp);
                    let _ = on_event.send(FfmpegDownloadEvent::Error {
                        message: format!("解压 FFmpeg 失败: {e}"),
                    });
                    return;
                }
            };
            if n == 0 {
                break;
            }
            if header_filled < 2 {
                let take = (2 - header_filled).min(n);
                pe_header[header_filled..header_filled + take].copy_from_slice(&dec_buf[..take]);
                header_filled += take;
            }
            if let Err(e) = exe_writer.write_all(&dec_buf[..n]) {
                drop(exe_writer);
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: format!("写入 ffmpeg.exe 失败: {e}"),
                });
                return;
            }
            extracted += n as u64;
            if last_emit.elapsed() >= Duration::from_millis(120) {
                let est = (extracted as f64 / (85.0 * 1024.0 * 1024.0)).clamp(0.0, 1.0);
                let _ = on_event.send(FfmpegDownloadEvent::Progress {
                    stage: "正在解压 ffmpeg.exe...".to_string(),
                    downloaded_bytes: downloaded_gz_bytes,
                    total_bytes: downloaded_gz_bytes,
                    percent: (88.0 + est * 8.0) as f32,
                    speed_bps: 0,
                    source: active_source.clone(),
                });
                last_emit = Instant::now();
            }
        }

        if let Err(e) = exe_writer.flush() {
            cleanup_temp_files(&gz_tmp, &extract_tmp);
            let _ = on_event.send(FfmpegDownloadEvent::Error {
                message: format!("刷新解压文件失败: {e}"),
            });
            return;
        }
        drop(exe_writer);
        drop(decoder);

        if extracted < MIN_FFMPEG_EXE_BYTES || &pe_header != b"MZ" {
            cleanup_temp_files(&gz_tmp, &extract_tmp);
            let _ = on_event.send(FfmpegDownloadEvent::Error {
                message: format!(
                    "解压结果校验失败（非有效 Windows 可执行文件或体积异常: {extracted} 字节）"
                ),
            });
            return;
        }

        let _ = on_event.send(FfmpegDownloadEvent::Progress {
            stage: "正在校验 FFmpeg 可执行文件...".to_string(),
            downloaded_bytes: downloaded_gz_bytes,
            total_bytes: downloaded_gz_bytes,
            percent: 97.0,
            speed_bps: 0,
            source: active_source,
        });

        let version = match verify_ffmpeg_binary(&extract_tmp) {
            Ok(v) => v,
            Err(e) => {
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: format!("FFmpeg 校验失败: {e}"),
                });
                return;
            }
        };

        if target_path.exists() {
            if let Err(e) = fs::remove_file(&target_path) {
                cleanup_temp_files(&gz_tmp, &extract_tmp);
                let _ = on_event.send(FfmpegDownloadEvent::Error {
                    message: format!("无法覆盖旧版 ffmpeg.exe（可能正在使用中）: {e}"),
                });
                return;
            }
        }

        if let Err(e) = fs::rename(&extract_tmp, &target_path) {
            cleanup_temp_files(&gz_tmp, &extract_tmp);
            let _ = on_event.send(FfmpegDownloadEvent::Error {
                message: format!("保存 ffmpeg.exe 到缓存目录失败: {e}"),
            });
            return;
        }

        let _ = fs::remove_file(&gz_tmp);
        let _ = on_event.send(FfmpegDownloadEvent::Finished {
            path: target_path.to_string_lossy().to_string(),
            version,
        });
    }
}

pub fn run_download_ffmpeg(cancel_flag: &AtomicBool, on_event: &Channel<FfmpegDownloadEvent>) {
    #[cfg(windows)]
    {
        win_dl::run_download(cancel_flag, on_event);
    }
    #[cfg(not(windows))]
    {
        let _ = (cancel_flag, on_event);
        let _ = on_event.send(FfmpegDownloadEvent::Error {
            message: "当前平台暂不支持一键自动下载 FFmpeg，请通过系统包管理器安装或在设置中手动指定路径。"
                .to_string(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::parse_https_url;

    #[test]
    fn parse_https_url_handles_default_and_custom_ports() {
        let (h, p, path) = parse_https_url(
            "https://cdn.npmmirror.com/binaries/ffmpeg-static/b6.1.1/ffmpeg-win32-x64.gz",
        )
        .unwrap();
        assert_eq!(h, "cdn.npmmirror.com");
        assert_eq!(p, 443);
        assert_eq!(
            path,
            "/binaries/ffmpeg-static/b6.1.1/ffmpeg-win32-x64.gz"
        );

        let (h2, p2, path2) = parse_https_url("https://example.com:8443/a/b.gz").unwrap();
        assert_eq!(h2, "example.com");
        assert_eq!(p2, 8443);
        assert_eq!(path2, "/a/b.gz");

        assert!(parse_https_url("http://insecure.example/a.gz").is_err());
        assert!(parse_https_url("https:///missing-host").is_err());
    }
}
