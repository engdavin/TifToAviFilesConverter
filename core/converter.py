"""Core TIF image sequence to AVI video conversion engine."""

from __future__ import annotations

from collections import Counter
from dataclasses import dataclass
import os
from pathlib import Path
import re
import shutil
import tempfile
import threading
from typing import Callable

import cv2
import imageio.v2 as imageio
import numpy as np
from PIL import Image

SUPPORTED_EXTENSIONS = (".tif", ".tiff")
DEFAULT_CODECS = ("MJPG", "DIVX", "IYUV", "XVID")

_SPECIFIC_T_PREFIX_RE = re.compile(r"^(.*_T)\d+\.tiff?$", re.IGNORECASE)
_GENERIC_PREFIX_RE = re.compile(r"^(.*?)(\d+)\.tiff?$", re.IGNORECASE)

ProgressCallback = Callable[[int, int, str], None]
LogCallback = Callable[[str, str], None]


class ConversionCancelledError(Exception):
    """Raised when a running conversion is cancelled by the user."""


@dataclass(frozen=True)
class FrameItem:
    """Single matched TIF frame metadata."""

    filename: str
    index: int
    filepath: str


@dataclass(frozen=True)
class ScanResult:
    """Summary of scanning a TIF sequence folder."""

    input_folder: str
    prefix: str
    detected_prefixes: list[tuple[str, int]]
    frames: list[FrameItem]
    start_index: int | None
    end_index: int | None
    missing_indices_count: int
    width: int
    height: int


@dataclass(frozen=True)
class ConversionOptions:
    """Parameters controlling a single TIF-to-AVI conversion job."""

    input_folder: str
    output_video: str
    prefix: str = ""
    fps: float = 30.0
    codec: str = "AUTO"
    resize_to_first: bool = True
    verify_output: bool = True


@dataclass(frozen=True)
class ConversionResult:
    """Outcome and metrics of a completed conversion job."""

    output_video: str
    codec_used: str
    total_matched: int
    added_frames: int
    skipped_frames: int
    width: int
    height: int
    fps: float
    duration_seconds: float
    file_size_bytes: int
    verified: bool
    verified_frame_count: int | None


@dataclass(frozen=True)
class BatchFolderInfo:
    """Discovered subfolder metadata for batch conversion."""

    folder_name: str
    folder_path: str
    prefix: str
    file_count: int
    output_path: str


def _emit_log(log_cb: LogCallback | None, level: str, message: str) -> None:
    if log_cb is not None:
        log_cb(level, message)


def _natural_sort_key(text: str) -> list[tuple[int, int | str]]:
    parts = re.split(r"(\d+)", text)
    key: list[tuple[int, int | str]] = []
    for part in parts:
        if not part:
            continue
        if part.isdigit():
            key.append((0, int(part)))
        else:
            key.append((1, part.lower()))
    return key


def suggest_output_path(input_folder: str) -> str:
    """Suggest default AVI output path matching original script convention."""
    clean = os.path.normpath(os.path.abspath(input_folder))
    parent = os.path.dirname(clean)
    folder_name = os.path.basename(clean)
    if not folder_name or parent == clean:
        return os.path.join(clean, "output_video.avi")
    return os.path.join(parent, f"{folder_name}_output_video.avi")


def detect_prefixes(tif_files: list[str]) -> list[tuple[str, int]]:
    """Detect common filename prefixes sorted by frequency descending."""
    specific_counts: Counter[str] = Counter()
    generic_counts: Counter[str] = Counter()

    for name in tif_files:
        m_spec = _SPECIFIC_T_PREFIX_RE.match(name)
        if m_spec:
            specific_counts[m_spec.group(1)] += 1
            continue
        m_gen = _GENERIC_PREFIX_RE.match(name)
        if m_gen and m_gen.group(1):
            generic_counts[m_gen.group(1)] += 1

    if specific_counts:
        combined = specific_counts + generic_counts
        return sorted(combined.items(), key=lambda kv: (-kv[1], kv[0]))

    return sorted(generic_counts.items(), key=lambda kv: (-kv[1], kv[0]))


def extract_number(filename: str, prefix: str) -> int | None:
    """Extract numeric frame index from filename given an optional prefix."""
    if prefix:
        if not filename.startswith(prefix):
            return None
        match = re.search(r"\d+", filename[len(prefix) :])
        return int(match.group()) if match else None

    stem = os.path.splitext(filename)[0]
    matches = re.findall(r"\d+", stem)
    return int(matches[-1]) if matches else None


def normalize_to_uint8(arr: np.ndarray) -> np.ndarray:
    """Convert numeric image arrays (uint8/uint16/float/etc.) deterministically to uint8."""
    if arr.dtype == np.uint8:
        return arr
    if arr.dtype == bool:
        return arr.astype(np.uint8) * 255
    if arr.dtype == np.uint16:
        max_val = int(arr.max()) if arr.size else 0
        if max_val <= 255:
            return arr.astype(np.uint8)
        return (arr >> 8).astype(np.uint8)
    if np.issubdtype(arr.dtype, np.integer):
        if arr.size == 0:
            return arr.astype(np.uint8)
        min_val = int(arr.min())
        max_val = int(arr.max())
        if 0 <= min_val and max_val <= 255:
            return arr.astype(np.uint8)
        if 0 <= min_val and max_val <= 65535:
            return (arr >> 8).astype(np.uint8)
        return np.clip(arr, 0, 255).astype(np.uint8)
    if np.issubdtype(arr.dtype, np.floating):
        if arr.size == 0:
            return arr.astype(np.uint8)
        finite = np.nan_to_num(arr, nan=0.0, posinf=255.0, neginf=0.0)
        min_val = float(finite.min())
        max_val = float(finite.max())
        if 0.0 <= min_val and max_val <= 1.0:
            return np.clip(np.round(finite * 255.0), 0, 255).astype(np.uint8)
        return np.clip(np.round(finite), 0, 255).astype(np.uint8)
    return np.clip(arr, 0, 255).astype(np.uint8)


def array_to_bgr(arr: np.ndarray) -> np.ndarray:
    """Convert a 2D/3D image array (Gray/RGB/RGBA) to contiguous uint8 BGR."""
    arr = np.asarray(arr)
    if arr.ndim == 3 and arr.shape[2] > 4:
        arr = arr[:, :, :3]
    elif arr.ndim > 3:
        arr = np.squeeze(arr)
        if arr.ndim > 3:
            arr = arr[0]

    u8 = normalize_to_uint8(arr)

    if u8.ndim == 2:
        bgr = cv2.cvtColor(u8, cv2.COLOR_GRAY2BGR)
    elif u8.ndim == 3 and u8.shape[2] == 1:
        bgr = cv2.cvtColor(u8[:, :, 0], cv2.COLOR_GRAY2BGR)
    elif u8.ndim == 3 and u8.shape[2] == 3:
        bgr = cv2.cvtColor(u8, cv2.COLOR_RGB2BGR)
    elif u8.ndim == 3 and u8.shape[2] == 4:
        bgr = cv2.cvtColor(u8, cv2.COLOR_RGBA2BGR)
    else:
        raise ValueError(f"不支持的图像通道或维度: shape={arr.shape}")

    return np.ascontiguousarray(bgr)


def _load_pil_image(filepath: str) -> Image.Image:
    """Open image via PIL and normalize uncommon modes such as P/LA/CMYK/1."""
    img_pil = Image.open(filepath)
    if img_pil.mode == "P":
        converted = img_pil.convert("RGBA" if "transparency" in img_pil.info else "RGB")
        img_pil.close()
        return converted
    if img_pil.mode == "LA":
        converted = img_pil.convert("RGBA")
        img_pil.close()
        return converted
    if img_pil.mode in {"1", "CMYK", "YCbCr"}:
        converted = img_pil.convert("RGB")
        img_pil.close()
        return converted
    return img_pil


def read_image_bgr(filepath: str, log_cb: LogCallback | None = None) -> np.ndarray:
    """Read an image via PIL with imageio fallback and return uint8 BGR."""
    filename = os.path.basename(filepath)
    try:
        with _load_pil_image(filepath) as img_pil:
            arr = np.array(img_pil)
        return array_to_bgr(arr)
    except Exception as pil_err:
        _emit_log(
            log_cb,
            "WARN",
            f"PIL无法读取 {filename}，尝试使用imageio: {pil_err}",
        )
        arr = np.asarray(imageio.imread(filepath))
        return array_to_bgr(arr)


def read_image_size(filepath: str) -> tuple[int, int]:
    """Read (width, height) of an image via PIL with imageio fallback."""
    try:
        with Image.open(filepath) as img:
            width, height = img.size
            if width <= 0 or height <= 0:
                raise ValueError(f"非法图像尺寸: {width}x{height}")
            return int(width), int(height)
    except Exception:
        arr = np.asarray(imageio.imread(filepath))
        if arr.ndim < 2:
            raise ValueError(f"无法解析图像尺寸: {filepath}")
        height, width = int(arr.shape[0]), int(arr.shape[1])
        return width, height


def read_preview_pil(
    filepath: str, max_size: tuple[int, int] = (320, 220)
) -> Image.Image:
    """Read a frame and convert it into an RGB PIL thumbnail suitable for GUI preview."""
    bgr = read_image_bgr(filepath)
    rgb = cv2.cvtColor(bgr, cv2.COLOR_BGR2RGB)
    img = Image.fromarray(rgb)
    resampling = getattr(getattr(Image, "Resampling", Image), "LANCZOS", Image.LANCZOS)
    img.thumbnail(max_size, resampling)
    return img


def scan_tif_folder(input_folder: str, prefix: str | None = None) -> ScanResult:
    """Scan folder for TIF/TIFF files, detect prefixes, sort frames, and read dimensions."""
    folder = os.path.abspath(input_folder)
    if not os.path.isdir(folder):
        raise FileNotFoundError(f"输入文件夹不存在: {folder}")

    entries = os.listdir(folder)
    tif_files = [
        f
        for f in entries
        if f.lower().endswith(SUPPORTED_EXTENSIONS)
        and os.path.isfile(os.path.join(folder, f))
    ]
    if not tif_files:
        raise FileNotFoundError(f"文件夹中未找到 .tif/.tiff 图像文件: {folder}")

    detected_prefixes = detect_prefixes(tif_files)

    if prefix is None:
        effective_prefix = detected_prefixes[0][0] if detected_prefixes else ""
    else:
        effective_prefix = prefix

    if effective_prefix:
        matched_files = [f for f in tif_files if f.startswith(effective_prefix)]
        if not matched_files:
            raise FileNotFoundError(f"未找到匹配前缀 '{effective_prefix}' 的 .tif 文件")

        frames: list[FrameItem] = []
        for fname in matched_files:
            idx = extract_number(fname, effective_prefix)
            if idx is not None:
                frames.append(
                    FrameItem(
                        filename=fname,
                        index=idx,
                        filepath=os.path.join(folder, fname),
                    )
                )
        if not frames:
            raise ValueError(
                f"无法从匹配前缀 '{effective_prefix}' 的文件名中提取数字索引号"
            )
        frames.sort(key=lambda item: (item.index, item.filename))
        indices = [item.index for item in frames]
        start_index = indices[0]
        end_index = indices[-1]
        missing_count = max(0, (end_index - start_index + 1) - len(set(indices)))
    else:
        indexed_pairs: list[tuple[int | None, str]] = [
            (extract_number(fname, ""), fname) for fname in tif_files
        ]
        if all(idx is not None for idx, _ in indexed_pairs):
            frames = [
                FrameItem(
                    filename=fname,
                    index=int(idx),  # type: ignore[arg-type]
                    filepath=os.path.join(folder, fname),
                )
                for idx, fname in indexed_pairs
            ]
            frames.sort(key=lambda item: (item.index, item.filename))
            indices = [item.index for item in frames]
            start_index = indices[0]
            end_index = indices[-1]
            missing_count = max(0, (end_index - start_index + 1) - len(set(indices)))
        else:
            sorted_names = sorted(tif_files, key=_natural_sort_key)
            frames = [
                FrameItem(
                    filename=fname,
                    index=pos + 1,
                    filepath=os.path.join(folder, fname),
                )
                for pos, fname in enumerate(sorted_names)
            ]
            start_index = 1
            end_index = len(frames)
            missing_count = 0

    width, height = read_image_size(frames[0].filepath)
    return ScanResult(
        input_folder=folder,
        prefix=effective_prefix,
        detected_prefixes=detected_prefixes,
        frames=frames,
        start_index=start_index,
        end_index=end_index,
        missing_indices_count=missing_count,
        width=width,
        height=height,
    )


def open_video_writer(
    output_path: str,
    fps: float,
    size: tuple[int, int],
    codec: str = "AUTO",
    log_cb: LogCallback | None = None,
) -> tuple[cv2.VideoWriter, str]:
    """Open an OpenCV VideoWriter trying AUTO fallback order or a specific codec."""
    requested = codec.strip().upper() if codec else "AUTO"
    candidates = DEFAULT_CODECS if requested == "AUTO" else (requested,)

    for candidate in candidates:
        try:
            fourcc = cv2.VideoWriter_fourcc(*candidate)
            writer = cv2.VideoWriter(output_path, fourcc, float(fps), size)
            if writer is not None and writer.isOpened():
                _emit_log(log_cb, "INFO", f"使用编码器: {candidate}")
                return writer, candidate
            if writer is not None:
                writer.release()
            _emit_log(log_cb, "WARN", f"编码器 {candidate} 不可用，尝试下一个")
        except Exception as exc:
            _emit_log(log_cb, "WARN", f"编码器 {candidate} 初始化异常: {exc}")

    raise RuntimeError(f"没有可用的视频编码器（尝试列表: {', '.join(candidates)}）")


def verify_video_file(
    video_path: str,
    expected_frames: int,
    expected_size: tuple[int, int],
) -> tuple[bool, int | None, str]:
    """Verify AVI readability, frame count, and resolution using cv2.VideoCapture."""
    if not os.path.exists(video_path) or os.path.getsize(video_path) <= 0:
        return False, None, "输出视频文件不存在或为空"

    cap = cv2.VideoCapture(video_path)
    if not cap.isOpened():
        return False, None, "OpenCV无法打开生成的视频文件"

    try:
        frame_count = int(cap.get(cv2.CAP_PROP_FRAME_COUNT))
        width = int(cap.get(cv2.CAP_PROP_FRAME_WIDTH))
        height = int(cap.get(cv2.CAP_PROP_FRAME_HEIGHT))
    finally:
        cap.release()

    if frame_count != expected_frames:
        return (
            False,
            frame_count,
            f"视频帧数不一致: 期望 {expected_frames}，实际 {frame_count}",
        )
    if (width, height) != expected_size:
        return (
            False,
            frame_count,
            f"视频分辨率不一致: 期望 {expected_size[0]}x{expected_size[1]}，实际 {width}x{height}",
        )

    return True, frame_count, f"视频校验通过（帧数: {frame_count}, 分辨率: {width}x{height}）"


def convert_tif_to_avi(
    options: ConversionOptions,
    progress_cb: ProgressCallback | None = None,
    log_cb: LogCallback | None = None,
    cancel_event: threading.Event | None = None,
) -> ConversionResult:
    """Convert a sequence of TIF images into an AVI video safely (ASCII-safe temp path)."""
    if options.fps <= 0:
        raise ValueError("帧率 FPS 必须大于 0")

    output_video = os.path.abspath(options.output_video.strip())
    if not output_video:
        raise ValueError("输出视频路径不能为空")
    if not output_video.lower().endswith(".avi"):
        output_video = f"{output_video}.avi"

    if cancel_event is not None and cancel_event.is_set():
        raise ConversionCancelledError("转换已取消")

    _emit_log(log_cb, "INFO", f"扫描文件夹: {options.input_folder}")
    scan = scan_tif_folder(options.input_folder, prefix=options.prefix)
    total_files = len(scan.frames)
    _emit_log(
        log_cb,
        "INFO",
        f"找到 {total_files} 个图像文件 | 前缀: '{scan.prefix or '全部'}' | "
        f"索引: {scan.start_index}..{scan.end_index} | 尺寸: {scan.width}x{scan.height}",
    )
    if scan.missing_indices_count > 0:
        _emit_log(
            log_cb,
            "WARN",
            f"检测到索引存在 {scan.missing_indices_count} 个跳号（将按现有帧顺序连续编码）",
        )

    output_parent = os.path.dirname(output_video)
    if output_parent:
        os.makedirs(output_parent, exist_ok=True)

    temp_dir = tempfile.mkdtemp(prefix="tif2avi_")
    temp_video = os.path.join(temp_dir, "output.avi")

    added_frames = 0
    skipped_frames = 0
    codec_used = ""

    try:
        writer, codec_used = open_video_writer(
            temp_video,
            fps=options.fps,
            size=(scan.width, scan.height),
            codec=options.codec,
            log_cb=log_cb,
        )
        try:
            for idx, item in enumerate(scan.frames, start=1):
                if cancel_event is not None and cancel_event.is_set():
                    raise ConversionCancelledError("用户在编码过程中取消了转换")

                if not os.path.exists(item.filepath):
                    skipped_frames += 1
                    _emit_log(log_cb, "WARN", f"文件缺失 {item.filename}，跳过")
                    if progress_cb is not None:
                        progress_cb(idx, total_files, item.filename)
                    continue

                try:
                    img = read_image_bgr(item.filepath, log_cb=log_cb)
                except Exception as exc:
                    skipped_frames += 1
                    _emit_log(log_cb, "ERROR", f"无法读取 {item.filename}，跳过: {exc}")
                    if progress_cb is not None:
                        progress_cb(idx, total_files, item.filename)
                    continue

                if img.shape[1] != scan.width or img.shape[0] != scan.height:
                    if options.resize_to_first:
                        img = cv2.resize(img, (scan.width, scan.height))
                        _emit_log(log_cb, "INFO", f"调整尺寸至 {scan.width}x{scan.height}: {item.filename}")
                    else:
                        skipped_frames += 1
                        _emit_log(
                            log_cb,
                            "WARN",
                            f"尺寸不匹配 {item.filename} ({img.shape[1]}x{img.shape[0]} != {scan.width}x{scan.height})，已跳过",
                        )
                        if progress_cb is not None:
                            progress_cb(idx, total_files, item.filename)
                        continue

                writer.write(img)
                added_frames += 1
                if progress_cb is not None:
                    progress_cb(idx, total_files, item.filename)
        finally:
            writer.release()

        if added_frames == 0:
            raise RuntimeError("没有成功写入任何视频帧，转换失败")

        if cancel_event is not None and cancel_event.is_set():
            raise ConversionCancelledError("用户取消了转换")

        verified = True
        verified_frame_count: int | None = None
        if options.verify_output:
            ok, count, msg = verify_video_file(
                temp_video,
                expected_frames=added_frames,
                expected_size=(scan.width, scan.height),
            )
            verified = ok
            verified_frame_count = count
            _emit_log(log_cb, "SUCCESS" if ok else "WARN", msg)
            if not ok:
                raise RuntimeError(f"视频校验失败: {msg}")

        if os.path.exists(output_video):
            os.remove(output_video)
        shutil.move(temp_video, output_video)

        file_size = os.path.getsize(output_video)
        duration = added_frames / float(options.fps)
        _emit_log(
            log_cb,
            "SUCCESS",
            f"视频生成完成: {output_video} | 总帧数: {added_frames} | 时长: {duration:.2f}s | "
            f"大小: {file_size / (1024 * 1024):.2f} MB",
        )

        return ConversionResult(
            output_video=output_video,
            codec_used=codec_used,
            total_matched=total_files,
            added_frames=added_frames,
            skipped_frames=skipped_frames,
            width=scan.width,
            height=scan.height,
            fps=float(options.fps),
            duration_seconds=duration,
            file_size_bytes=file_size,
            verified=verified,
            verified_frame_count=verified_frame_count,
        )
    finally:
        shutil.rmtree(temp_dir, ignore_errors=True)


def scan_batch_root(
    root_folder: str, output_dir: str | None = None
) -> list[BatchFolderInfo]:
    """Scan immediate subdirectories under root_folder for batch conversion."""
    root = os.path.abspath(root_folder)
    if not os.path.isdir(root):
        raise FileNotFoundError(f"批量根目录不存在: {root}")

    target_out_dir = os.path.abspath(output_dir) if output_dir and output_dir.strip() else root
    subdirs = sorted(
        d
        for d in os.listdir(root)
        if os.path.isdir(os.path.join(root, d))
    )

    results: list[BatchFolderInfo] = []
    for folder_name in subdirs:
        folder_path = os.path.join(root, folder_name)
        tif_files = [
            f
            for f in os.listdir(folder_path)
            if f.lower().endswith(SUPPORTED_EXTENSIONS)
            and os.path.isfile(os.path.join(folder_path, f))
        ]
        if not tif_files:
            continue

        prefixes = detect_prefixes(tif_files)
        prefix = prefixes[0][0] if prefixes else ""
        if prefix:
            matched_count = sum(1 for f in tif_files if f.startswith(prefix))
        else:
            matched_count = len(tif_files)

        out_path = str(Path(target_out_dir) / f"{folder_name}_output_video.avi")
        results.append(
            BatchFolderInfo(
                folder_name=folder_name,
                folder_path=folder_path,
                prefix=prefix,
                file_count=matched_count,
                output_path=out_path,
            )
        )

    return results
