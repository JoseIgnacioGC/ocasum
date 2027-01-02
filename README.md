[Download](#download) · [Releases](https://github.com/JoseIgnacioGC/ocasum/releases)

# Ocasum

[![Release](https://img.shields.io/github/v/release/JoseIgnacioGC/ocasum)](https://github.com/JoseIgnacioGC/ocasum/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/JoseIgnacioGC/ocasum/total)](https://github.com/JoseIgnacioGC/ocasum/releases)
[![CI](https://github.com/JoseIgnacioGC/ocasum/actions/workflows/ci.yml/badge.svg)](https://github.com/JoseIgnacioGC/ocasum/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

A lightweight Windows app that switches light/dark mode, screen brightness, and Night Light warmth on a schedule with very low background resource usage.

<p align="center">
  <img src="assets/ocasum-badge.png" alt="Ocasum" width="84">
</p>

Ocasum is an open-source desktop switcher for Windows 10 and 11 inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode), built for zero-friction migration with lower background memory usage. It manages monitor brightness, Windows Night Light color temperature, wallpapers, mouse cursors, accent colors, hotkeys, and custom scripts without keeping a heavy runtime alive in the background.

## Download

Requires Windows 10 (22H2+) or Windows 11 (x64).

### Download & Install from GitHub

- [ocasum-windows-x64-setup.exe](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64-setup.exe)

### Download portable

- [ocasum-windows-x64.zip](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64.zip)

> [!WARNING]
> Ocasum is not yet signed or approved for official distribution channels.

## Features

![Ocasum Personalization](assets/screenshot-personalization.png)

- **Monitor brightness control**
- **Windows Night Light (blue light / color temperature)**
- **Schedules (sunrise/sunset and 24-hour display schedules)**
- **Desktop wallpapers and per-monitor images**
- **Solid color backgrounds**
- **Lock screen background**
- **Mouse pointer schemes**
- **Accent colors**
- **Switch conditions**
- **Hotkeys**
- **Custom scripts**
- **Multilingual:** English, Simplified Chinese, Russian, Spanish

## Benchmark

> [!NOTE]
> Measured on Windows 11 (8 logical CPUs) comparing background processes only with windows closed and matching theme-only configs (`Auto Dark Mode 11.1.1.1` vs `Ocasum v0.1.7`, 5-minute idle average with 30 samples every 10 s, median of 5 alternating switches after 1 warmup, `MiB = 1024² bytes`).

| Metric | Auto Dark Mode | Ocasum |
|---|---:|---:|
| Idle memory usage | 95.8 MiB | 2.4 MiB |
| Dedicated idle memory | 22.4 MiB | 6.0 MiB |
| Peak memory usage | 102.9 MiB | 20.2 MiB |
| Average idle CPU over 5 minutes | 0.0052% | 0.0000% |
| Theme switch latency | 638 ms | 82 ms |

### Why it is faster

| Auto Dark Mode | Ocasum | Explanation |
|---|---|---|
| .NET CLR runtime | Native Win32 binary | No JIT or garbage collector overhead in the background process, keeping resident memory minimal. |
| 60s `ModuleTimer` polling loop | Kernel `SetTimer` transition sleep | Scheduled modes sleep until the exact switch timestamp instead of waking all modules every minute. |
| Managed `.NET` wrappers and YAML | Direct Win32/COM calls and TOML | Calls `SystemParametersInfoW`, `SendMessageTimeoutW`, and `IDesktopWallpaper` directly with lower allocation overhead. |

## License

[MIT](LICENSE)
