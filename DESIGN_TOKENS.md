# Umbra Design Tokens — Obsidian Ember

Source of truth for the Umbra desktop UI (`umbra-ui`). Rust runtime palette lives in [palettes.rs](file:///C:/Users/tkdgi/Workspace/projects/umbra/umbra-ui/src/palettes.rs).

## Color Palette

| Token | Rust Field | Dark Mode | Light Mode | Usage |
|---|---|---|---|---|
| Chrome Surface | `chrome_bg` | `#111216` | `#ECEAE4` | Unified title bar and sidebar shell |
| Body Surface | `body_bg` | `#181A20` | `#F8F7F4` | Main content canvas (top-left rounded `12px`) |
| Card Surface | `card_bg` | `#1F222A` | `#FFFFFF` | Settings cards, preview cards, dropdowns, hotkey table |
| Interactive Surface | `surface_alt` | `#282C36` | `#F1EFEA` | Active nav item, hover states, shortcut pills, selected rows |
| Border | `border` | `#313643` | `#DFDCD4` | Hairline `1px` borders, dividers, card outlines |
| Primary Text | `text` | `#F4F4F6` | `#18181B` | Titles, labels, active controls |
| Muted Text | `muted` | `#9CA3AF` | `#64646E` | Descriptions, inactive nav items, `"Not set"`, paths |
| Accent | `accent` | `#F97316` | `#EA580C` | Active icon tint, checks, primary buttons, focus borders |
| Accent Foreground | `accent_fg` | `#0B0C0E` | `#FFFFFF` | Text/icons rendered on accent fills |
| Status OK | `ok` | `#22C55E` | `#16A34A` | Background Service Active indicator |
| Status Warning | `warn` | `#F59E0B` | `#D97706` | Background Service Paused indicator |
| Status Danger | `danger` | `#EF4444` | `#DC2626` | Background Service Stopped indicator, close-button hover |

## Brand Mark — Eclipse Obsidian Ember

Vector geometry (`viewBox="0 0 256 256"`), rendered as crisp SDF `rounded_full()` discs in the title bar and exported to `assets/umbra.ico` for the Windows executable.

| Layer | Gradient Angle | Stop 0% | Stop 50%/55% | Stop 100% |
|---|---|---|---|---|
| Day Disc (back, top-left) | `135deg` | `#FFE08A` | `#F97316` | `#C2410C` |
| Night Disc (front, bottom-right) | `135deg` | `#2A2A32` | `#16161B` | `#09090C` |

## Preview Surfaces

| Surface | Light Mode | Dark Mode |
|---|---|---|
| Cursor preview strip background | `#F3F2EE` | `#16181E` |
| Wallpaper mockup card background | `#F4F4F6` | `#16181E` |
| Wallpaper mockup skeleton lines | `#CBD5E1` | `#334155` |

## Layout & Dimensions

| Token | Value | Notes |
|---|---|---|
| Default window size | `940 × 680 px` | Minimum `760 × 540 px` |
| Title bar height | `44 px` | Icon + title left, theme toggle + divider + min/max/close right |
| Window control button | `28 × 28 px` | Transparent at rest, `surface_alt` on hover (`danger` for close) |
| Title bar divider | `1 × 16 px` | `mx: 4px`, color `border`, separates theme toggle from window controls |
| Sidebar width | `212 px` | Fixed (`flex_shrink_0`), `px: 10px`, `py: 10px` |
| Content panel radius | `12 px` | Top-left corner only (`rounded_tl`) |
| Content padding | `22 px` | Outer scroll container, bottom spacer `48 px` |
| Setting card padding | `14 px` | `gap: 12px` between icon/text/control |
| Preview card padding | `12 px` | `gap: 10px` between header/preview/path/actions |
| Wallpaper preview height | `148 px` | `ObjectFit::Cover`, rounded `md` |
| Cursor preview strip height | `78 px` | Inner image `68 px`, `ObjectFit::Contain` |
| Dropdown width | `130–240 px min`, `340 px max` | `max_h: 280 px`, `p: 4px`, `Popover::appearance(false)` |
| Shortcut pill padding | `px: 8px`, `py: 3px` | `surface_alt` fill, `1px border` (`accent` when recording) |

## Spacing & Radii

| Scale | Value | Typical Usage |
|---|---|---|
| Micro gap | `2–4 px` | Title/subtitle stack, sidebar items, dropdown rows |
| Control gap | `6–8 px` | Inline buttons, swatches, icon+label pairs |
| Section gap | `10–16 px` | Cards within a page, header-to-content gap |
| Pill / control radius | `rounded_sm` / `rounded_md` | Buttons, nav items, shortcut pills, dropdown rows |
| Card / menu radius | `rounded_lg` | Setting cards, preview cards, popovers, hotkey group |
| Dev overlay radius | `rounded_xl` / `rounded_full` | Debug-only panel and floating button |

## Iconography Rules

- Library: `gpui-kit-assets` (Lucide SVG icons).
- Standard sizes: `12–13 px` window controls & inline actions, `14–16 px` nav/card-header icons, `18 px` setting-row icons.
- **Strictly prohibited:** Sparkle-style glyphs (`Sparkles`, star clusters, magic wands, or similar AI clichés).
- Semantic mapping:
  - Navigation: `Palette` (Personalization), `SlidersHorizontal` (Conditions), `Clock` (Schedule), `Keyboard` (Hotkeys), `FileCode` (Scripts), `Info` (About), `Settings` (Settings).
  - System areas: `Monitor`, `Layers`, `PanelTop`, `PanelBottom`, `Contrast`.
  - Controls: `Sun`, `Moon`, `Plus`, `X`, `Check`, `FolderOpen`, `Play`, `Pause`, `RefreshCw`, `Terminal`, `Minus`, `Square`, `Copy`.

## Text & Truncation Rules

- Language: English across all UI strings.
- Page headers: No subtitles beneath page titles; no bottom tray-status footers.
- Background service label: Use `"Background Service"` (never `"daemon"`), shown only in `About` with live RAM usage.
- Long user paths (wallpapers, script working directories): Truncate from the **left** (`truncate_path_left`) so filename and extension remain visible.
- Long scheme/script names: Truncate from the **right** (`truncate_text_end`).
- Every flex card containing user text must declare `min_w_0()` and `overflow_hidden()`.

## Accent Swatches

`#F97316`, `#EA580C`, `#F59E0B`, `#EAB308`, `#EF4444`, `#EC4899`, `#8B5CF6`, `#6366F1`, `#3B82F6`, `#0EA5E9`, `#10B981`, `#71717A`
