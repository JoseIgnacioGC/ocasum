[Download](#download) · [Releases](https://github.com/JoseIgnacioGC/ocasum/releases)

# Ocasum

[![Release](https://img.shields.io/github/v/release/JoseIgnacioGC/ocasum)](https://github.com/JoseIgnacioGC/ocasum/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/JoseIgnacioGC/ocasum/total)](https://github.com/JoseIgnacioGC/ocasum/releases)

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

| Metric | Auto Dark Mode | Ocasum | Difference |
|---|---:|---:|---:|
| Idle memory usage | 95.8 MiB | 2.4 MiB | 40.6× less |
| Dedicated idle memory | 22.4 MiB | 6.0 MiB | 3.7× less |
| Peak memory usage | 102.9 MiB | 20.2 MiB | 5.1× less |
| Average idle CPU over 5 minutes | 0.0052% | 0.0000% | 0 ms vs 125 ms |
| Theme switch latency | 638 ms | 82 ms | 7.8× faster |
| Installer size | 105.6 MiB | 10.1 MiB | 10.4× smaller |

<sub>Measured on Windows 11 comparing background processes only with windows closed (Auto Dark Mode 11.1.1.1 vs Ocasum v0.1.7, 5-minute idle average with 30 samples every 10 s, median of 5 alternating switches after 1 warmup).</sub>

### Architectural decisions

Most of the gap comes from how each background service is designed, not just the programming language. Making direct theme changes and not repeatedly checking for an event scheduled hours away would benefit any implementation, including Auto Dark Mode; native compilation in Rust removes the remaining runtime floor.

| Design area | Auto Dark Mode | Ocasum | Why it matters |
|---|---|---|---|
| **Theme switching** | Saves and reloads a theme file (`.theme` via `IThemeManager2`) | Updates theme settings directly (registry + `WM_SETTINGCHANGE`) | Skips extra disk work and full theme reloads on every switch. Main reason switching drops from **638 ms to 82 ms** (`7.8×` faster). |
| **Idle scheduling** | Wakes every 60 s and 30 s continuously | Checks conditions only when a switch is due, then sleeps until the next switch time (`GetMessageW` + `SetTimer`) | Avoids waking up repeatedly when nothing is due (**125 ms vs 0 ms** over 5 min). Power, display, and unlock changes arrive directly from Windows. |
| **Background runtime** | Managed runtime with desktop framework and extras (.NET 9, WinForms, JIT, GC, WMI, NLog) | Native binary with no runtime or UI layer (Rust, no VM/JIT/GC) | Removes baseline memory and startup overhead. Private memory drops from **22.4 MiB to 6.0 MiB** and OS handles from **674 to 202**. |
| **Memory & power** | Default garbage collector and normal priority | Returns unused memory and runs at low power (`mimalloc`, `SegmentHeap`, `EmptyWorkingSet`, `EcoQoS`) | Keeps idle pages out of RAM (**95.8 MiB vs 2.4 MiB**) and lets Windows schedule background work on efficiency cores. |
| **Service & UI split** | Separate helper processes linked over pipes (pipes/ZeroMQ) | Tiny background service plus on-demand window (Win32 messages + 4 KB shared memory) | Closing the settings window frees all UI memory. Live updates avoid constant disk reads. |
| **Lean builds** | One shared bundle of libraries | Only includes what each binary needs (`fat LTO`, feature gating, `panic = "abort"` in daemon/CLI) | Removes unused code from the background service while keeping safe crash recovery in the UI (`panic = "unwind"`). |

## License

[MIT](LICENSE)
