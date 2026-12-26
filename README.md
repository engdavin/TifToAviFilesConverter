# TifToAviConverter

TIF 图像序列转 AVI / MP4 的桌面工具，底层用 Rust 处理，界面用 Tauri v2 + React 构建。

## 功能

- **TIF → AVI**：自动识别序列前缀并按数字排序，标出跳号帧；支持滚轮缩放、时间轴拖动预览、批量处理多个目录；转换后可同步导出同名 MP4。
- **AVI → MP4**：支持单个文件或整个目录导入，自动读取编码、分辨率、帧数和音轨，并给出推荐的转换模式。
- **格式与路径**：支持灰度、RGB、RGBA、调色板及 16 位 TIFF（自动归一化到 8 位）；遇到 `YCbCr` 等特殊 TIFF 时自动回退到 FFmpeg 解码；先写 ASCII 临时目录再移动，避免中文路径报错。
- **FFmpeg**：优先使用手动指定的路径、程序同级目录、内置缓存和系统 `PATH`；未安装时可在设置里直接下载。

## 快捷键

| 快捷键 | 作用 |
| --- | --- |
| `Ctrl + O` | 打开 TIF 文件夹 / AVI 文件 |
| `Ctrl + Enter` | 开始转换当前队列 |
| `Ctrl + ,` | 打开设置 |
| `Space` | 播放 / 暂停预览 |
| `←` / `→` | 逐帧切换 |
| `Esc` | 取消转换 / 关闭弹窗 |

## 编码与模式

**AVI 编码**

| 编码 | 说明 |
| --- | --- |
| `AUTO` | 默认，按 `MJPG → DIVX → IYUV → XVID` 顺序回退 |
| `MJPG` | 内置纯 Rust，无需 FFmpeg |
| `IYUV` | 内置纯 Rust，无压缩，要求宽高为偶数 |
| `DIVX` / `XVID` | 依赖 FFmpeg |

**MP4 模式**

| 模式 | 参数 | 说明 |
| --- | --- | --- |
| 视觉无损（推荐） | `libx264` CRF 17 (`yuv420p`) | 肉眼几乎无损，PPT / 微信 / 浏览器兼容 |
| 数学无损（存档） | `libx264` CRF 0 | 100% 无损，建议 VLC / PotPlayer 播放 |
| 极速封装（不重编码） | `-c copy` | 秒级换容器，仅限 H.264 / DIVX / XVID |

## 构建与测试

需要 Rust（`cargo`）、Node.js 和 `pnpm`。

```bash
pnpm install        # 安装前端依赖
pnpm tauri dev      # 开发调试
pnpm tauri build    # 打包桌面端发布版
pnpm build          # 仅类型检查并构建前端
cargo test          # 运行核心单元测试
cargo test --manifest-path src-tauri/Cargo.toml   # 运行 Tauri 端测试
cargo run -- --self-test target/selftest_report.json  # 中文路径与混合格式自检
```

## 目录结构

```text
frontend/     # React + TypeScript + Tailwind 界面
src-tauri/    # Tauri v2 桌面壳、IPC 命令与 FFmpeg 下载
src/          # Rust 核心转换引擎、AVI 读写与自检 CLI
tests/        # 核心单元测试
```

## 本地数据

- **配置文件**：Windows `%APPDATA%\TifToAviConverter\config.json`；其他平台 `~/.tif_to_avi_converter/config.json`
- **FFmpeg 缓存**：Windows `%LOCALAPPDATA%\TifToAviConverter\bin\ffmpeg.exe`；其他平台 `~/.tif_to_avi_converter/bin/ffmpeg`
