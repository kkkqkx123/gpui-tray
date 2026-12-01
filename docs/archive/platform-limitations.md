# Tray — Platform Limitations (Archive)

Date: 2026-12-01. Companion to the platform table in `README.md`.
This document records the limitations that are by design or imposed by the
platform, so applications and reviewers know what to expect before filing
an issue. It replaces `linux-wayland-limitations.md`, keeping its Linux
record intact and adding the Windows, macOS, and fallback contracts.

## 1. Linux: Wayland has no tray protocol; SNI is the only path

The Linux backend is `ksni` — the freedesktop/KDE **StatusNotifierItem**
(SNI) + **DBusMenu** specifications served on the session D-Bus. The Wayland
core protocol defines no system tray, and compositors refuse privileged
status-area protocols. SNI over D-Bus is therefore not one option among many
— it *is* the Linux/Wayland tray mechanism, used identically under X11.

- The icon and the menu are rendered by the host process (the shell or a
  panel), never by this application. Colors, theme adaptation, ordering and
  click routing are the host's choices. No XEmbed fallback is provided:
  XEmbed is X11-only and meaningless on Wayland.
- The tray is unavailable until a `org.kde.StatusNotifierWatcher` appears on
  the session bus, and unusable for display until a host registers with it.
  KDE Plasma hosts natively; GNOME needs the AppIndicator extension;
  Hyprland/Sway need a panel with an SNI module such as waybar `tray`;
  headless sessions have no bus at all. `Tray::availability()` reports this
  honestly (`Registering` → `Available` / `Unavailable`) and never blocks
  startup. `tray_probe` distinguishes no bus (`Dbus`), no watcher
  (`Watcher`), and watcher without host (`WontShow`); the per-compositor
  requirements behind those three shapes live in
  `docs/archive/linux-compositor-hosts.md`.
- The SNI `Activate` x/y pair is a hint, not an anchor. Many hosts —
  especially on Wayland — send `(0, 0)`, no monitor scale is ever reported
  so the scale factor is always the nominal `1.0`, and there is no icon
  rectangle query, so `Tray::rect()` returns `None` and event rects are
  always `None` on Linux.
- `Tray::show_menu()` returns `UnsupportedPlatform`: SNI has no open-menu
  signal. Menu contents rebuild from the snapshot on each host query; host
  re-read behavior for open menus varies. Accelerators map to DBusMenu
  shortcut strings; rendering, submenu depth, and icons-in-menu are
  host-dependent.
- `set_visible(false)` sets `Status::Passive`, which asks the host to
  de-emphasize; some hosts do not hide the icon. Use `Tray::remove()` for
  deterministic teardown. `request_attention(true)` sets
  `Status::NeedsAttention`; hosts render it however they like. Double
  clicks never arrive on Linux: two rapid clicks arrive as two `Activated`.
- Right clicks never arrive as events either: the host opens the DBusMenu
  instead. Only left (`Activate`) and middle (`SecondaryActivate`) clicks
  produce `TrayEvent::Activated`, with `TrayButton::Left` and
  `TrayButton::Middle` respectively.
- `MENU_ON_ACTIVATE` is an associated constant of the `ksni::Tray` trait,
  so the left-click behavior is baked into two concrete item types at
  registration. Changing it requires `remove()` + `new()`.
- `icon_name` resolves against the host's icon theme, not the application's
  assets. `TrayIcon::Bitmap` ships ARGB32 pixmaps instead; provide multiple
  sizes for host-side HiDPI picking. The templated flag is ignored on Linux.
- When the watcher disappears the service stays registered and availability
  flips to `Unavailable`; when it reappears the item re-registers without an
  application restart. The ksni service loop rides the thread-local async-io
  reactor, so the host bridge task must keep pumping.

## 2. Windows: accepted is not placed

The Windows backend drives `tray-icon` (`Shell_NotifyIcon` + native `HMENU`)
with process-global event handlers routed per tray id.

- `NIM_ADD` returning success means the shell accepted the registration, not
  that an icon is visible. The shell can swallow the first add, park the
  icon in the overflow, or lose it on an explorer restart. `TrayIcon::rect()`
  (`Shell_NotifyIconGetRect`) returning `None` is the exact registered-but-
  invisible state. Hiding and re-showing the icon (`NIM_MODIFY`) is the
  standard workaround for a swallowed first add; `tray_probe --renotify`
  exercises it.
- The backend reports `Available` once `NIM_ADD` succeeds synchronously, so
  startup-time callers do not observe a stale registering state. A later
  explorer restart still requires re-registration outside the current
  backend; the probe's rect polling is the diagnostic for it.
- Events arrive on the thread running the message pump. The bridge forwards
  clicks, double clicks, and menu activations; any other native notification
  is dropped rather than misrouted. Menu ids are prefixed with the tray id
  so the global handler routes to the owning runtime.
- Clicks carry the real button: left, right, and middle clicks all arrive
  as `TrayEvent::Activated` with the matching `TrayButton`, even when the
  native menu also pops up on right click. Watch them with
  `tray_matrix events` (prints `button=…`) or `tray_probe` (prints the raw
  `TrayIconEvent`, including its button field); `tray_demo` now logs
  `tray click: button=… state=…` for the same purpose.
- Icon input is RGBA bitmaps; named theme icons are unsupported and report
  `UnsupportedPlatform`. `show_menu` and `request_attention` are unsupported
  on Windows and report `UnsupportedPlatform` instead of silently succeeding.
- Accelerator display maps to `muda` modifiers; unmapped keys are dropped
  from the native menu rather than bound to a wrong key.

## 3. macOS: menu-bar item on the main thread

The macOS backend owns an `NSStatusItem` with an `NSMenu`. All AppKit calls
require the main thread; creation and every mutation return `WrongThread`
off-thread instead of dispatching implicitly.

- The status item lives in the system menu bar. There is no placement rect
  query; activation events carry position `(0, 0)` and no rectangle, so they
  must not anchor popups.
- Only the left button ever arrives as an event (`LeftMouseUp`); a
  right-click opens the attached `NSMenu` natively and produces no event.
- A missing status button or a failed `NSImage` build reports `Native` or
  `InvalidIcon`; an unknown named image reports `Native` instead of leaving
  the old icon in place.
- `show_menu` and `request_attention` are unsupported and report
  `UnsupportedPlatform`. Menu auto-enabling is turned off so application
  disabled states are not re-enabled by AppKit on open.
- Shutdown removes the status item deterministically; operations after
  `remove()` report `Closed`.

## 4. Fallback: unavailable is a state, not a failure

Platforms without a tray implementation use the null backend. It always
reports unavailable with `UnsupportedPlatform`, and every mutation reports
`Unavailable` instead of silently succeeding. Applications keep running;
`is_available()` gates tray-only paths.

## Verification matrix (manual, real sessions)

| Environment | Expect |
| ----------- | ------ |
| KDE Plasma Wayland | icon, left-click hint, DBusMenu, status changes live |
| GNOME Wayland, no extension | `Unavailable(NoStatusNotifierHost)`, app runs |
| GNOME Wayland + AppIndicator | icon and menu; tooltip/attention rendering host-dependent |
| Hyprland/Sway + waybar `tray` | icon and menu |
| GNOME Xorg, shell restart | icon disappears then returns without restart |
| Headless / no `DBUS_SESSION_BUS_ADDRESS` | `Unavailable(Native(session D-Bus unreachable…))` |
| Windows normal desktop | icon placed, `rect()` is `Some`, clicks and menu route |
| Windows right click | `Activated{button: Right}` plus the native menu popup |
| Linux right click | host opens the DBusMenu, no event arrives |
| macOS right click | opens the `NSMenu` natively, no event arrives |
| Windows first-add swallowed / overflow | `rect()` is `None` after add, re-show places it |
| Windows explorer restart | icon lost until re-registered; probe rect polling shows it |
| macOS menu bar | item visible, menu opens, off-thread calls report `WrongThread` |
| Unsupported platform | `Unavailable(UnsupportedPlatform)`, app runs |

`tray_probe` is the first diagnostic step for any case above (raw
protocol/environment, bypassing the crate). For crate-level behavior,
`tray_matrix` scripts one scenario per behavior documented here.
