use std::fs::{self, File};
use std::path::Path;
use tif_to_avi_converter::converter::{convert_tif_to_avi, ConversionOptions};
#[cfg(feature = "legacy-egui")]
use tif_to_avi_converter::ui::run_gui;

fn write_rgb_tiff(path: &Path, width: u32, height: u32, value: u8) -> anyhow::Result<()> {
    let file = File::create(path)?;
    let mut encoder = tiff::encoder::TiffEncoder::new(file)?;
    let data = vec![value; (width * height * 3) as usize];
    encoder.write_image::<tiff::encoder::colortype::RGB8>(width, height, &data)?;
    Ok(())
}

fn write_gray_tiff(path: &Path, width: u32, height: u32, value: u8) -> anyhow::Result<()> {
    let file = File::create(path)?;
    let mut encoder = tiff::encoder::TiffEncoder::new(file)?;
    let data = vec![value; (width * height) as usize];
    encoder.write_image::<tiff::encoder::colortype::Gray8>(width, height, &data)?;
    Ok(())
}

fn write_rgba_tiff(path: &Path, width: u32, height: u32, value: u8) -> anyhow::Result<()> {
    let file = File::create(path)?;
    let mut encoder = tiff::encoder::TiffEncoder::new(file)?;
    let data = vec![value; (width * height * 4) as usize];
    encoder.write_image::<tiff::encoder::colortype::RGBA8>(width, height, &data)?;
    Ok(())
}

fn write_gray16_tiff(path: &Path, width: u32, height: u32, value: u16) -> anyhow::Result<()> {
    let file = File::create(path)?;
    let mut encoder = tiff::encoder::TiffEncoder::new(file)?;
    let data = vec![value; (width * height) as usize];
    encoder.write_image::<tiff::encoder::colortype::Gray16>(width, height, &data)?;
    Ok(())
}

fn run_self_test(report_path: &Path) -> i32 {
    let mut report = serde_json::json!({
        "status": "error",
        "gui_initialized": null,
        "verified": false,
    });

    let result: anyhow::Result<i32> = (|| {
        let temp_root = tempfile::Builder::new()
            .prefix("tif2avi_selftest_")
            .tempdir()?;
        let in_dir = temp_root.path().join("中文测试序列");
        fs::create_dir_all(&in_dir)?;
        let out_avi = temp_root.path().join("中文输出视频.avi");

        write_rgb_tiff(&in_dir.join("录像_03_T1.tif"), 80, 64, 200)?;
        write_gray_tiff(&in_dir.join("录像_03_T2.tif"), 80, 64, 128)?;
        write_rgba_tiff(&in_dir.join("录像_03_T10.tif"), 80, 64, 180)?;
        write_gray16_tiff(&in_dir.join("录像_03_T11.tif"), 60, 48, 32000)?;

        let options = ConversionOptions {
            input_folder: in_dir.to_string_lossy().to_string(),
            output_video: out_avi.to_string_lossy().to_string(),
            prefix: "录像_03_T".to_string(),
            fps: 15.0,
            codec: "AUTO".to_string(),
            resize_to_first: true,
            verify_output: true,
            ..Default::default()
        };

        let res = convert_tif_to_avi(&options, |_, _, _| {}, |_, _| {}, None)?;
        let output_exists = Path::new(&res.output_video).is_file();
        let verified = res.verified && res.added_frames == 4;
        report = serde_json::json!({
            "status": "ok",
            "gui_initialized": null,
            "output_exists": output_exists,
            "added_frames": res.added_frames,
            "codec_used": res.codec_used,
            "verified": verified,
            "verified_frame_count": res.verified_frame_count,
        });
        Ok(if output_exists && verified { 0 } else { 1 })
    })();

    let exit_code = match result {
        Ok(code) => code,
        Err(err) => {
            report["error"] = serde_json::Value::String(err.to_string());
            1
        }
    };

    if let Some(parent) = report_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(
        report_path,
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string()),
    );
    exit_code
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--self-test" {
        let code = run_self_test(Path::new(&args[2]));
        std::process::exit(code);
    }
    #[cfg(feature = "legacy-egui")]
    {
        if let Err(err) = run_gui() {
            eprintln!("GUI 启动失败: {err}");
            std::process::exit(1);
        }
    }
    #[cfg(not(feature = "legacy-egui"))]
    {
        eprintln!("当前构建未启用 legacy-egui GUI，请运行 Tauri v2 版本或使用 --self-test <report.json>");
        std::process::exit(1);
    }
}
