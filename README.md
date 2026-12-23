# TIF 图像序列转 AVI 视频软件（Rust 重构版）

将原 Python 版 `TifToAviConverter` 完整重构为 Rust 桌面程序：纯 Rust 核心转换引擎 + `egui/eframe` 桌面界面，支持单文件夹与批量子文件夹转换。

## 主要功能

- **单文件夹转换**
  - 自动扫描 `.tif` / `.tiff` 文件，自动识别常见序列前缀（如 `录像_03_T`），也可切换为“全部 `.tif/.tiff` 文件（不限前缀）”或手输前缀。
  - 按文件名中的数字索引自然排序，统计索引范围、跳号数量、分辨率与预计时长，并显示首帧缩略图。
  - 支持自定义帧率（FPS）与编码器：`AUTO` 按 `MJPG → DIVX → IYUV → XVID` 回退。
  - 兼容灰度、RGB、RGBA、调色板及 16 位科研 TIF（16 位按全局最大值语义归一化到 8 位），尺寸不一致时可自动缩放至首帧尺寸。
  - 完整支持中文路径：先写入 ASCII 安全临时目录，校验成功后再原子移动到目标路径。
  - 可选生成后校验视频帧数与分辨率。
- **批量子文件夹转换**
  - 扫描根目录下包含 TIF 序列的直接子文件夹，支持勾选/全选后批量输出 `<子文件夹名>_output_video.avi`。
- **界面与便捷性**
  - 实时进度条、当前帧、已用时间与预计剩余时间；彩色日志、清空/导出日志；可随时取消并清理临时文件。
  - 转换完成后可打开输出目录或调用系统默认播放器播放视频。
  - 自动记忆上次路径与参数：Windows 保存于 `%APPDATA%\TifToAviConverter\config.json`，其他平台保存于 `~/.tif_to_avi_converter/config.json`。

## 编码后端说明

| 编码器 | 实现 | 说明 |
|---|---|---|
| `MJPG` | 内置纯 Rust 实现 | 无需外部依赖 |
| `IYUV` | 内置纯 Rust 实现 | 要求宽高为偶数 |
| `DIVX` / `XVID` | 调用系统 `ffmpeg` | 需要 `PATH` 中存在 `ffmpeg`，否则自动回退/报错 |

`AUTO` 默认优先使用内置 `MJPG`。

## 构建与运行

### 开发运行

```bash
cargo run
```

### 运行单元测试

```bash
cargo test
```

### 端到端自检（中文路径 + 混合 TIF 格式）

```bash
cargo run -- --self-test report.json
```

### 发布构建

```bash
cargo build --release
```

构建产物位于 `target/release/TifToAviConverter`（Windows 下为 `TifToAviConverter.exe`）。

## 项目结构

```text
Cargo.toml
src/
  main.rs       # 入口与 --self-test 自检
  lib.rs        # 模块导出
  config.rs     # 配置持久化
  converter.rs  # 扫描/前缀检测/转换引擎/批量扫描
  avi.rs        # AVI 写入器（MJPG/IYUV）、ffmpeg 后端、AVI 校验解析
  ui.rs         # egui/eframe 桌面界面
tests/
  converter.rs  # 核心逻辑与配置单元测试
assets/app.ico
```
