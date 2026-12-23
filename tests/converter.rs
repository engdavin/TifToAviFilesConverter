use std::fs::{self, File};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tif_to_avi_converter::config::{load_config, save_config, AppConfig};
use tif_to_avi_converter::converter::{
    convert_tif_to_avi, detect_prefixes, extract_number, scan_batch_root, scan_tif_folder,
    suggest_output_path, ConversionOptions, ConvertError,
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
    };
    assert!(save_config(&cfg, Some(&cfg_path)));
    let loaded = load_config(Some(&cfg_path));
    assert_eq!(loaded, cfg);
}
