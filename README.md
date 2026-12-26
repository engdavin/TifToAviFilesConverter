# TIF 图像序列转 AVI / MP4 工具

基于 **Rust 核心转换引擎 + Tauri v2（React + TypeScript + Tailwind CSS）** 构建的桌面应用，提供 **TIF → AVI**（含可选同步导出 MP4）与 **AVI → MP4** 双工作区。

## 核心功能

### 1. TIF 图像序列转 AVI
- **智能扫描与自然排序**：自动识别序列前缀（如 `录像_03_T`），支持切换「全部 `.tif/.tiff` 文件（不限前缀）」或手动指定前缀；按数字索引自然排序并统计缺帧/跳号位置。
- **批量目录支持**：可直接打开或拖入单个序列目录或含多个序列子目录的根目录，支持勾选、移除与「仅重试失败」。
- **广泛图像兼容**：
  - 原生高速解码灰度、RGB、RGBA、调色板及 16 位科研 TIFF（16 位按全局最大值归一化到 8 位）。
  - 对 `YCbCr`（含 `4:2:0` 色度抽样）等非标准色彩空间 TIFF 自动直读头尺寸，并在需要时无感回退至本地 FFmpeg 解码（Windows 静默无弹窗）。
- **流畅预览与时间轴**：支持滚轮缩放、拖拽、双击适应/100%、全屏灯箱查看；采用**帧就绪驱动步进 + 有界预读缓存**的播放引擎，按设定 FPS 平滑播放并标注跳号区间。
- **中文路径安全**：先写入 ASCII 安全临时目录，完成校验后再原子移动至目标路径。
- **同步导出 MP4**：生成 AVI 后可一键联动 FFmpeg 同步输出同名 `.mp4`。

### 2. AVI 无损转 MP4
- 支持单个或多个 `.avi` 文件及整个目录导入，自动解析编码、分辨率、帧数、帧率、音轨与文件体积。
- 自动评估源编码与 MP4 容器兼容性，并在输出完成后直接调用系统播放器播放或定位文件目录。

### 3. 内置 FFmpeg 一键自动下载
- Windows 端原生 WinHTTP 流式下载 + `flate2` 解压，无需随安装包捆绑大型二进制文件。
- 多镜像源自动回退（**npmmirror CDN → npmmirror → GitHub**，静态 GPL 构建 `~28.2 MB` `.gz`），提供实时进度、速率显示与随时取消。
- 下载完成后自动校验 `MZ` PE 魔数与 `ffmpeg -version` 输出，并原子写入本地缓存目录；探测顺序为：
  1. 用户在「设置」中指定的路径
  2. 主程序同目录下的 `ffmpeg.exe`
  3. 本地缓存目录
  4. 系统 `PATH`

### 4. 界面与交互
- **VS Code Light Modern / Dark Modern 双主题**，支持在活动栏左下角与设置中一键切换并持久化。
- **一体化无边框自定义标题栏**：包含应用 Logo、「文件 / 帮助」下拉菜单、当前转换模式标识、可拖动空白区、三栏布局切换按钮与 Windows 窗口控制按钮（支持双击最大化/还原与导出中关闭确认）。
- 底部状态栏与可拖动高度的输出日志抽屉，出错时自动展开，支持筛选、复制与导出日志文件。

## 键盘快捷方式

| 快捷键 | 功能 |
|---|---|
| `Ctrl + O` | 打开 TIF 文件夹 / AVI 文件 |
| `Ctrl + Enter` | 开始导出当前队列 |
| `Ctrl + ,` | 打开偏好设置 |
| `Space` | 播放 / 暂停帧序列预览 |
| `← / →` | 逐帧切换预览 |
| `Esc` | 取消导出 / 关闭弹窗 |

## 编码器与 MP4 模式说明

### AVI 编码器
| 编码器 | 实现方式 | 说明 |
|---|---|---|
| `AUTO` | 自动推荐 | 优先内置 `MJPG`，按 `MJPG → DIVX → IYUV → XVID` 回退 |
| `MJPG` | 内置纯 Rust | 无需外部依赖，兼容性好 |
| `IYUV` | 内置纯 Rust | 无压缩，要求图像宽高为偶数 |
| `DIVX` / `XVID` | 调用 FFmpeg | 需已就绪的 FFmpeg |

### MP4 转换模式
| 模式 | 编码参数 | 适用场景 |
|---|---|---|
| 视觉无损 · 高兼容（推荐） | `libx264` CRF 17 (`yuv420p`) | 肉眼几乎无损，PPT / 微信 / 浏览器通用 |
| 数学无损 · 科研存档 | `libx264` CRF 0 | 像素级 100% 数学无损存档，推荐 VLC / PotPlayer |
| 极速无损封装 | `-c copy` 零重编码 | 秒级换容器，仅推荐 H.264 / DIVX / XVID 源 |

## 开发、构建与测试

### 环境要求
- Rust toolchain（`cargo`）
- Node.js + `pnpm`

### 常用命令

```bash
# 安装前端依赖
pnpm install

# 启动 Tauri v2 开发调试
pnpm tauri dev

# 仅构建并类型检查前端
pnpm build

# 打包 Tauri v2 桌面端发布版本
pnpm tauri build

# 运行核心转换引擎单元测试
cargo test

# 运行 Tauri 端单元测试
cargo test --manifest-path src-tauri/Cargo.toml

# 运行核心引擎端到端自检（中文路径 + 混合 TIF 格式）
cargo run -- --self-test target/selftest_report.json
```

> 若网络访问 crates.io 受限且依赖已缓存，可为 `cargo` 命令附加 `--offline`。

## 项目结构

```text
├── frontend/                   # React + TypeScript + Tailwind CSS 前端
│   ├── App.tsx                 # 主工作台状态、播放引擎、拖放与事件监听
│   ├── api.ts                  # Tauri IPC 调用与预览 URL 缓存
│   ├── types.ts                # 共享类型与格式化工具
│   ├── index.css               # VS Code Light/Dark Modern 主题变量
│   ├── assets/                 # 应用 Logo 与主页单色剪影水印
│   └── components/             # 顶栏、活动栏、侧栏、预览区、检查器、底部栏与弹窗
├── public/favicon.png          # Web Favicon
├── src-tauri/                  # Tauri v2 桌面宿主
│   ├── tauri.conf.json         # 无边框窗口与打包配置
│   ├── capabilities/default.json
│   ├── icons/                  # 应用多尺寸 PNG / ICO 图标
│   └── src/
│       ├── main.rs             # Tauri 入口
│       ├── lib.rs              # IPC 命令与后台转换通道
│       └── ffmpeg_download.rs  # 原生 WinHTTP + Gzip 一键下载与校验
├── src/                        # 纯 Rust 核心库与自检 CLI
│   ├── lib.rs                  # 模块导出
│   ├── main.rs                 # --self-test 自检入口
│   ├── avi.rs                  # AVI 写入/解析与 FFmpeg 路径探测
│   ├── config.rs               # JSON 配置持久化
│   └── converter.rs            # TIF 扫描/解码（含 FFmpeg 回退）、AVI/MP4 转换与预览编码
└── tests/converter.rs          # 核心引擎单元测试
```

## 本地数据路径

- **配置文件**
  - Windows：`%APPDATA%\TifToAviConverter\config.json`
  - 其他平台：`~/.tif_to_avi_converter/config.json`
- **内置 FFmpeg 缓存**
  - Windows：`%LOCALAPPDATA%\TifToAviConverter\bin\ffmpeg.exe`
  - 其他平台：`~/.tif_to_avi_converter/bin/ffmpeg`
