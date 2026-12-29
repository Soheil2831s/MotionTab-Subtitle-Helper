@echo off
title MotionTab TinyASR Helper (127.0.0.1:47625)
if exist "%~dp0motiontab-tinyasr-helper-windows-x64.exe" (
  "%~dp0motiontab-tinyasr-helper-windows-x64.exe"
) else (
  cargo run --release
)
pause
