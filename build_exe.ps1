$ErrorActionPreference = "Stop"

$AppDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$EnvRoot = "E:\anaconda\envs\CV"
$PythonExe = Join-Path $EnvRoot "python.exe"

if (-not (Test-Path $PythonExe)) {
    throw "未找到 CV 环境 Python: $PythonExe"
}

$env:PATH = "$EnvRoot;$EnvRoot\Library\mingw-w64\bin;$EnvRoot\Library\usr\bin;$EnvRoot\Library\bin;$EnvRoot\Scripts;$env:PATH"

Write-Host "[1/3] 检查 PyInstaller..."
$hasPyInstaller = & $PythonExe -c "import importlib.util, sys; sys.exit(0 if importlib.util.find_spec('PyInstaller') else 1)"
if ($LASTEXITCODE -ne 0) {
    Write-Host "未检测到 PyInstaller，正在安装..."
    & $PythonExe -m pip install pyinstaller
    if ($LASTEXITCODE -ne 0) {
        throw "PyInstaller 安装失败"
    }
}

Write-Host "[2/3] 清理旧构建产物..."
Remove-Item -Recurse -Force (Join-Path $AppDir "build") -ErrorAction SilentlyContinue
Remove-Item -Recurse -Force (Join-Path $AppDir "dist") -ErrorAction SilentlyContinue

Write-Host "[3/3] 开始打包 TifToAviConverter.exe ..."
Push-Location $AppDir
try {
    & $PythonExe -m PyInstaller --clean --noconfirm (Join-Path $AppDir "TifToAviConverter.spec")
    if ($LASTEXITCODE -ne 0) {
        throw "PyInstaller 打包失败，退出码: $LASTEXITCODE"
    }
}
finally {
    Pop-Location
}

$ExePath = Join-Path $AppDir "dist\TifToAviConverter.exe"
if (-not (Test-Path $ExePath)) {
    throw "未生成预期的 EXE 文件: $ExePath"
}

$SizeMB = [Math]::Round((Get-Item $ExePath).Length / 1MB, 2)
Write-Host "打包完成: $ExePath ($SizeMB MB)"
