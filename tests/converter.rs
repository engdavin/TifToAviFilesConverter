use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tif_to_avi_converter::avi::parse_avi;
use tif_to_avi_converter::config::{load_config, save_config, AppConfig};
use tif_to_avi_converter::converter::{
    build_ffmpeg_mp4_args, convert_avi_to_mp4, convert_tif_to_avi, detect_prefixes, extract_number,
    is_codec_mp4_remux_safe, is_codec_raw_uncompressed, parse_ffmpeg_progress_frame,
    read_preview_jpeg, scan_batch_root, scan_tif_folder, suggest_mp4_path, suggest_output_path,
    ConversionOptions, ConvertError, Mp4Mode, Mp4Options,
};
use tiff::encoder::colortype::{Gray16, Gray8, RGB8, RGBA8};
use tiff::encoder::TiffEncoder;

fn write_rgb(path: &Path, width: u32, height: u32, value: u8) {
    let file = File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let data = vec![value; (width * height * 3) as usize];
    encoder
        .write_image::<RGB8>(width, height, &data)
        .unwrap();
}

fn write_rgb_pixels(path: &Path, width: u32, height: u32, rgb: [u8; 3]) {
    let file = File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let mut data = Vec::with_capacity((width * height * 3) as usize);
    for _ in 0..(width * height) {
        data.extend_from_slice(&rgb);
    }
    encoder
        .write_image::<RGB8>(width, height, &data)
        .unwrap();
}

fn write_gray(path: &Path, width: u32, height: u32, value: u8) {
    let file = File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let data = vec![value; (width * height) as usize];
    encoder
        .write_image::<Gray8>(width, height, &data)
        .unwrap();
}

fn write_rgba(path: &Path, width: u32, height: u32, value: u8) {
    let file = File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let data = vec![value; (width * height * 4) as usize];
    encoder
        .write_image::<RGBA8>(width, height, &data)
        .unwrap();
}

fn write_gray16(path: &Path, width: u32, height: u32, value: u16) {
    let file = File::create(path).unwrap();
    let mut encoder = TiffEncoder::new(file).unwrap();
    let data = vec![value; (width * height) as usize];
    encoder
        .write_image::<Gray16>(width, height, &data)
        .unwrap();
}

fn temp_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("tif2avi_test_")
        .tempdir()
        .unwrap()
}

#[test]
fn natural_numeric_sort_and_prefix_detection() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("X10");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in [1u32, 2, 10, 11, 3] {
        write_rgb(&seq_dir.join(format!("录像_03_T{idx}.tif")), 48, 32, (idx * 15) as u8);
    }
    write_rgb(&seq_dir.join("other_image.tif"), 48, 32, 0);

    let names: Vec<String> = fs::read_dir(&seq_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .collect();
    let prefixes = detect_prefixes(&names);
    assert_eq!(prefixes[0].0, "录像_03_T");
    assert_eq!(prefixes[0].1, 5);

    let scan = scan_tif_folder(&seq_dir, None).unwrap();
    assert_eq!(scan.prefix, "录像_03_T");
    let indices: Vec<usize> = scan.frames.iter().map(|f| f.index).collect();
    assert_eq!(indices, vec![1, 2, 3, 10, 11]);
    assert_eq!(scan.start_index, 1);
    assert_eq!(scan.end_index, 11);
    assert_eq!(scan.missing_indices_count, 6);
    assert_eq!((scan.width, scan.height), (48, 32));
    assert_eq!(extract_number("录像_03_T10.tif", "录像_03_T"), Some(10));
    assert_eq!(
        suggest_output_path(&seq_dir),
        temp.path().join("X10_output_video.avi")
    );
}

#[test]
fn empty_prefix_all_tif_files() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("all_tifs");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in [2u32, 1, 10] {
        write_rgb(&seq_dir.join(format!("frame_{idx}.tif")), 32, 24, (idx * 20) as u8);
    }

    let scan = scan_tif_folder(&seq_dir, Some("")).unwrap();
    assert_eq!(scan.prefix, "");
    let indices: Vec<usize> = scan.frames.iter().map(|f| f.index).collect();
    assert_eq!(indices, vec![1, 2, 10]);

    let out_avi = temp.path().join("all_out.avi");
    let res = convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: String::new(),
            fps: 20.0,
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();
    assert!(res.verified);
    assert_eq!(res.added_frames, 3);
    assert!(out_avi.is_file());
}

#[test]
fn mixed_formats_resize_and_corrupted_skip() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("mixed");
    fs::create_dir_all(&seq_dir).unwrap();
    write_rgb(&seq_dir.join("img_T1.tif"), 60, 40, 200);
    write_gray(&seq_dir.join("img_T2.tif"), 60, 40, 120);
    write_rgba(&seq_dir.join("img_T3.tif"), 60, 40, 180);
    write_gray16(&seq_dir.join("img_T4.tif"), 30, 20, 30000);
    fs::write(seq_dir.join("img_T5.tif"), b"not_a_valid_tiff_file").unwrap();

    let out_avi = temp.path().join("mixed.avi");
    let logs: std::cell::RefCell<Vec<(String, String)>> = std::cell::RefCell::new(Vec::new());
    let res = convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: "img_T".to_string(),
            fps: 15.0,
            resize_to_first: true,
            verify_output: true,
            ..Default::default()
        },
        |_, _, _| {},
        |lvl, msg| logs.borrow_mut().push((lvl.to_string(), msg.to_string())),
        None,
    )
    .unwrap();
    assert_eq!(res.total_matched, 5);
    assert_eq!(res.added_frames, 4);
    assert_eq!(res.skipped_frames, 1);
    assert_eq!((res.width, res.height), (60, 40));
    assert!(res.verified);
    assert_eq!(res.verified_frame_count, Some(4));
    let logs = logs.into_inner();
    assert!(logs
        .iter()
        .any(|(lvl, msg)| lvl == "ERROR" && msg.contains("img_T5.tif")));
}

#[test]
fn chinese_paths_support() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("中文输入目录");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in 1..=4u32 {
        write_rgb(&seq_dir.join(format!("录像_03_T{idx}.tif")), 32, 32, (idx * 30) as u8);
    }
    let out_avi = temp.path().join("中文输出文件夹").join("中文输出视频.avi");
    let res = convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: "录像_03_T".to_string(),
            fps: 25.0,
            verify_output: true,
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();
    assert!(out_avi.is_file());
    assert!(res.verified);
    assert_eq!(res.added_frames, 4);
}

#[test]
fn cancel_conversion_leaves_no_partial_output() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("cancel_seq");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in 1..=10u32 {
        write_rgb(&seq_dir.join(format!("T{idx}.tif")), 32, 32, (idx * 20) as u8);
    }
    let out_avi = temp.path().join("cancelled.avi");
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_cb = cancel.clone();

    let result = convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: "T".to_string(),
            fps: 30.0,
            ..Default::default()
        },
        |current, _, _| {
            if current >= 2 {
                cancel_cb.store(true, Ordering::SeqCst);
            }
        },
        |_, _| {},
        Some(cancel.clone()),
    );
    assert!(matches!(result, Err(ConvertError::Cancelled(_))));
    assert!(!out_avi.exists());
}

#[test]
fn iyuv_codec_conversion_works() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("iyuv_seq");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in 1..=3u32 {
        write_rgb_pixels(&seq_dir.join(format!("s_T{idx}.tif")), 32, 24, [idx as u8 * 40, 100, 200]);
    }
    let out_avi = temp.path().join("iyuv.avi");
    let res = convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: "s_T".to_string(),
            fps: 12.0,
            codec: "IYUV".to_string(),
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();
    assert_eq!(res.codec_used, "IYUV");
    assert!(res.verified);
    assert_eq!(res.added_frames, 3);
}

#[test]
fn batch_root_scan_and_config_roundtrip() {
    let temp = temp_dir();
    let batch_root = temp.path().join("batch");
    fs::create_dir_all(batch_root.join("sample_A")).unwrap();
    fs::create_dir_all(batch_root.join("sample_B")).unwrap();
    fs::create_dir_all(batch_root.join("empty_dir")).unwrap();

    for idx in 1..=3u32 {
        write_rgb(&batch_root.join("sample_A").join(format!("rec_T{idx}.tif")), 16, 16, 0);
    }
    for idx in 1..=2u32 {
        write_rgb(&batch_root.join("sample_B").join(format!("clip_T{idx}.tif")), 16, 16, 0);
    }

    let items = scan_batch_root(&batch_root, None).unwrap();
    let names: Vec<String> = items.iter().map(|i| i.folder_name.clone()).collect();
    assert_eq!(names, vec!["sample_A", "sample_B"]);
    let prefixes: Vec<String> = items.iter().map(|i| i.prefix.clone()).collect();
    assert_eq!(prefixes, vec!["rec_T", "clip_T"]);
    let counts: Vec<usize> = items.iter().map(|i| i.file_count).collect();
    assert_eq!(counts, vec![3, 2]);
    assert_eq!((items[0].width, items[0].height), (16, 16));
    assert_eq!(items[0].missing_indices_count, 0);

    let cfg_path = temp.path().join("cfg.json");
    let cfg = AppConfig {
        input_folder: batch_root.join("sample_A").to_string_lossy().to_string(),
        output_folder: temp.path().to_string_lossy().to_string(),
        batch_root: String::new(),
        batch_output_dir: String::new(),
        fps: 24.0,
        codec: "MJPG".to_string(),
        resize_to_first: false,
        verify_output: true,
        dark_mode: true,
        ffmpeg_path: "C:\\tools\\ffmpeg.exe".to_string(),
        auto_export_mp4: true,
        mp4_mode: "math_lossless".to_string(),
        mp4_preset: "slow".to_string(),
        mp4_faststart: false,
        mp4_keep_audio: false,
        mp4_keep_source_avi: false,
        mp4_output_dir: temp.path().join("mp4_out").to_string_lossy().to_string(),
    };
    assert!(save_config(&cfg, Some(&cfg_path)));
    let loaded = load_config(Some(&cfg_path));
    assert_eq!(loaded, cfg);

    // Backward compatibility with legacy config.json missing new MP4/FFmpeg fields
    let legacy_path = temp.path().join("legacy.json");
    fs::write(
        &legacy_path,
        r#"{"input_folder":"","output_folder":"","fps":15.0,"codec":"MJPG"}"#,
    )
    .unwrap();
    let legacy = load_config(Some(&legacy_path));
    assert_eq!(legacy.fps, 15.0);
    assert_eq!(legacy.codec, "MJPG");
    assert_eq!(legacy.mp4_mode, "visual_lossless");
    assert_eq!(legacy.mp4_preset, "medium");
    assert!(legacy.mp4_faststart);
    assert!(legacy.mp4_keep_audio);
    assert!(legacy.mp4_keep_source_avi);
    assert!(!legacy.auto_export_mp4);
}

#[test]
fn avi_parse_extracts_codec_fps_and_size() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("parse_seq");
    fs::create_dir_all(&seq_dir).unwrap();
    for idx in 1..=3u32 {
        write_rgb_pixels(&seq_dir.join(format!("p_T{idx}.tif")), 64, 48, [100, 120, 140]);
    }

    let mjpg_avi = temp.path().join("mjpg.avi");
    convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: mjpg_avi.to_string_lossy().to_string(),
            prefix: "p_T".to_string(),
            fps: 24.0,
            codec: "MJPG".to_string(),
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();
    let mjpg_info = parse_avi(&mjpg_avi).unwrap();
    assert_eq!(mjpg_info.codec, "MJPG");
    assert_eq!((mjpg_info.width, mjpg_info.height), (64, 48));
    assert_eq!(mjpg_info.frame_count, 3);
    assert!((mjpg_info.fps - 24.0).abs() < 0.05);
    assert!(!mjpg_info.has_audio);
    assert!(mjpg_info.file_size_bytes > 0);

    let iyuv_avi = temp.path().join("iyuv.avi");
    convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: iyuv_avi.to_string_lossy().to_string(),
            prefix: "p_T".to_string(),
            fps: 12.5,
            codec: "IYUV".to_string(),
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();
    let iyuv_info = parse_avi(&iyuv_avi).unwrap();
    assert_eq!(iyuv_info.codec, "IYUV");
    assert_eq!(iyuv_info.frame_count, 3);
    assert!((iyuv_info.fps - 12.5).abs() < 0.05);
    assert!(!iyuv_info.has_audio);
}

#[test]
fn mp4_helpers_and_ffmpeg_args_builder() {
    assert!(is_codec_mp4_remux_safe("H264"));
    assert!(is_codec_mp4_remux_safe("divx"));
    assert!(is_codec_mp4_remux_safe("XVID"));
    assert!(!is_codec_mp4_remux_safe("MJPG"));
    assert!(!is_codec_mp4_remux_safe("IYUV"));
    assert!(is_codec_raw_uncompressed("IYUV"));
    assert!(!is_codec_raw_uncompressed("MJPG"));

    assert_eq!(parse_ffmpeg_progress_frame("frame=142"), Some(142));
    assert_eq!(parse_ffmpeg_progress_frame("frame=  7 "), Some(7));
    assert_eq!(parse_ffmpeg_progress_frame("fps=29.97"), None);

    let temp = temp_dir();
    let input = temp.path().join("sample.avi");
    let same_dir = suggest_mp4_path(&input, None);
    assert_eq!(same_dir, temp.path().join("sample.mp4"));
    let custom_dir = temp.path().join("out");
    assert_eq!(suggest_mp4_path(&input, Some(&custom_dir)), custom_dir.join("sample.mp4"));

    // 1. Visual lossless with odd resolution & no audio
    let odd_info = tif_to_avi_converter::avi::AviInfo {
        frame_count: 10,
        width: 641,
        height: 480,
        fps: 30.0,
        codec: "MJPG".to_string(),
        has_audio: false,
        file_size_bytes: 1024,
    };
    let opts_visual = Mp4Options {
        mode: Mp4Mode::VisualLossless,
        preset: "fast".to_string(),
        faststart: true,
        keep_audio: true,
        ..Default::default()
    };
    let args_v = build_ffmpeg_mp4_args(&input, &same_dir, &opts_visual, Some(&odd_info));
    assert!(args_v.contains(&"-vf".to_string()));
    assert!(args_v.contains(&"pad=ceil(iw/2)*2:ceil(ih/2)*2".to_string()));
    assert!(args_v.contains(&"17".to_string()));
    assert!(args_v.contains(&"yuv420p".to_string()));
    assert!(args_v.contains(&"-an".to_string()));
    assert!(args_v.contains(&"+faststart".to_string()));

    // 2. Math lossless with audio
    let even_audio = tif_to_avi_converter::avi::AviInfo {
        frame_count: 10,
        width: 640,
        height: 480,
        fps: 30.0,
        codec: "MJPG".to_string(),
        has_audio: true,
        file_size_bytes: 1024,
    };
    let opts_math = Mp4Options {
        mode: Mp4Mode::MathLossless,
        preset: "slow".to_string(),
        faststart: false,
        keep_audio: true,
        ..Default::default()
    };
    let args_m = build_ffmpeg_mp4_args(&input, &same_dir, &opts_math, Some(&even_audio));
    assert!(args_m.contains(&"0".to_string()));
    assert!(args_m.contains(&"slow".to_string()));
    assert!(args_m.contains(&"aac".to_string()));
    assert!(!args_m.contains(&"+faststart".to_string()));

    // 3. Remux copy with audio
    let opts_copy = Mp4Options {
        mode: Mp4Mode::RemuxCopy,
        faststart: true,
        keep_audio: true,
        ..Default::default()
    };
    let args_c = build_ffmpeg_mp4_args(&input, &same_dir, &opts_copy, Some(&even_audio));
    assert!(args_c.contains(&"-c:v".to_string()));
    assert!(args_c.contains(&"-c:a".to_string()));
    assert!(args_c.contains(&"copy".to_string()));
}

#[test]
fn mp4_error_handling_for_raw_remux_and_missing_ffmpeg() {
    let temp = temp_dir();
    let seq_dir = temp.path().join("raw_seq");
    fs::create_dir_all(&seq_dir).unwrap();
    write_rgb_pixels(&seq_dir.join("r_T1.tif"), 32, 24, [10, 20, 30]);
    let iyuv_avi = temp.path().join("raw.avi");
    convert_tif_to_avi(
        &ConversionOptions {
            input_folder: seq_dir.to_string_lossy().to_string(),
            output_video: iyuv_avi.to_string_lossy().to_string(),
            prefix: "r_T".to_string(),
            fps: 10.0,
            codec: "IYUV".to_string(),
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap();

    // Raw uncompressed AVI + RemuxCopy should fail with a clear message before invoking ffmpeg
    let err_raw = convert_avi_to_mp4(
        &Mp4Options {
            input_avi: iyuv_avi.to_string_lossy().to_string(),
            output_mp4: temp.path().join("out_raw.mp4").to_string_lossy().to_string(),
            mode: Mp4Mode::RemuxCopy,
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(err_raw.contains("IYUV"), "unexpected error: {err_raw}");

    // Non-existent custom ffmpeg path should fail clearly
    let err_ff = convert_avi_to_mp4(
        &Mp4Options {
            input_avi: iyuv_avi.to_string_lossy().to_string(),
            output_mp4: temp.path().join("out_ff.mp4").to_string_lossy().to_string(),
            mode: Mp4Mode::VisualLossless,
            ffmpeg_path: temp.path().join("does_not_exist_ffmpeg.exe").to_string_lossy().to_string(),
            ..Default::default()
        },
        |_, _, _| {},
        |_, _| {},
        None,
    )
    .unwrap_err()
    .to_string();
    assert!(err_ff.contains("ffmpeg"), "unexpected error: {err_ff}");
}

#[test]
fn preview_jpeg_encodes_valid_jfif() {
    let temp = temp_dir();
    let img_path = temp.path().join("preview_sample.tif");
    write_rgb_pixels(&img_path, 320, 200, [48, 128, 220]);

    let (w, h, jpeg) = read_preview_jpeg(&img_path, (160, 160), 82).unwrap();
    assert_eq!((w, h), (160, 100));
    assert!(jpeg.len() > 16);
    assert_eq!(jpeg[0], 0xFF);
    assert_eq!(jpeg[1], 0xD8);
}

#[test]
fn managed_ffmpeg_path_has_expected_structure() {
    let p = tif_to_avi_converter::avi::get_managed_ffmpeg_path();
    let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
    if cfg!(windows) {
        assert_eq!(file_name, "ffmpeg.exe");
    } else {
        assert_eq!(file_name, "ffmpeg");
    }
    let bin_dir = p.parent().expect("missing bin dir");
    assert_eq!(bin_dir.file_name().and_then(|s| s.to_str()), Some("bin"));
    let app_dir = bin_dir.parent().expect("missing app dir");
    let app_dir_name = app_dir.file_name().and_then(|s| s.to_str()).unwrap_or("");
    assert!(
        app_dir_name == "TifToAviConverter" || app_dir_name == ".tif_to_avi_converter",
        "unexpected app dir name: {app_dir_name}"
    );
}

#[test]
fn ycbcr_tiff_dimensions_and_ffmpeg_fallback_decode() {
    let Some(ffmpeg_bin) = tif_to_avi_converter::avi::resolve_ffmpeg_executable(None) else {
        return;
    };
    let temp = temp_dir();
    let tif_path = temp.path().join("frame_0001.tif");
    let status = std::process::Command::new(&ffmpeg_bin)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=16x16:d=1",
            "-frames:v",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-compression_algo",
            "lzw",
        ])
        .arg(&tif_path)
        .status()
        .expect("spawn ffmpeg");
    assert!(status.success(), "ffmpeg failed to synthesize yuv420p LZW TIFF");

    assert_eq!(
        tif_to_avi_converter::converter::read_image_size(&tif_path).unwrap(),
        (16, 16)
    );
    let bgr = tif_to_avi_converter::converter::read_image_bgr(&tif_path).unwrap();
    assert_eq!((bgr.width, bgr.height), (16, 16));
    assert_eq!(bgr.data.len(), 16 * 16 * 3);

    let (pw, ph, jpeg) = read_preview_jpeg(&tif_path, (16, 16), 82).unwrap();
    assert_eq!((pw, ph), (16, 16));
    assert!(jpeg.len() > 16);
    assert_eq!(&jpeg[0..2], &[0xFF, 0xD8]);

    let scan = scan_tif_folder(temp.path(), None).unwrap();
    assert_eq!(scan.frames.len(), 1);
    assert_eq!((scan.width, scan.height), (16, 16));
}
