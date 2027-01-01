[Download](#download) · [Releases](https://github.com/JoseIgnacioGC/ocasum/releases)

# Ocasum

A lightweight Windows app that switches light/dark mode, screen brightness, and Night Light warmth on a schedule with very low background resource usage.

<p align="center">
  <img src="assets/ocasum-badge.png" alt="Ocasum" width="84">
</p>

Ocasum is an open-source desktop switcher for Windows 10 and 11 inspired by [Auto Dark Mode](https://github.com/AutoDarkMode/Windows-Auto-Night-Mode), built for zero-friction migration with lower background memory usage. It manages monitor brightness, Windows Night Light color temperature, wallpapers, mouse cursors, accent colors, hotkeys, and custom scripts without keeping a heavy runtime alive in the background.

## Download

### Download & Install from GitHub

- [ocasum-windows-x64-setup.exe](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64-setup.exe)

### Download portable

- [ocasum-windows-x64.zip](https://github.com/JoseIgnacioGC/ocasum/releases/latest/download/ocasum-windows-x64.zip)

> [!WARNING]
> Ocasum is not yet signed or approved for official distribution channels.

## Features

![Ocasum Personalization](assets/screenshot-personalization.png)

- **Monitor brightness control**
- **Windows Night Light (screen warmth)**
- **Schedules (including 24-hour display schedules)**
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
> Background process benchmarks comparing Ocasum and Auto Dark Mode (idle RAM, idle CPU, and switch latency) are pending.

### Why it is faster

| Auto Dark Mode | Ocasum | Explanation |
|---|---|---|
| .NET CLR runtime | Native Win32 binary | No JIT or garbage collector overhead in the background process, keeping resident memory minimal. |
| 60s `ModuleTimer` polling loop | Kernel `SetTimer` transition sleep | Scheduled modes sleep until the exact switch timestamp instead of waking all modules every minute. |
| Managed `.NET` wrappers and YAML | Direct Win32/COM calls and TOML | Calls `SystemParametersInfoW`, `SendMessageTimeoutW`, and `IDesktopWallpaper` directly with lower allocation overhead. |

## License

[MIT](LICENSE)
