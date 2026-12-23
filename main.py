"""Application entry point for TIF to AVI Converter."""

from __future__ import annotations

import argparse
import ctypes
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile
import tkinter as tk
from unittest.mock import patch

import numpy as np
from PIL import Image

from core.converter import ConversionOptions, convert_tif_to_avi
from ui.app import TifToAviApp


def enable_windows_dpi_awareness() -> None:
    """Enable crisp rendering on high-DPI Windows displays."""
    if sys.platform != "win32":
        return
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(1)
        return
    except Exception:
        pass
    try:
        ctypes.windll.user32.SetProcessDPIAware()
    except Exception:
        pass


def run_self_test(report_path: str) -> int:
    """Run an automated end-to-end verification including GUI init and Chinese path conversion."""
    temp_root = tempfile.mkdtemp(prefix="tif2avi_selftest_")
    report: dict[str, object] = {
        "status": "error",
        "gui_initialized": False,
        "verified": False,
        "imageio_fallback_ok": False,
    }
    try:
        # 1. Verify GUI creation & teardown without displaying a window
        root = tk.Tk()
        root.withdraw()
        app = TifToAviApp(root=root)
        root.update_idletasks()
        title = root.title()
        root.destroy()
        report["gui_initialized"] = bool(app and title)

        # 2. Prepare Chinese-path input with mixed TIF formats (RGB, Gray, RGBA, 16-bit, resized)
        in_dir = Path(temp_root) / "中文测试序列"
        in_dir.mkdir(parents=True, exist_ok=True)
        out_avi = Path(temp_root) / "中文输出视频.avi"

        Image.fromarray(np.full((64, 80, 3), 200, dtype=np.uint8), mode="RGB").save(
            in_dir / "录像_03_T1.tif"
        )
        Image.fromarray(np.full((64, 80), 128, dtype=np.uint8), mode="L").save(
            in_dir / "录像_03_T2.tif"
        )
        Image.fromarray(np.full((64, 80, 4), 180, dtype=np.uint8), mode="RGBA").save(
            in_dir / "录像_03_T10.tif"
        )
        Image.fromarray(np.full((48, 60), 32000, dtype=np.uint16), mode="I;16").save(
            in_dir / "录像_03_T11.tif"
        )

        res = convert_tif_to_avi(
            ConversionOptions(
                input_folder=str(in_dir),
                output_video=str(out_avi),
                prefix="录像_03_T",
                fps=15.0,
                codec="AUTO",
                resize_to_first=True,
                verify_output=True,
            )
        )

        # 3. Verify imageio fallback when PIL fails
        fallback_out = Path(temp_root) / "fallback_test.avi"
        with patch("core.converter._load_pil_image", side_effect=OSError("mock pil error")):
            fb_res = convert_tif_to_avi(
                ConversionOptions(
                    input_folder=str(in_dir),
                    output_video=str(fallback_out),
                    prefix="录像_03_T",
                    fps=15.0,
                    codec="AUTO",
                    resize_to_first=True,
                    verify_output=True,
                )
            )

        report.update(
            {
                "status": "ok",
                "output_exists": os.path.isfile(res.output_video),
                "added_frames": res.added_frames,
                "codec_used": res.codec_used,
                "verified": bool(res.verified and res.added_frames == 4),
                "imageio_fallback_ok": bool(fb_res.verified and fb_res.added_frames == 4),
            }
        )
        Path(report_path).parent.mkdir(parents=True, exist_ok=True)
        Path(report_path).write_text(
            json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8"
        )
        return 0 if (report["gui_initialized"] and report["verified"] and report["imageio_fallback_ok"]) else 1
    except Exception as exc:
        report["error"] = str(exc)
        try:
            Path(report_path).parent.mkdir(parents=True, exist_ok=True)
            Path(report_path).write_text(
                json.dumps(report, ensure_ascii=False, indent=2), encoding="utf-8"
            )
        except OSError:
            pass
        return 1
    finally:
        shutil.rmtree(temp_root, ignore_errors=True)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="TIF to AVI Converter Windows GUI")
    parser.add_argument(
        "--self-test",
        metavar="REPORT_JSON",
        help="Run automated self-test and write JSON report to REPORT_JSON.",
    )
    args = parser.parse_args(argv)

    enable_windows_dpi_awareness()
    if args.self_test:
        return run_self_test(args.self_test)

    app = TifToAviApp()
    app.run()
    return 0


if __name__ == "__main__":
    sys.exit(main())
