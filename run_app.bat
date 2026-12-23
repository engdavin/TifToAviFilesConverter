@echo off
chcp 65001 >nul
set "APP_DIR=%~dp0"
set "CV_PYTHON=E:\anaconda\envs\CV\pythonw.exe"
if not exist "%CV_PYTHON%" set "CV_PYTHON=E:\anaconda\envs\CV\python.exe"
start "" "%CV_PYTHON%" "%APP_DIR%main.py"
