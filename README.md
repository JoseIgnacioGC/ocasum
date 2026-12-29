[Download](#download) · [Releases](https://github.com/JoseIgnacioGC/ocasum/releases)

# Ocasum

A lightweight Windows app that switches between light and dark mode on a schedule with very low background resource usage.

## About

Ocasum is an open-source theme switcher for Windows 10 and 11 inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode), built for zero-friction migration with lower background memory usage. It manages wallpapers, mouse cursors, accent colors, hotkeys, and custom scripts without keeping a heavy runtime alive in the background.

## Download

### Download from GitHub

- [ocasum-windows-x64-setup.exe](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64-setup.exe)

### Download portable

- [ocasum-windows-x64.zip](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64.zip)

## Features

![Ocasum Personalization](assets/screenshot-personalization.png)

- **Schedules**
- **Desktop wallpapers and per-monitor images**
- **Solid color backgrounds**
- **Mouse pointer schemes**
- **Accent colors**
- **Switch conditions**
- **Hotkeys**
- **Custom scripts**
- **Multilingual:** English, Simplified Chinese, Russian, Spanish

## Benchmark

Pending background process benchmarks against Auto Dark Mode (idle RAM, idle CPU, and switch latency).

### Why it is faster

- **.NET CLR runtime -> Native Win32 binary:** `ocasum-daemon` compiles directly to native machine code with no JIT or garbage collector, keeping idle memory minimal.
- **Polling loops -> OS event timers:** Sleeping on `GetMessageW` with kernel timers (`SetTimer`), `WM_POWERBROADCAST`, and `RegisterHotKey` uses 0% CPU between scheduled transitions.
- **Managed wrappers -> Direct Win32/COM calls:** Writing registry keys and calling `SystemParametersInfoW`, `SendMessageTimeoutW`, and `IDesktopWallpaper` directly avoids allocation overhead on every switch.
- **Always-resident settings app -> Split service and UI:** The GPUI settings window exits when closed, leaving only the lightweight background service running most of the time.

## License

[MIT](LICENSE)
