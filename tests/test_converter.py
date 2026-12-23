"""Unit tests for TIF to AVI Converter core logic and configuration."""

from __future__ import annotations

import os
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

import numpy as np
from PIL import Image

APP_DIR = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
if APP_DIR not in sys.path:
    sys.path.insert(0, APP_DIR)

from core.config import AppConfig, load_config, save_config
from core.converter import (
    ConversionCancelledError,
    ConversionOptions,
    convert_tif_to_avi,
    detect_prefixes,
    extract_number,
    scan_batch_root,
    scan_tif_folder,
    suggest_output_path,
)


class TestConverterCore(unittest.TestCase):
    def setUp(self) -> None:
        self.temp_dir = tempfile.TemporaryDirectory(prefix="tif2avi_test_")
        self.root = Path(self.temp_dir.name)

    def tearDown(self) -> None:
        self.temp_dir.cleanup()

    def test_natural_numeric_sort_and_prefix_detection(self) -> None:
        seq_dir = self.root / "X10"
        seq_dir.mkdir()
        indices = [1, 2, 10, 11, 3]
        for idx in indices:
            arr = np.full((32, 48, 3), idx * 15, dtype=np.uint8)
            Image.fromarray(arr, mode="RGB").save(seq_dir / f"录像_03_T{idx}.tif")
        # Add an unrelated tif that should be ignored when prefix is auto-detected
        Image.fromarray(np.zeros((32, 48, 3), dtype=np.uint8), mode="RGB").save(
            seq_dir / "other_image.tif"
        )

        prefixes = detect_prefixes([p.name for p in seq_dir.iterdir()])
        self.assertEqual(prefixes[0][0], "录像_03_T")
        self.assertEqual(prefixes[0][1], 5)

        scan = scan_tif_folder(str(seq_dir))
        self.assertEqual(scan.prefix, "录像_03_T")
        self.assertEqual([f.index for f in scan.frames], [1, 2, 3, 10, 11])
        self.assertEqual(scan.start_index, 1)
        self.assertEqual(scan.end_index, 11)
        self.assertEqual(scan.missing_indices_count, 6)
        self.assertEqual((scan.width, scan.height), (48, 32))
        self.assertEqual(extract_number("录像_03_T10.tif", "录像_03_T"), 10)
        self.assertEqual(
            suggest_output_path(str(seq_dir)),
            str(self.root / "X10_output_video.avi"),
        )

    def test_empty_prefix_all_tif_files(self) -> None:
        seq_dir = self.root / "all_tifs"
        seq_dir.mkdir()
        for idx in [2, 1, 10]:
            arr = np.full((24, 32, 3), idx * 20, dtype=np.uint8)
            Image.fromarray(arr, mode="RGB").save(seq_dir / f"frame_{idx}.tif")

        scan = scan_tif_folder(str(seq_dir), prefix="")
        self.assertEqual(scan.prefix, "")
        self.assertEqual([f.index for f in scan.frames], [1, 2, 10])

        out_avi = self.root / "all_out.avi"
        res = convert_tif_to_avi(
            ConversionOptions(
                input_folder=str(seq_dir),
                output_video=str(out_avi),
                prefix="",
                fps=20.0,
            )
        )
        self.assertTrue(res.verified)
        self.assertEqual(res.added_frames, 3)
        self.assertTrue(out_avi.is_file())

    def test_mixed_formats_resize_and_corrupted_skip(self) -> None:
        seq_dir = self.root / "mixed"
        seq_dir.mkdir()
        # 1: RGB
        Image.fromarray(np.full((40, 60, 3), 200, dtype=np.uint8), mode="RGB").save(
            seq_dir / "img_T1.tif"
        )
        # 2: Grayscale L
        Image.fromarray(np.full((40, 60), 120, dtype=np.uint8), mode="L").save(
            seq_dir / "img_T2.tif"
        )
        # 3: RGBA
        Image.fromarray(np.full((40, 60, 4), 180, dtype=np.uint8), mode="RGBA").save(
            seq_dir / "img_T3.tif"
        )
        # 4: 16-bit grayscale with different dimensions
        Image.fromarray(np.full((20, 30), 30000, dtype=np.uint16), mode="I;16").save(
            seq_dir / "img_T4.tif"
        )
        # 5: Corrupted file
        (seq_dir / "img_T5.tif").write_bytes(b"not_a_valid_tiff_file")

        out_avi = self.root / "mixed.avi"
        logs: list[tuple[str, str]] = []
        res = convert_tif_to_avi(
            ConversionOptions(
                input_folder=str(seq_dir),
                output_video=str(out_avi),
                prefix="img_T",
                fps=15.0,
                resize_to_first=True,
                verify_output=True,
            ),
            log_cb=lambda lvl, msg: logs.append((lvl, msg)),
        )
        self.assertEqual(res.total_matched, 5)
        self.assertEqual(res.added_frames, 4)
        self.assertEqual(res.skipped_frames, 1)
        self.assertEqual((res.width, res.height), (60, 40))
        self.assertTrue(res.verified)
        self.assertEqual(res.verified_frame_count, 4)
        self.assertTrue(any(lvl == "ERROR" and "img_T5.tif" in msg for lvl, msg in logs))

    def test_imageio_fallback_when_pil_fails(self) -> None:
        seq_dir = self.root / "fallback"
        seq_dir.mkdir()
        for idx in range(1, 4):
            Image.fromarray(np.full((30, 40, 3), idx * 40, dtype=np.uint8), mode="RGB").save(
                seq_dir / f"seq_T{idx}.tif"
            )

        out_avi = self.root / "fallback.avi"
        logs: list[tuple[str, str]] = []
        with patch("core.converter._load_pil_image", side_effect=OSError("forced PIL error")):
            res = convert_tif_to_avi(
                ConversionOptions(
                    input_folder=str(seq_dir),
                    output_video=str(out_avi),
                    prefix="seq_T",
                    fps=30.0,
                ),
                log_cb=lambda lvl, msg: logs.append((lvl, msg)),
            )

        self.assertTrue(res.verified)
        self.assertEqual(res.added_frames, 3)
        self.assertTrue(any("imageio" in msg for _lvl, msg in logs))

    def test_chinese_paths_support(self) -> None:
        seq_dir = self.root / "中文输入目录"
        seq_dir.mkdir()
        for idx in range(1, 5):
            Image.fromarray(np.full((32, 32, 3), idx * 30, dtype=np.uint8), mode="RGB").save(
                seq_dir / f"录像_03_T{idx}.tif"
            )

        out_avi = self.root / "中文输出文件夹" / "中文输出视频.avi"
        res = convert_tif_to_avi(
            ConversionOptions(
                input_folder=str(seq_dir),
                output_video=str(out_avi),
                prefix="录像_03_T",
                fps=25.0,
                verify_output=True,
            )
        )
        self.assertTrue(out_avi.is_file())
        self.assertTrue(res.verified)
        self.assertEqual(res.added_frames, 4)

    def test_cancel_conversion_leaves_no_partial_output(self) -> None:
        seq_dir = self.root / "cancel_seq"
        seq_dir.mkdir()
        for idx in range(1, 11):
            Image.fromarray(np.full((32, 32, 3), idx * 20, dtype=np.uint8), mode="RGB").save(
                seq_dir / f"T{idx}.tif"
            )

        out_avi = self.root / "cancelled.avi"
        cancel_event = threading.Event()

        def on_progress(current: int, _total: int, _name: str) -> None:
            if current >= 2:
                cancel_event.set()

        with self.assertRaises(ConversionCancelledError):
            convert_tif_to_avi(
                ConversionOptions(
                    input_folder=str(seq_dir),
                    output_video=str(out_avi),
                    prefix="T",
                    fps=30.0,
                ),
                progress_cb=on_progress,
                cancel_event=cancel_event,
            )

        self.assertFalse(out_avi.exists())

    def test_batch_root_scan_and_config_roundtrip(self) -> None:
        batch_root = self.root / "batch"
        (batch_root / "sample_A").mkdir(parents=True)
        (batch_root / "sample_B").mkdir(parents=True)
        (batch_root / "empty_dir").mkdir(parents=True)

        for idx in range(1, 4):
            Image.fromarray(np.zeros((16, 16, 3), dtype=np.uint8), mode="RGB").save(
                batch_root / "sample_A" / f"rec_T{idx}.tif"
            )
        for idx in range(1, 3):
            Image.fromarray(np.zeros((16, 16, 3), dtype=np.uint8), mode="RGB").save(
                batch_root / "sample_B" / f"clip_T{idx}.tif"
            )

        items = scan_batch_root(str(batch_root))
        self.assertEqual([i.folder_name for i in items], ["sample_A", "sample_B"])
        self.assertEqual([i.prefix for i in items], ["rec_T", "clip_T"])
        self.assertEqual([i.file_count for i in items], [3, 2])

        cfg_path = self.root / "cfg.json"
        cfg = AppConfig(
            input_folder=str(batch_root / "sample_A"),
            output_folder=str(self.root),
            fps=24.0,
            codec="MJPG",
            resize_to_first=False,
            verify_output=True,
        )
        self.assertTrue(save_config(cfg, cfg_path))
        loaded = load_config(cfg_path)
        self.assertEqual(loaded, cfg)


if __name__ == "__main__":
    unittest.main()
