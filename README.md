# TIF 图像序列转 AVI 视频软件 (Windows)

将 `fuck_tif-vonvert-avi_V2.py` 的核心业务逻辑整理为可视化 Windows 桌面软件，支持单文件夹与批量子文件夹转换，并提供独立可双击运行的 `.exe` 安装包产物。

## 主要功能

- **单文件夹转换**：
  - 自动扫描 `.tif` / `.tiff` 文件，自动识别常见序列前缀（如 `录像_03_T`），也支持切换为“全部 `.tif/.tiff` 文件（不限前缀）”。
  - 按文件名中的数字索引自然排序，自动统计索引范围、跳号数量、分辨率、预计时长并展示首帧缩略图。
  - 支持自定义帧率（FPS）与编码器（默认按 `MJPG → DIVX → IYUV → XVID` 自动回退，并校验 `VideoWriter.isOpened()`）。
  - 兼容灰度图、RGB、RGBA、调色板及 16 位科研 TIF 图像，支持尺寸不一致时自动缩放至首帧尺寸。
  - 完整支持含中文路径的输入与输出目录（通过 ASCII 安全临时目录编码后再原子移动）。
  - 可选生成后自动使用 OpenCV 校验输出视频的帧数与分辨率。
- **批量子文件夹转换**：
  - 选择根目录后自动扫描包含 `.tif/.tiff` 的直接子文件夹，支持勾选部分或全部目录批量生成 `<子文件夹名>_output_video.avi`。
- **界面与便捷性**：
  - 实时进度条、当前帧与预计剩余时间提示、可导出彩色日志、支持随时安全取消并清理临时文件。
  - 转换完成后可一键打开输出目录或直接调用系统默认播放器播放。
  - 自动记忆上次路径与参数配置（保存在 `%APPDATA%\TifToAviConverter\config.json`）。

## 运行方式

### 方式一：直接运行独立 EXE（推荐，无需配置 Python）

双击 `dist\TifToAviConverter.exe` 即可启动。

### 方式二：通过源码运行（使用 CV Conda 环境）

双击 `run_app.bat`，或在终端中运行：

```powershell
E:\anaconda\envs\CV\python.exe e:\normal\nmy\tif_to_avi_app\main.py
```

## 自行重新打包 EXE

```powershell
powershell -ExecutionPolicy Bypass -File e:\normal\nmy\tif_to_avi_app\build_exe.ps1
```

## 运行单元测试

```powershell
E:\anaconda\envs\CV\python.exe -m unittest discover -s e:\normal\nmy\tif_to_avi_app\tests -v
```
