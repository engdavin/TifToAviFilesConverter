"""Configuration persistence for TIF to AVI Converter."""

from __future__ import annotations

from dataclasses import asdict, dataclass
import json
import os
from pathlib import Path
from typing import Any


@dataclass
class AppConfig:
    """Persisted user preferences and recent folder paths."""

    input_folder: str = ""
    output_folder: str = ""
    batch_root: str = ""
    batch_output_dir: str = ""
    fps: float = 30.0
    codec: str = "AUTO"
    resize_to_first: bool = True
    verify_output: bool = True


def get_config_path() -> Path:
    """Return the platform-appropriate configuration file path."""
    appdata = os.environ.get("APPDATA", "").strip()
    if appdata:
        base_dir = Path(appdata) / "TifToAviConverter"
    else:
        base_dir = Path.home() / ".tif_to_avi_converter"
    return base_dir / "config.json"


def _coerce_bool(value: Any, default: bool) -> bool:
    if isinstance(value, bool):
        return value
    if isinstance(value, str):
        lowered = value.strip().lower()
        if lowered in {"1", "true", "yes", "on"}:
            return True
        if lowered in {"0", "false", "no", "off"}:
            return False
    return default


def _coerce_fps(value: Any, default: float = 30.0) -> float:
    try:
        fps = float(value)
        return fps if fps > 0 else default
    except (TypeError, ValueError):
        return default


def load_config(config_path: Path | None = None) -> AppConfig:
    """Load persisted configuration, falling back to defaults on errors."""
    path = config_path or get_config_path()
    if not path.is_file():
        return AppConfig()

    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(raw, dict):
            return AppConfig()
    except (OSError, ValueError):
        return AppConfig()

    defaults = AppConfig()
    codec = str(raw.get("codec", defaults.codec)).strip().upper()
    if codec not in {"AUTO", "MJPG", "DIVX", "IYUV", "XVID"}:
        codec = defaults.codec

    return AppConfig(
        input_folder=str(raw.get("input_folder", defaults.input_folder) or ""),
        output_folder=str(raw.get("output_folder", defaults.output_folder) or ""),
        batch_root=str(raw.get("batch_root", defaults.batch_root) or ""),
        batch_output_dir=str(raw.get("batch_output_dir", defaults.batch_output_dir) or ""),
        fps=_coerce_fps(raw.get("fps"), defaults.fps),
        codec=codec,
        resize_to_first=_coerce_bool(raw.get("resize_to_first"), defaults.resize_to_first),
        verify_output=_coerce_bool(raw.get("verify_output"), defaults.verify_output),
    )


def save_config(config: AppConfig, config_path: Path | None = None) -> bool:
    """Persist configuration to JSON, returning False if writing fails."""
    path = config_path or get_config_path()
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(
            json.dumps(asdict(config), ensure_ascii=False, indent=2),
            encoding="utf-8",
        )
        return True
    except OSError:
        return False
