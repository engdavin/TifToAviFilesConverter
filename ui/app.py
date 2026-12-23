"""Tkinter desktop GUI for TIF to AVI Converter."""

from __future__ import annotations

from datetime import datetime
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time
import tkinter as tk
from tkinter import filedialog, messagebox, ttk
from typing import Any

from PIL import ImageTk

from core.config import AppConfig, load_config, save_config
from core.converter import (
    BatchFolderInfo,
    ConversionCancelledError,
    ConversionOptions,
    ConversionResult,
    ScanResult,
    convert_tif_to_avi,
    read_preview_pil,
    scan_batch_root,
    scan_tif_folder,
    suggest_output_path,
)

ALL_PREFIX_LABEL = "全部 .tif/.tiff 文件（不限前缀）"
AUTO_CODEC_LABEL = "自动 (MJPG → DIVX → IYUV → XVID)"
CODEC_DISPLAY_MAP = {
    AUTO_CODEC_LABEL: "AUTO",
    "MJPG": "MJPG",
    "DIVX": "DIVX",
    "IYUV": "IYUV",
    "XVID": "XVID",
}
CODEC_REVERSE_MAP = {v: k for k, v in CODEC_DISPLAY_MAP.items()}


def get_resource_path(relative_path: str) -> str:
    """Resolve resource path for both source execution and PyInstaller bundle."""
    base = getattr(sys, "_MEIPASS", None)
    if base:
        return os.path.join(base, relative_path)
    app_root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
    return os.path.join(app_root, relative_path)


def _format_duration(seconds: float) -> str:
    seconds = max(0, int(round(seconds)))
    mins, secs = divmod(seconds, 60)
    hours, mins = divmod(mins, 60)
    if hours > 0:
        return f"{hours:02d}:{mins:02d}:{secs:02d}"
    return f"{mins:02d}:{secs:02d}"


def _open_in_explorer(target_path: str) -> None:
    """Open Windows Explorer selecting a file or opening a folder."""
    if not target_path:
        return
    norm = os.path.normpath(os.path.abspath(target_path))
    if os.path.isfile(norm):
        subprocess.Popen(["explorer", f"/select,{norm}"])
    elif os.path.isdir(norm):
        os.startfile(norm)
    else:
        parent = os.path.dirname(norm)
        if os.path.isdir(parent):
            os.startfile(parent)


class TifToAviApp:
    """Main Windows GUI application for converting TIF sequences to AVI videos."""

    def __init__(self, root: tk.Tk | None = None) -> None:
        self.root = root or tk.Tk()
        self.config: AppConfig = load_config()
        self.msg_queue: queue.Queue[tuple[str, Any]] = queue.Queue()
        self.cancel_event = threading.Event()
        self.worker_thread: threading.Thread | None = None
        self.is_running = False
        self.job_start_time = 0.0

        self.last_output_video = ""
        self.last_batch_output_dir = ""
        self.current_scan: ScanResult | None = None
        self.preview_photo: ImageTk.PhotoImage | None = None
        self.batch_items: list[dict[str, Any]] = []

        self._configure_window()
        self._configure_styles()
        self._init_variables()
        self._build_ui()
        self._load_initial_state()

        self.root.protocol("WM_DELETE_WINDOW", self._on_close)
        self.root.after(50, self._poll_queue)

    def _configure_window(self) -> None:
        self.root.title("TIF 图像序列转 AVI 视频工具")
        width, height = 1020, 740
        screen_w = self.root.winfo_screenwidth()
        screen_h = self.root.winfo_screenheight()
        pos_x = max(0, (screen_w - width) // 2)
        pos_y = max(0, (screen_h - height) // 2)
        self.root.geometry(f"{width}x{height}+{pos_x}+{pos_y}")
        self.root.minsize(940, 680)

        icon_path = get_resource_path(os.path.join("assets", "app.ico"))
        if os.path.isfile(icon_path):
            try:
                self.root.iconbitmap(icon_path)
            except tk.TclError:
                pass

    def _configure_styles(self) -> None:
        style = ttk.Style(self.root)
        available = style.theme_names()
        if "vista" in available:
            style.theme_use("vista")
        elif "clam" in available:
            style.theme_use("clam")

        default_font = ("Microsoft YaHei UI", 9)
        self.root.option_add("*Font", default_font)

        style.configure("HeaderTitle.TLabel", font=("Microsoft YaHei UI", 13, "bold"), foreground="#122A4C")
        style.configure("HeaderSub.TLabel", font=("Microsoft YaHei UI", 9), foreground="#4A607A")
        style.configure("Section.TLabelframe.Label", font=("Microsoft YaHei UI", 9, "bold"), foreground="#1B3B6F")
        style.configure("Primary.TButton", font=("Microsoft YaHei UI", 9, "bold"), padding=(14, 6))
        style.configure("Action.TButton", padding=(10, 5))
        style.configure("StatKey.TLabel", foreground="#5A6C80")
        style.configure("StatVal.TLabel", font=("Microsoft YaHei UI", 9, "bold"), foreground="#162B4D")

    def _init_variables(self) -> None:
        self.input_folder_var = tk.StringVar(value=self.config.input_folder)
        self.prefix_var = tk.StringVar(value="")
        self.output_video_var = tk.StringVar()
        self.fps_var = tk.StringVar(value=self._format_fps_value(self.config.fps))
        self.codec_var = tk.StringVar(
            value=CODEC_REVERSE_MAP.get(self.config.codec, AUTO_CODEC_LABEL)
        )
        self.resize_var = tk.BooleanVar(value=self.config.resize_to_first)
        self.verify_var = tk.BooleanVar(value=self.config.verify_output)

        # Single folder statistics
        self.stat_count_var = tk.StringVar(value="-")
        self.stat_range_var = tk.StringVar(value="-")
        self.stat_missing_var = tk.StringVar(value="-")
        self.stat_resolution_var = tk.StringVar(value="-")
        self.stat_duration_var = tk.StringVar(value="-")

        # Batch tab variables
        self.batch_root_var = tk.StringVar(value=self.config.batch_root)
        self.batch_output_var = tk.StringVar(value=self.config.batch_output_dir)
        self.batch_fps_var = tk.StringVar(value=self._format_fps_value(self.config.fps))
        self.batch_codec_var = tk.StringVar(
            value=CODEC_REVERSE_MAP.get(self.config.codec, AUTO_CODEC_LABEL)
        )
        self.batch_resize_var = tk.BooleanVar(value=self.config.resize_to_first)
        self.batch_verify_var = tk.BooleanVar(value=self.config.verify_output)

        # Progress variables
        self.progress_var = tk.DoubleVar(value=0.0)
        self.progress_text_var = tk.StringVar(value="就绪：请选择包含 .tif 图像序列的文件夹")

    @staticmethod
    def _format_fps_value(fps: float) -> str:
        return str(int(fps)) if float(fps).is_integer() else str(fps)

    def _build_ui(self) -> None:
        outer = ttk.Frame(self.root, padding=(14, 10, 14, 12))
        outer.pack(fill=tk.BOTH, expand=True)
        outer.rowconfigure(1, weight=3)
        outer.rowconfigure(2, weight=2)
        outer.columnconfigure(0, weight=1)

        # Top header
        header = ttk.Frame(outer)
        header.grid(row=0, column=0, sticky="ew", pady=(0, 8))
        header.columnconfigure(0, weight=1)
        ttk.Label(header, text="TIF 图像序列转 AVI 视频软件", style="HeaderTitle.TLabel").grid(
            row=0, column=0, sticky="w"
        )
        ttk.Label(
            header,
            text="支持自动前缀检测、数字索引排序、多格式/16位 TIF 兼容与编码后自动校验",
            style="HeaderSub.TLabel",
        ).grid(row=1, column=0, sticky="w", pady=(2, 0))

        # Main Notebook
        self.notebook = ttk.Notebook(outer)
        self.notebook.grid(row=1, column=0, sticky="nsew", pady=(0, 8))

        self.single_tab = ttk.Frame(self.notebook, padding=10)
        self.batch_tab = ttk.Frame(self.notebook, padding=10)
        self.notebook.add(self.single_tab, text="  单文件夹转换  ")
        self.notebook.add(self.batch_tab, text="  批量子文件夹转换  ")

        self._build_single_tab()
        self._build_batch_tab()

        # Bottom Progress + Log area
        self._build_bottom_panel(outer)

    def _build_single_tab(self) -> None:
        self.single_tab.columnconfigure(0, weight=3)
        self.single_tab.columnconfigure(1, weight=2)
        self.single_tab.rowconfigure(0, weight=1)

        # Left column: settings
        left = ttk.Frame(self.single_tab)
        left.grid(row=0, column=0, sticky="nsew", padx=(0, 10))
        left.columnconfigure(0, weight=1)

        path_group = ttk.LabelFrame(left, text="输入与输出路径", style="Section.TLabelframe", padding=10)
        path_group.grid(row=0, column=0, sticky="ew", pady=(0, 8))
        path_group.columnconfigure(1, weight=1)

        ttk.Label(path_group, text="输入文件夹:").grid(row=0, column=0, sticky="w", padx=(0, 8), pady=4)
        self.input_entry = ttk.Entry(path_group, textvariable=self.input_folder_var)
        self.input_entry.grid(row=0, column=1, sticky="ew", pady=4)
        self.input_entry.bind("<Return>", lambda _e: self._scan_single_folder())

        btn_input_box = ttk.Frame(path_group)
        btn_input_box.grid(row=0, column=2, sticky="e", padx=(6, 0), pady=4)
        self.btn_browse_input = ttk.Button(
            btn_input_box, text="浏览...", width=8, command=self._browse_input_folder
        )
        self.btn_browse_input.pack(side=tk.LEFT, padx=(0, 4))
        self.btn_rescan = ttk.Button(
            btn_input_box, text="扫描", width=6, command=self._scan_single_folder
        )
        self.btn_rescan.pack(side=tk.LEFT)

        ttk.Label(path_group, text="文件前缀:").grid(row=1, column=0, sticky="w", padx=(0, 8), pady=4)
        self.prefix_combo = ttk.Combobox(path_group, textvariable=self.prefix_var)
        self.prefix_combo["values"] = (ALL_PREFIX_LABEL,)
        self.prefix_combo.grid(row=1, column=1, sticky="ew", pady=4)
        self.prefix_combo.bind("<<ComboboxSelected>>", lambda _e: self._on_prefix_changed())
        self.prefix_combo.bind("<Return>", lambda _e: self._on_prefix_changed())
        ttk.Label(path_group, text="如 录像_03_T", foreground="#687A8F").grid(
            row=1, column=2, sticky="w", padx=(6, 0), pady=4
        )

        ttk.Label(path_group, text="输出视频:").grid(row=2, column=0, sticky="w", padx=(0, 8), pady=4)
        self.output_entry = ttk.Entry(path_group, textvariable=self.output_video_var)
        self.output_entry.grid(row=2, column=1, sticky="ew", pady=4)
        self.btn_browse_output = ttk.Button(
            path_group, text="另存为...", width=10, command=self._browse_output_video
        )
        self.btn_browse_output.grid(row=2, column=2, sticky="e", padx=(6, 0), pady=4)

        param_group = ttk.LabelFrame(left, text="编码参数", style="Section.TLabelframe", padding=10)
        param_group.grid(row=1, column=0, sticky="ew", pady=(0, 8))
        param_group.columnconfigure(1, weight=1)
        param_group.columnconfigure(3, weight=1)

        ttk.Label(param_group, text="帧率 (FPS):").grid(row=0, column=0, sticky="w", padx=(0, 8), pady=4)
        self.fps_combo = ttk.Combobox(
            param_group,
            textvariable=self.fps_var,
            values=("10", "15", "24", "25", "30", "60"),
            width=12,
        )
        self.fps_combo.grid(row=0, column=1, sticky="w", pady=4)
        self.fps_combo.bind("<<ComboboxSelected>>", lambda _e: self._refresh_duration_estimate())
        self.fps_combo.bind("<KeyRelease>", lambda _e: self._refresh_duration_estimate())

        ttk.Label(param_group, text="视频编码器:").grid(row=0, column=2, sticky="w", padx=(16, 8), pady=4)
        self.codec_combo = ttk.Combobox(
            param_group,
            textvariable=self.codec_var,
            values=tuple(CODEC_DISPLAY_MAP.keys()),
            state="readonly",
            width=30,
        )
        self.codec_combo.grid(row=0, column=3, sticky="ew", pady=4)

        opt_row = ttk.Frame(param_group)
        opt_row.grid(row=1, column=0, columnspan=4, sticky="w", pady=(6, 0))
        self.chk_resize = ttk.Checkbutton(
            opt_row, text="帧尺寸与首帧不一致时自动缩放", variable=self.resize_var
        )
        self.chk_resize.pack(side=tk.LEFT, padx=(0, 18))
        self.chk_verify = ttk.Checkbutton(
            opt_row, text="生成后校验视频完整性（帧数与分辨率）", variable=self.verify_var
        )
        self.chk_verify.pack(side=tk.LEFT)

        action_row = ttk.Frame(left)
        action_row.grid(row=2, column=0, sticky="ew", pady=(6, 0))
        self.btn_start_single = ttk.Button(
            action_row,
            text="开始转换",
            style="Primary.TButton",
            command=self._start_single_conversion,
        )
        self.btn_start_single.pack(side=tk.LEFT, padx=(0, 8))

        self.btn_cancel_single = ttk.Button(
            action_row,
            text="取消转换",
            style="Action.TButton",
            state=tk.DISABLED,
            command=self._cancel_conversion,
        )
        self.btn_cancel_single.pack(side=tk.LEFT, padx=(0, 8))

        self.btn_open_dir = ttk.Button(
            action_row,
            text="打开输出目录",
            style="Action.TButton",
            command=self._open_single_output_dir,
        )
        self.btn_open_dir.pack(side=tk.LEFT, padx=(0, 8))

        self.btn_play_video = ttk.Button(
            action_row,
            text="播放视频",
            style="Action.TButton",
            state=tk.DISABLED,
            command=self._play_last_video,
        )
        self.btn_play_video.pack(side=tk.LEFT)

        # Right column: preview & summary
        right = ttk.LabelFrame(
            self.single_tab, text="序列预览与信息摘要", style="Section.TLabelframe", padding=10
        )
        right.grid(row=0, column=1, sticky="nsew")
        right.columnconfigure(1, weight=1)
        right.rowconfigure(0, weight=1)

        preview_box = tk.Frame(right, bg="#EEF3F8", bd=1, relief=tk.SOLID, height=195)
        preview_box.grid(row=0, column=0, columnspan=2, sticky="nsew", pady=(0, 10))
        preview_box.pack_propagate(False)

        self.preview_label = tk.Label(
            preview_box,
            text="选择输入文件夹后\n自动显示首帧预览",
            bg="#EEF3F8",
            fg="#62758A",
            justify=tk.CENTER,
        )
        self.preview_label.pack(fill=tk.BOTH, expand=True)

        stats = [
            ("匹配文件数:", self.stat_count_var),
            ("索引范围:", self.stat_range_var),
            ("索引跳号:", self.stat_missing_var),
            ("图像分辨率:", self.stat_resolution_var),
            ("预计时长:", self.stat_duration_var),
        ]
        for idx, (label_text, var) in enumerate(stats, start=1):
            ttk.Label(right, text=label_text, style="StatKey.TLabel").grid(
                row=idx, column=0, sticky="w", padx=(0, 8), pady=2
            )
            ttk.Label(right, textvariable=var, style="StatVal.TLabel").grid(
                row=idx, column=1, sticky="w", pady=2
            )

    def _build_batch_tab(self) -> None:
        self.batch_tab.columnconfigure(0, weight=1)
        self.batch_tab.rowconfigure(1, weight=1)

        top_box = ttk.LabelFrame(self.batch_tab, text="批量目录设置", style="Section.TLabelframe", padding=10)
        top_box.grid(row=0, column=0, sticky="ew", pady=(0, 8))
        top_box.columnconfigure(1, weight=1)

        ttk.Label(top_box, text="根目录:").grid(row=0, column=0, sticky="w", padx=(0, 8), pady=3)
        self.batch_root_entry = ttk.Entry(top_box, textvariable=self.batch_root_var)
        self.batch_root_entry.grid(row=0, column=1, sticky="ew", pady=3)
        btn_batch_box = ttk.Frame(top_box)
        btn_batch_box.grid(row=0, column=2, sticky="e", padx=(6, 0), pady=3)
        self.btn_browse_batch_root = ttk.Button(
            btn_batch_box, text="浏览...", width=8, command=self._browse_batch_root
        )
        self.btn_browse_batch_root.pack(side=tk.LEFT, padx=(0, 4))
        self.btn_scan_batch = ttk.Button(
            btn_batch_box, text="扫描子目录", width=10, command=self._scan_batch_folders
        )
        self.btn_scan_batch.pack(side=tk.LEFT)

        ttk.Label(top_box, text="输出目录:").grid(row=1, column=0, sticky="w", padx=(0, 8), pady=3)
        self.batch_out_entry = ttk.Entry(top_box, textvariable=self.batch_output_var)
        self.batch_out_entry.grid(row=1, column=1, sticky="ew", pady=3)
        self.btn_browse_batch_out = ttk.Button(
            top_box, text="选择目录...", width=12, command=self._browse_batch_output
        )
        self.btn_browse_batch_out.grid(row=1, column=2, sticky="e", padx=(6, 0), pady=3)

        param_bar = ttk.Frame(top_box)
        param_bar.grid(row=2, column=0, columnspan=3, sticky="ew", pady=(6, 0))
        ttk.Label(param_bar, text="帧率 (FPS):").pack(side=tk.LEFT, padx=(0, 6))
        self.batch_fps_combo = ttk.Combobox(
            param_bar,
            textvariable=self.batch_fps_var,
            values=("10", "15", "24", "25", "30", "60"),
            width=8,
        )
        self.batch_fps_combo.pack(side=tk.LEFT, padx=(0, 14))

        ttk.Label(param_bar, text="编码器:").pack(side=tk.LEFT, padx=(0, 6))
        self.batch_codec_combo = ttk.Combobox(
            param_bar,
            textvariable=self.batch_codec_var,
            values=tuple(CODEC_DISPLAY_MAP.keys()),
            state="readonly",
            width=28,
        )
        self.batch_codec_combo.pack(side=tk.LEFT, padx=(0, 14))

        ttk.Checkbutton(param_bar, text="自动缩放", variable=self.batch_resize_var).pack(
            side=tk.LEFT, padx=(0, 12)
        )
        ttk.Checkbutton(param_bar, text="视频校验", variable=self.batch_verify_var).pack(
            side=tk.LEFT
        )

        # Treeview list
        list_box = ttk.LabelFrame(
            self.batch_tab,
            text="子文件夹队列（单击行可切换选中状态）",
            style="Section.TLabelframe",
            padding=8,
        )
        list_box.grid(row=1, column=0, sticky="nsew", pady=(0, 8))
        list_box.columnconfigure(0, weight=1)
        list_box.rowconfigure(0, weight=1)

        columns = ("selected", "folder", "prefix", "count", "status", "output")
        self.batch_tree = ttk.Treeview(list_box, columns=columns, show="headings", height=6)
        self.batch_tree.heading("selected", text="选择")
        self.batch_tree.heading("folder", text="子文件夹")
        self.batch_tree.heading("prefix", text="识别前缀")
        self.batch_tree.heading("count", text="TIF数量")
        self.batch_tree.heading("status", text="状态")
        self.batch_tree.heading("output", text="输出文件路径")

        self.batch_tree.column("selected", width=55, anchor="center", stretch=False)
        self.batch_tree.column("folder", width=150, anchor="w")
        self.batch_tree.column("prefix", width=130, anchor="w")
        self.batch_tree.column("count", width=75, anchor="center", stretch=False)
        self.batch_tree.column("status", width=105, anchor="center", stretch=False)
        self.batch_tree.column("output", width=360, anchor="w")

        tree_scroll = ttk.Scrollbar(list_box, orient=tk.VERTICAL, command=self.batch_tree.yview)
        self.batch_tree.configure(yscrollcommand=tree_scroll.set)
        self.batch_tree.grid(row=0, column=0, sticky="nsew")
        tree_scroll.grid(row=0, column=1, sticky="ns")
        self.batch_tree.bind("<Button-1>", self._on_batch_tree_click)

        # Batch action bar
        batch_actions = ttk.Frame(self.batch_tab)
        batch_actions.grid(row=2, column=0, sticky="ew")

        self.btn_batch_select_all = ttk.Button(
            batch_actions, text="全选", width=8, command=lambda: self._set_all_batch_selected(True)
        )
        self.btn_batch_select_all.pack(side=tk.LEFT, padx=(0, 6))
        self.btn_batch_unselect_all = ttk.Button(
            batch_actions, text="全不选", width=8, command=lambda: self._set_all_batch_selected(False)
        )
        self.btn_batch_unselect_all.pack(side=tk.LEFT, padx=(0, 14))

        self.btn_start_batch = ttk.Button(
            batch_actions,
            text="开始批量转换",
            style="Primary.TButton",
            command=self._start_batch_conversion,
        )
        self.btn_start_batch.pack(side=tk.LEFT, padx=(0, 8))

        self.btn_cancel_batch = ttk.Button(
            batch_actions,
            text="取消转换",
            style="Action.TButton",
            state=tk.DISABLED,
            command=self._cancel_conversion,
        )
        self.btn_cancel_batch.pack(side=tk.LEFT, padx=(0, 8))

        self.btn_open_batch_dir = ttk.Button(
            batch_actions,
            text="打开输出目录",
            style="Action.TButton",
            command=self._open_batch_output_dir,
        )
        self.btn_open_batch_dir.pack(side=tk.LEFT)

    def _build_bottom_panel(self, parent: ttk.Frame) -> None:
        bottom = ttk.LabelFrame(parent, text="运行进度与日志", style="Section.TLabelframe", padding=10)
        bottom.grid(row=2, column=0, sticky="nsew")
        bottom.columnconfigure(0, weight=1)
        bottom.rowconfigure(2, weight=1)

        prog_row = ttk.Frame(bottom)
        prog_row.grid(row=0, column=0, sticky="ew", pady=(0, 4))
        prog_row.columnconfigure(0, weight=1)

        self.progress_bar = ttk.Progressbar(
            prog_row, variable=self.progress_var, maximum=100.0, mode="determinate"
        )
        self.progress_bar.grid(row=0, column=0, sticky="ew", padx=(0, 10))

        self.btn_clear_log = ttk.Button(
            prog_row, text="清空日志", width=9, command=self._clear_log
        )
        self.btn_clear_log.grid(row=0, column=1, padx=(0, 6))
        self.btn_export_log = ttk.Button(
            prog_row, text="导出日志", width=9, command=self._export_log
        )
        self.btn_export_log.grid(row=0, column=2)

        ttk.Label(bottom, textvariable=self.progress_text_var, foreground="#274060").grid(
            row=1, column=0, sticky="w", pady=(0, 6)
        )

        log_frame = ttk.Frame(bottom)
        log_frame.grid(row=2, column=0, sticky="nsew")
        log_frame.columnconfigure(0, weight=1)
        log_frame.rowconfigure(0, weight=1)

        self.log_text = tk.Text(
            log_frame,
            height=9,
            wrap=tk.WORD,
            state=tk.DISABLED,
            bg="#FAFBFD",
            fg="#1F2937",
            font=("Consolas", 9),
            relief=tk.SOLID,
            bd=1,
        )
        log_scroll = ttk.Scrollbar(log_frame, orient=tk.VERTICAL, command=self.log_text.yview)
        self.log_text.configure(yscrollcommand=log_scroll.set)
        self.log_text.grid(row=0, column=0, sticky="nsew")
        log_scroll.grid(row=0, column=1, sticky="ns")

        self.log_text.tag_configure("INFO", foreground="#1F2937")
        self.log_text.tag_configure("WARN", foreground="#B45309")
        self.log_text.tag_configure("ERROR", foreground="#B91C1C")
        self.log_text.tag_configure("SUCCESS", foreground="#047857")

    def _load_initial_state(self) -> None:
        if self.config.input_folder and os.path.isdir(self.config.input_folder):
            self._scan_single_folder(silent=True)
        if self.config.batch_root and os.path.isdir(self.config.batch_root):
            self._scan_batch_folders(silent=True)

    def append_log(self, level: str, message: str) -> None:
        timestamp = datetime.now().strftime("%H:%M:%S")
        tag = level if level in {"INFO", "WARN", "ERROR", "SUCCESS"} else "INFO"
        line = f"[{timestamp}] [{tag}] {message}\n"
        self.log_text.configure(state=tk.NORMAL)
        self.log_text.insert(tk.END, line, tag)
        self.log_text.see(tk.END)
        self.log_text.configure(state=tk.DISABLED)

    def _clear_log(self) -> None:
        self.log_text.configure(state=tk.NORMAL)
        self.log_text.delete("1.0", tk.END)
        self.log_text.configure(state=tk.DISABLED)

    def _export_log(self) -> None:
        content = self.log_text.get("1.0", tk.END).strip()
        if not content:
            messagebox.showinfo("提示", "当前日志为空，无需导出。", parent=self.root)
            return
        save_path = filedialog.asksaveasfilename(
            parent=self.root,
            title="导出运行日志",
            defaultextension=".txt",
            filetypes=[("文本文件", "*.txt"), ("所有文件", "*.*")],
            initialfile=f"tif_to_avi_log_{datetime.now().strftime('%Y%m%d_%H%M%S')}.txt",
        )
        if save_path:
            Path(save_path).write_text(content + "\n", encoding="utf-8")
            self.append_log("INFO", f"日志已导出至: {save_path}")

    def _browse_input_folder(self) -> None:
        initial = self.input_folder_var.get().strip()
        if not os.path.isdir(initial):
            initial = os.getcwd()
        chosen = filedialog.askdirectory(parent=self.root, title="选择 TIF 图像序列文件夹", initialdir=initial)
        if chosen:
            self.input_folder_var.set(os.path.normpath(chosen))
            suggested = suggest_output_path(chosen)
            if self.config.output_folder and os.path.isdir(self.config.output_folder):
                folder_name = os.path.basename(os.path.normpath(chosen)) or "sequence"
                suggested = os.path.join(self.config.output_folder, f"{folder_name}_output_video.avi")
            self.output_video_var.set(suggested)
            self._scan_single_folder(force_auto_prefix=True)

    def _browse_output_video(self) -> None:
        current_out = self.output_video_var.get().strip()
        initial_dir = os.path.dirname(current_out) if current_out else ""
        if not initial_dir or not os.path.isdir(initial_dir):
            in_dir = self.input_folder_var.get().strip()
            initial_dir = os.path.dirname(in_dir) if os.path.isdir(in_dir) else os.getcwd()
        initial_file = os.path.basename(current_out) if current_out else "output_video.avi"
        chosen = filedialog.asksaveasfilename(
            parent=self.root,
            title="保存 AVI 视频文件",
            initialdir=initial_dir,
            initialfile=initial_file,
            defaultextension=".avi",
            filetypes=[("AVI 视频文件", "*.avi"), ("所有文件", "*.*")],
        )
        if chosen:
            self.output_video_var.set(os.path.normpath(chosen))

    def _get_effective_prefix(self) -> str:
        raw = self.prefix_var.get().strip()
        if raw == ALL_PREFIX_LABEL:
            return ""
        return raw

    def _on_prefix_changed(self) -> None:
        if os.path.isdir(self.input_folder_var.get().strip()):
            self._scan_single_folder(force_auto_prefix=False)

    def _scan_single_folder(
        self, force_auto_prefix: bool = False, silent: bool = False
    ) -> None:
        folder = self.input_folder_var.get().strip()
        if not folder or not os.path.isdir(folder):
            if not silent:
                messagebox.showwarning("路径无效", "请先选择有效的输入文件夹。", parent=self.root)
            return

        if not self.output_video_var.get().strip():
            self.output_video_var.set(suggest_output_path(folder))

        prefix_arg: str | None = None if force_auto_prefix else (
            None if not self.prefix_var.get().strip() else self._get_effective_prefix()
        )
        try:
            scan = scan_tif_folder(folder, prefix=prefix_arg)
        except Exception as exc:
            self.current_scan = None
            self._clear_scan_summary()
            if not silent:
                self.append_log("ERROR", f"扫描失败: {exc}")
                messagebox.showerror("扫描失败", str(exc), parent=self.root)
            return

        self.current_scan = scan
        combo_values = [p for p, _cnt in scan.detected_prefixes]
        if ALL_PREFIX_LABEL not in combo_values:
            combo_values.append(ALL_PREFIX_LABEL)
        self.prefix_combo["values"] = combo_values

        if force_auto_prefix or not self.prefix_var.get().strip():
            self.prefix_var.set(scan.prefix if scan.prefix else ALL_PREFIX_LABEL)

        self.stat_count_var.set(f"{len(scan.frames)} 帧")
        self.stat_range_var.set(f"{scan.start_index} ~ {scan.end_index}")
        self.stat_missing_var.set(
            f"{scan.missing_indices_count} 个" if scan.missing_indices_count else "无"
        )
        self.stat_resolution_var.set(f"{scan.width} × {scan.height}")
        self._refresh_duration_estimate()

        try:
            preview_img = read_preview_pil(scan.frames[0].filepath, max_size=(340, 185))
            self.preview_photo = ImageTk.PhotoImage(preview_img)
            self.preview_label.configure(image=self.preview_photo, text="")
        except Exception as exc:
            self.preview_photo = None
            self.preview_label.configure(image="", text=f"首帧预览加载失败:\n{exc}")

        if not silent:
            self.append_log(
                "INFO",
                f"扫描完成: {len(scan.frames)} 帧 | 前缀: '{scan.prefix or '全部'}' | "
                f"尺寸: {scan.width}x{scan.height}",
            )

    def _clear_scan_summary(self) -> None:
        self.stat_count_var.set("-")
        self.stat_range_var.set("-")
        self.stat_missing_var.set("-")
        self.stat_resolution_var.set("-")
        self.stat_duration_var.set("-")
        self.preview_photo = None
        self.preview_label.configure(image="", text="无法加载预览")

    def _refresh_duration_estimate(self) -> None:
        if not self.current_scan:
            return
        try:
            fps = float(self.fps_var.get().strip())
            if fps <= 0:
                self.stat_duration_var.set("FPS 无效")
                return
            seconds = len(self.current_scan.frames) / fps
            self.stat_duration_var.set(f"{seconds:.2f} 秒")
        except ValueError:
            self.stat_duration_var.set("FPS 无效")

    def _parse_fps(self, raw_value: str) -> float:
        try:
            fps = float(raw_value.strip())
        except ValueError as exc:
            raise ValueError("帧率 (FPS) 必须是有效数字，例如 30。") from exc
        if fps <= 0 or fps > 1000:
            raise ValueError("帧率 (FPS) 必须在 (0, 1000] 范围内。")
        return fps

    def _set_running_state(self, running: bool) -> None:
        self.is_running = running
        normal_or_disabled = tk.DISABLED if running else tk.NORMAL
        readonly_or_disabled = tk.DISABLED if running else "readonly"

        for widget in (
            self.input_entry,
            self.btn_browse_input,
            self.btn_rescan,
            self.prefix_combo,
            self.output_entry,
            self.btn_browse_output,
            self.fps_combo,
            self.chk_resize,
            self.chk_verify,
            self.btn_start_single,
            self.batch_root_entry,
            self.btn_browse_batch_root,
            self.btn_scan_batch,
            self.batch_out_entry,
            self.btn_browse_batch_out,
            self.batch_fps_combo,
            self.btn_batch_select_all,
            self.btn_batch_unselect_all,
            self.btn_start_batch,
        ):
            widget.configure(state=normal_or_disabled)

        self.codec_combo.configure(state=readonly_or_disabled)
        self.batch_codec_combo.configure(state=readonly_or_disabled)
        self.btn_cancel_single.configure(state=tk.NORMAL if running else tk.DISABLED)
        self.btn_cancel_batch.configure(state=tk.NORMAL if running else tk.DISABLED)

    def _save_preferences(
        self,
        *,
        input_folder: str | None = None,
        output_folder: str | None = None,
        batch_root: str | None = None,
        batch_output_dir: str | None = None,
        fps: float | None = None,
        codec: str | None = None,
        resize_to_first: bool | None = None,
        verify_output: bool | None = None,
    ) -> None:
        if input_folder is not None:
            self.config.input_folder = input_folder
        if output_folder is not None:
            self.config.output_folder = output_folder
        if batch_root is not None:
            self.config.batch_root = batch_root
        if batch_output_dir is not None:
            self.config.batch_output_dir = batch_output_dir
        if fps is not None:
            self.config.fps = fps
        if codec is not None:
            self.config.codec = codec
        if resize_to_first is not None:
            self.config.resize_to_first = resize_to_first
        if verify_output is not None:
            self.config.verify_output = verify_output
        save_config(self.config)

    def _start_single_conversion(self) -> None:
        if self.is_running:
            return

        input_folder = self.input_folder_var.get().strip()
        if not input_folder or not os.path.isdir(input_folder):
            messagebox.showwarning("参数错误", "请选择有效的输入文件夹。", parent=self.root)
            return

        output_video = self.output_video_var.get().strip()
        if not output_video:
            output_video = suggest_output_path(input_folder)
            self.output_video_var.set(output_video)
        if not output_video.lower().endswith(".avi"):
            output_video = f"{output_video}.avi"
            self.output_video_var.set(output_video)

        try:
            fps = self._parse_fps(self.fps_var.get())
        except ValueError as exc:
            messagebox.showwarning("参数错误", str(exc), parent=self.root)
            return

        codec = CODEC_DISPLAY_MAP.get(self.codec_var.get(), "AUTO")
        options = ConversionOptions(
            input_folder=input_folder,
            output_video=output_video,
            prefix=self._get_effective_prefix(),
            fps=fps,
            codec=codec,
            resize_to_first=bool(self.resize_var.get()),
            verify_output=bool(self.verify_var.get()),
        )

        self._save_preferences(
            input_folder=input_folder,
            output_folder=os.path.dirname(os.path.abspath(output_video)),
            fps=fps,
            codec=codec,
            resize_to_first=options.resize_to_first,
            verify_output=options.verify_output,
        )

        self.cancel_event.clear()
        self.progress_var.set(0.0)
        self.progress_text_var.set("正在准备转换...")
        self.btn_play_video.configure(state=tk.DISABLED)
        self._set_running_state(True)
        self.job_start_time = time.monotonic()

        self.worker_thread = threading.Thread(
            target=self._single_worker,
            args=(options,),
            daemon=True,
        )
        self.worker_thread.start()

    def _single_worker(self, options: ConversionOptions) -> None:
        def on_progress(current: int, total: int, filename: str) -> None:
            self.msg_queue.put(("progress", (current, total, filename)))

        def on_log(level: str, message: str) -> None:
            self.msg_queue.put(("log", (level, message)))

        try:
            result = convert_tif_to_avi(
                options,
                progress_cb=on_progress,
                log_cb=on_log,
                cancel_event=self.cancel_event,
            )
            self.msg_queue.put(("single_done", result))
        except ConversionCancelledError as exc:
            self.msg_queue.put(("cancelled", str(exc)))
        except Exception as exc:
            self.msg_queue.put(("error", str(exc)))

    def _browse_batch_root(self) -> None:
        initial = self.batch_root_var.get().strip()
        if not os.path.isdir(initial):
            initial = os.getcwd()
        chosen = filedialog.askdirectory(parent=self.root, title="选择批量处理根目录", initialdir=initial)
        if chosen:
            self.batch_root_var.set(os.path.normpath(chosen))
            self._scan_batch_folders()

    def _browse_batch_output(self) -> None:
        initial = self.batch_output_var.get().strip() or self.batch_root_var.get().strip()
        if not os.path.isdir(initial):
            initial = os.getcwd()
        chosen = filedialog.askdirectory(parent=self.root, title="选择批量输出目录", initialdir=initial)
        if chosen:
            self.batch_output_var.set(os.path.normpath(chosen))
            if self.batch_root_var.get().strip():
                self._scan_batch_folders(silent=True)

    def _scan_batch_folders(self, silent: bool = False) -> None:
        root_dir = self.batch_root_var.get().strip()
        if not root_dir or not os.path.isdir(root_dir):
            if not silent:
                messagebox.showwarning("路径无效", "请先选择有效的批量根目录。", parent=self.root)
            return

        out_dir = self.batch_output_var.get().strip() or None
        try:
            folders: list[BatchFolderInfo] = scan_batch_root(root_dir, output_dir=out_dir)
        except Exception as exc:
            if not silent:
                self.append_log("ERROR", f"批量扫描失败: {exc}")
                messagebox.showerror("扫描失败", str(exc), parent=self.root)
            return

        for row_id in self.batch_tree.get_children():
            self.batch_tree.delete(row_id)
        self.batch_items.clear()

        for info in folders:
            iid = self.batch_tree.insert(
                "",
                tk.END,
                values=(
                    "☑",
                    info.folder_name,
                    info.prefix or "(全部)",
                    info.file_count,
                    "待转换",
                    info.output_path,
                ),
            )
            self.batch_items.append(
                {
                    "iid": iid,
                    "selected": True,
                    "info": info,
                }
            )

        if not silent:
            if folders:
                self.append_log("INFO", f"批量扫描完成，发现 {len(folders)} 个含 TIF 序列的子文件夹")
            else:
                self.append_log("WARN", f"目录 {root_dir} 下未发现包含 .tif 文件的直接子文件夹")

    def _on_batch_tree_click(self, event: tk.Event) -> None:
        if self.is_running:
            return
        iid = self.batch_tree.identify_row(event.y)
        if not iid:
            return
        for item in self.batch_items:
            if item["iid"] == iid:
                item["selected"] = not item["selected"]
                values = list(self.batch_tree.item(iid, "values"))
                values[0] = "☑" if item["selected"] else "☐"
                self.batch_tree.item(iid, values=values)
                break

    def _set_all_batch_selected(self, selected: bool) -> None:
        if self.is_running:
            return
        mark = "☑" if selected else "☐"
        for item in self.batch_items:
            item["selected"] = selected
            values = list(self.batch_tree.item(item["iid"], "values"))
            values[0] = mark
            self.batch_tree.item(item["iid"], values=values)

    def _start_batch_conversion(self) -> None:
        if self.is_running:
            return

        selected_items = [item for item in self.batch_items if item["selected"]]
        if not selected_items:
            messagebox.showwarning("无选中项", "请先扫描并在列表中勾选至少一个子文件夹。", parent=self.root)
            return

        try:
            fps = self._parse_fps(self.batch_fps_var.get())
        except ValueError as exc:
            messagebox.showwarning("参数错误", str(exc), parent=self.root)
            return

        codec = CODEC_DISPLAY_MAP.get(self.batch_codec_var.get(), "AUTO")
        resize_flag = bool(self.batch_resize_var.get())
        verify_flag = bool(self.batch_verify_var.get())
        out_dir = self.batch_output_var.get().strip() or self.batch_root_var.get().strip()
        self.last_batch_output_dir = out_dir

        self._save_preferences(
            batch_root=self.batch_root_var.get().strip(),
            batch_output_dir=self.batch_output_var.get().strip(),
            fps=fps,
            codec=codec,
            resize_to_first=resize_flag,
            verify_output=verify_flag,
        )

        jobs = []
        for item in selected_items:
            info: BatchFolderInfo = item["info"]
            values = list(self.batch_tree.item(item["iid"], "values"))
            values[4] = "排队中"
            self.batch_tree.item(item["iid"], values=values)
            jobs.append(
                (
                    item["iid"],
                    ConversionOptions(
                        input_folder=info.folder_path,
                        output_video=info.output_path,
                        prefix=info.prefix,
                        fps=fps,
                        codec=codec,
                        resize_to_first=resize_flag,
                        verify_output=verify_flag,
                    ),
                )
            )

        self.cancel_event.clear()
        self.progress_var.set(0.0)
        self.progress_text_var.set(f"正在批量转换（共 {len(jobs)} 个任务）...")
        self._set_running_state(True)
        self.job_start_time = time.monotonic()

        self.worker_thread = threading.Thread(
            target=self._batch_worker,
            args=(jobs,),
            daemon=True,
        )
        self.worker_thread.start()

    def _batch_worker(self, jobs: list[tuple[str, ConversionOptions]]) -> None:
        total_jobs = len(jobs)
        succeeded = 0
        failed = 0

        def on_log(level: str, message: str) -> None:
            self.msg_queue.put(("log", (level, message)))

        for job_idx, (iid, options) in enumerate(jobs, start=1):
            if self.cancel_event.is_set():
                self.msg_queue.put(("batch_item_status", (iid, "已取消")))
                break

            folder_name = os.path.basename(options.input_folder)
            self.msg_queue.put(("batch_item_status", (iid, "转换中...")))
            self.msg_queue.put(("log", ("INFO", f"=== 批量任务 ({job_idx}/{total_jobs}): {folder_name} ===")))

            def on_progress(current: int, total: int, filename: str, j_idx: int = job_idx, f_name: str = folder_name) -> None:
                self.msg_queue.put(
                    ("batch_progress", (j_idx, total_jobs, current, total, f"{f_name} / {filename}"))
                )

            try:
                convert_tif_to_avi(
                    options,
                    progress_cb=on_progress,
                    log_cb=on_log,
                    cancel_event=self.cancel_event,
                )
                succeeded += 1
                self.msg_queue.put(("batch_item_status", (iid, "已完成")))
            except ConversionCancelledError:
                self.msg_queue.put(("batch_item_status", (iid, "已取消")))
                self.msg_queue.put(("cancelled", "批量转换已被用户取消"))
                return
            except Exception as exc:
                failed += 1
                self.msg_queue.put(("batch_item_status", (iid, "失败")))
                self.msg_queue.put(("log", ("ERROR", f"[{folder_name}] 转换失败: {exc}")))

        self.msg_queue.put(("batch_done", (succeeded, failed, total_jobs)))

    def _cancel_conversion(self) -> None:
        if not self.is_running:
            return
        self.cancel_event.set()
        self.progress_text_var.set("正在取消，等待当前帧安全退出...")
        self.append_log("WARN", "已请求取消转换，正在清理临时文件...")

    def _open_single_output_dir(self) -> None:
        target = self.last_output_video or self.output_video_var.get().strip() or self.input_folder_var.get().strip()
        if not target:
            messagebox.showinfo("提示", "尚未指定输出路径。", parent=self.root)
            return
        _open_in_explorer(target)

    def _open_batch_output_dir(self) -> None:
        target = (
            self.last_batch_output_dir
            or self.batch_output_var.get().strip()
            or self.batch_root_var.get().strip()
        )
        if not target or not os.path.isdir(target):
            messagebox.showinfo("提示", "请先选择有效的批量根目录或输出目录。", parent=self.root)
            return
        _open_in_explorer(target)

    def _play_last_video(self) -> None:
        path = self.last_output_video or self.output_video_var.get().strip()
        if not path or not os.path.isfile(path):
            messagebox.showwarning("提示", "输出视频文件不存在。", parent=self.root)
            return
        os.startfile(os.path.abspath(path))

    def _poll_queue(self) -> None:
        try:
            while True:
                kind, payload = self.msg_queue.get_nowait()
                if kind == "log":
                    level, message = payload
                    self.append_log(level, message)
                elif kind == "progress":
                    current, total, filename = payload
                    pct = (current / total * 100.0) if total else 0.0
                    elapsed = time.monotonic() - self.job_start_time
                    eta = (elapsed / current * (total - current)) if current > 0 else 0.0
                    self.progress_var.set(pct)
                    self.progress_text_var.set(
                        f"正在编码: {current}/{total} ({pct:.1f}%) | 当前帧: {filename} | "
                        f"已用 {_format_duration(elapsed)} | 预计剩余 {_format_duration(eta)}"
                    )
                elif kind == "batch_progress":
                    j_idx, total_jobs, current, total, label = payload
                    job_frac = (current / total) if total else 0.0
                    overall_pct = ((j_idx - 1 + job_frac) / total_jobs * 100.0) if total_jobs else 0.0
                    elapsed = time.monotonic() - self.job_start_time
                    self.progress_var.set(overall_pct)
                    self.progress_text_var.set(
                        f"批量任务 {j_idx}/{total_jobs} | 帧 {current}/{total} ({overall_pct:.1f}%) | "
                        f"{label} | 已用 {_format_duration(elapsed)}"
                    )
                elif kind == "batch_item_status":
                    iid, status_text = payload
                    if self.batch_tree.exists(iid):
                        values = list(self.batch_tree.item(iid, "values"))
                        values[4] = status_text
                        self.batch_tree.item(iid, values=values)
                elif kind == "single_done":
                    result: ConversionResult = payload
                    self._set_running_state(False)
                    self.progress_var.set(100.0)
                    self.last_output_video = result.output_video
                    self.btn_play_video.configure(state=tk.NORMAL)
                    self.progress_text_var.set(
                        f"转换完成: {result.added_frames} 帧 | 编码 {result.codec_used} | "
                        f"时长 {result.duration_seconds:.2f}s"
                    )
                    messagebox.showinfo(
                        "转换完成",
                        f"视频已成功生成！\n\n"
                        f"输出文件: {result.output_video}\n"
                        f"编码器: {result.codec_used}\n"
                        f"写入帧数: {result.added_frames}（跳过 {result.skipped_frames}）\n"
                        f"分辨率: {result.width}×{result.height} | FPS: {result.fps:g}\n"
                        f"视频时长: {result.duration_seconds:.2f} 秒\n"
                        f"文件大小: {result.file_size_bytes / (1024 * 1024):.2f} MB",
                        parent=self.root,
                    )
                elif kind == "batch_done":
                    succeeded, failed, total_jobs = payload
                    self._set_running_state(False)
                    self.progress_var.set(100.0)
                    self.progress_text_var.set(
                        f"批量转换完成: 成功 {succeeded}/{total_jobs}，失败 {failed}"
                    )
                    messagebox.showinfo(
                        "批量转换完成",
                        f"批量处理已完成！\n\n成功: {succeeded}\n失败: {failed}\n总计: {total_jobs}",
                        parent=self.root,
                    )
                elif kind == "cancelled":
                    self._set_running_state(False)
                    self.progress_text_var.set("转换已取消")
                    self.append_log("WARN", str(payload))
                elif kind == "error":
                    self._set_running_state(False)
                    self.progress_text_var.set("转换失败，请查看日志")
                    self.append_log("ERROR", f"转换异常: {payload}")
                    messagebox.showerror("转换失败", str(payload), parent=self.root)
        except queue.Empty:
            pass
        finally:
            self.root.after(50, self._poll_queue)

    def _on_close(self) -> None:
        if self.is_running:
            confirm = messagebox.askyesno(
                "确认退出",
                "当前仍有视频转换任务正在运行，确定要取消并退出吗？",
                parent=self.root,
            )
            if not confirm:
                return
            self.cancel_event.set()
            if self.worker_thread is not None and self.worker_thread.is_alive():
                self.worker_thread.join(timeout=2.0)
        self.root.destroy()

    def run(self) -> None:
        self.root.mainloop()
