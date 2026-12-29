@echo off
if exist "%~dp0Hover.exe" (
  start "" "%~dp0Hover.exe" --demo
) else (
  start "" "%~dp0target\release\hover.exe" --demo
)
