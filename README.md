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
  - 冷灰白 + 科技蓝 + 深色预览区的现代化布局：顶部精简工具栏、左侧参数面板、右侧大预览、固定底部状态与操作栏。
  - 支持将文件夹直接拖入窗口，自动扫描序列、识别前缀、加载预览并填写输出路径。
  - 参数区做减法：仅默认展示文件前缀、帧率、编码与输出文件，缩放/校验收进「高级设置」。
  - 输出文件默认显示文件名（悬停可查看完整路径），左侧参数卡片与右侧预览卡片顶部对齐。
  - 可编辑下拉帧率与编码器；扫描与预览图、逐帧预览均在后台线程加载，带小容量纹理缓存，避免界面卡顿。
  - 深色预览区支持逐帧浏览：滑块、「上一帧/下一帧」按钮、`←` / `→` 方向键切换，并支持放大预览窗口。
  - 预览下方等宽展示帧数、分辨率、预计时长，并提示序列连续性/跳号信息。
  - 统一的线性图标（目录、播放、取消、刷新、放大、日志、导出等），完整快捷键：`Ctrl/Cmd+O` 选择目录、`Ctrl/Cmd+Enter` 开始转换、`Esc` 取消、左右方向键逐帧。
  - 支持深色模式（设置面板切换并持久化到配置文件），浅色/深色两套配色覆盖全部面板与控件。
  - 批量模式为自适应铺满的任务队列：展示每个子文件夹的图像数量、分辨率、预计时长、跳号与转换状态，支持全选/反选/移除以及「仅重试失败任务」。
  - 底部操作栏随状态自动切换（就绪 / 转换中 / 完成 / 失败），完成与失败默认以界面内状态呈现。
  - 运行日志默认折叠，出错时自动展开；日志面板支持拖动调整高度，中央工作区支持纵向滚动，避免窗口较小时内容被截断；支持清空/导出日志。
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

### 方式一：Tauri v2 桌面界面（React + TypeScript + Tailwind CSS，推荐）

```bash
pnpm install
pnpm tauri dev    # 开发调试
pnpm tauri build  # 打包安装程序与可执行文件
```

### 方式二：原版 egui 桌面界面（向后兼容保留）

```bash
cargo run
```

### 运行核心单元测试

```bash
cargo test
```

### 端到端自检（中文路径 + 混合 TIF 格式）

```bash
cargo run -- --self-test report.json
```

### 核心库 / 原版发布构建

```bash
cargo build --release
```

构建产物位于 `target/release/TifToAviConverter`（Windows 下为 `TifToAviConverter.exe`）；Tauri v2 构建产物位于 `src-tauri/target/release/`。

## 项目结构

```text
package.json / vite.config.ts / tsconfig.json / index.html
frontend/       # Tauri v2 React + TypeScript + Tailwind CSS 界面
src-tauri/      # Tauri v2 Rust 命令薄壳（IPC 二进制预览 + Channel 进度推流）
Cargo.toml      # 核心引擎 crate（默认启用 legacy-egui feature 兼容原版界面）
src/
  main.rs       # 原版入口与 --self-test 自检
  lib.rs        # 模块导出
  config.rs     # 配置持久化（兼容旧版 config.json，新增 MP4/FFmpeg 设置）
  converter.rs  # TIF 扫描/转换引擎、批量扫描、AVI→MP4 转换与 JPEG 预览编码
  avi.rs        # AVI 写入器（MJPG/IYUV）、ffmpeg 探测与 AVI 完整头解析
  ui.rs         # 原版 egui/eframe 桌面界面（可选 feature: legacy-egui）
tests/
  converter.rs  # 核心逻辑、AVI 解析、MP4 参数、预览编码与配置单元测试
assets/app.ico
```
