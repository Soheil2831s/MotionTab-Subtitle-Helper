@echo off
title MotionTab Subtitle Helper (127.0.0.1:47625)
if exist "%~dp0motiontab-subtitle-helper-windows-x64.exe" (
  "%~dp0motiontab-subtitle-helper-windows-x64.exe"
) else (
  cargo run --release
)
pause
