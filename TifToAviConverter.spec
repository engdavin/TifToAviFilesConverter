# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller specification for TIF to AVI Converter (Windows GUI)."""

import os
import sys

block_cipher = None
project_dir = os.path.abspath(SPECPATH)

# Ensure Conda environment's Library\bin is on PATH so PyInstaller resolves all DLLs (e.g. jpeg8.dll, tiff.dll)
conda_bin = os.path.join(sys.prefix, "Library", "bin")
if os.path.isdir(conda_bin):
    os.environ["PATH"] = conda_bin + os.pathsep + os.environ.get("PATH", "")

excluded_modules = [
    "jupyter",
    "jupyterlab",
    "notebook",
    "IPython",
    "ipykernel",
    "ipywidgets",
    "matplotlib",
    "scipy",
    "pandas",
    "PyQt5",
    "PyQt6",
    "PySide2",
    "PySide6",
    "tornado",
    "zmq",
    "babel",
    "cairocffi",
    "cairosvg",
    "imageio_ffmpeg",
    "psutil",
    "pywinpty",
    "jedi",
    "pygments",
    "pytest",
    "sphinx",
]

hidden_imports = [
    "imageio.plugins.pillow",
    "imageio.plugins.tifffile",
    "PIL._tkinter_finder",
]

a = Analysis(
    [os.path.join(project_dir, "main.py")],
    pathex=[project_dir],
    binaries=[],
    datas=[
        (os.path.join(project_dir, "assets", "app.ico"), "assets"),
    ],
    hiddenimports=hidden_imports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=excluded_modules,
    win_no_prefer_redirects=False,
    win_private_assemblies=False,
    cipher=block_cipher,
    noarchive=False,
)

pyz = PYZ(a.pure, a.zipped_data, cipher=block_cipher)

exe = EXE(
    pyz,
    a.scripts,
    a.binaries,
    a.zipfiles,
    a.datas,
    [],
    name="TifToAviConverter",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=True,
    upx_exclude=[],
    runtime_tmpdir=None,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=os.path.join(project_dir, "assets", "app.ico"),
)
