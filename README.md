# Ocasum

A lightweight Windows app that switches between light and dark mode on a schedule while using under 1 MB of RAM in the background and 0 MB when the window is closed.

![Ocasum](assets/ocasum.png)

## About

Ocasum is an open-source desktop theme switcher for Windows 10 and 11 inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode). It handles Windows shell and app themes, wallpapers, mouse cursors, accent colors, full `.theme` files, hotkeys, and custom scripts without keeping a heavy runtime alive in the background.

## Install

**Windows:**

Download the latest installer (`setup.exe`) or portable archive (`windows-x64.zip`) from the [latest GitHub Release](https://github.com/JoseIgnacioGC/ocasum/releases/latest).

- Run the installer to set up Ocasum for your user account (no administrator prompt required), start the background service automatically, and register a clean uninstaller.
- Updates can be checked and installed directly inside **About -> Check for Updates**.

## Features

- **Flexible schedules:** Switch by custom light and dark times, solar sunrise and sunset (coordinates or Windows Location Service), Windows Night Light, or an ambient light sensor, with one-click postpone controls.
- **Full desktop personalization:** Separate light and dark wallpapers (including per-monitor images, solid colors, and fit modes), live-rendered Windows cursor scheme previews, custom accent colors with an HSV color wheel, and optional `.theme` switching.
- **Smart pause conditions:** Pause automatic transitions while gaming (fullscreen or GPU load), when chosen apps are running, during Remote Desktop sessions, or until the PC is idle, plus dark-mode overrides on battery or Energy Saver.
- **Global hotkeys and scripts:** Record custom key combinations (including `Win` shortcuts) for toggling, forcing light or dark, postponing, or resetting to auto, and run custom scripts filtered by switch source.
- **Built-in localization:** Supports English, Simplified Chinese, Russian, and Spanish, following your Windows language by default.

## Usage

1. Open **Ocasum** from the Start Menu and pick your Light and Dark wallpapers, cursor schemes, or accent colors under **Personalization**.
2. Set your switching hours or solar schedule under **Schedule** (click any time or value to type it directly, or nudge it with the step buttons).
3. Close the window when done. The background service keeps running silently in the background and applies switches on time, and you can pause, resume, or check for updates anytime from **About**.

## License

[MIT](LICENSE)
