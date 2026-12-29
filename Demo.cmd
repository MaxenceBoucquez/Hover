@echo off
if exist "%~dp0SpotiPlayer.exe" (
  start "" "%~dp0SpotiPlayer.exe" --demo
) else (
  start "" "%~dp0target\release\spotiplayer.exe" --demo
)
