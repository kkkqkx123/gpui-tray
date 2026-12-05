[English](README.md) | 简体中文

# tray

System tray / menu-bar icon support, split into a framework-free core and
thin host adapters.

- One API for macOS, Windows and Linux: native menus on every platform
  (`DBusMenu` on Linux, `NSMenu` on macOS, `HMENU` on Windows).
- `tray-core`: no UI framework dependency. It owns the event, icon, menu
  and option data model, menu resolution and the native platform backends.
  A backend reports native events into a channel the host provides; the host
  pumps that channel on its own event loop.
- `tray-host-gpui`: the GPUI adapter. Menu items carry a GPUI `Action`
  (dispatched through the normal action pipeline) or a plain callback, so a
  tray menu behaves like the application menu and the keybinding paths
  already in GPUI. Every operation takes the selected GPUI flavor's
  `gpui::App`.
- The tray never blocks startup. When the platform has no usable tray (GNOME
  without the AppIndicator extension, for instance), `Tray::is_available()`
  returns `false` and the application runs normally.

## Usage

```toml
[dependencies]
gpui-kit = "0.8"
tray-host-gpui = { version = "0.1", default-features = false, features = ["gpui-kit"] }
```

```rust
use gpui_kit::*;
use tray_host_gpui::*;

actions!(demo, [ShowWindow, Quit]);

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);

        let tray = Tray::new(
            cx,
            TrayOptions::builder("demo.tray")
                .with_left_click(LeftClick::Action(std::sync::Arc::new(ShowWindow)))
                .with_tooltip("Demo")
                .build(),
        )
        .expect("failed to create tray");
        tray.set_menu(cx, tray_menu(|m| {
            m.action(ShowWindow, "Show Window");
            m.separator();
            m.action(Quit, "Quit");
        }))
        .expect("failed to set menu");
    });
}
```

`Tray::new` must run on the GPUI thread, inside
`application().run(|cx| ..)`, like every other handle into application state.
The tray is `!Send`: the type enforces the main-thread constraint of the
native handles behind it. The left-click behavior is fixed at creation time
through `TrayOptions` — the Linux backend bakes it into the StatusNotifierItem
when it registers. After `remove()`, operations on any clone report
`TrayError::Closed`.

Framework-free programs use `tray-core` directly: build the options, create
the backend with [`tray_core::PlatformTrayBackend::create`], run the returned
driver on their own event loop, and dispatch the forwarded
[`tray_core::TrayEvent`]s themselves.

## Framework integration

The core owns the data model and the native backends; each host adds only
its framework wiring. The GPUI host takes the selected flavor's `gpui::App`
and pumps native events through bridge tasks, so no explicit pump is needed;
the egui host drains native events in a per-update pump that schedules its
own wakeup. Both handles are bound to their UI thread and report an
unavailable platform through availability instead of blocking startup. Only
GPUI and egui adapters are provided; other frameworks build on the core
directly with their own pump. Core and hosts hold no shared service, so
mixing layers stays consistent; removal is only needed when the icon itself
must go away.

## GPUI flavors (host crate only)

Select exactly one flavor, and select the one the application itself builds
against — the tray takes that flavor's `gpui::App` and dispatches that
flavor's `Action`. `tray-core` has no flavor: it depends on no UI framework
at all.

| Feature     | GPUI it binds to                    |
| ----------- | ----------------------------------- |
| `gpui-kit`  | GPUI Kit's snapshot (`gpui-pre`)    |
| `gpui-fast` | GPUI Fast (`gpui-fast`)             |

`gpui-kit` is the default. Choosing the other one means disabling the default
features:

```toml
tray-host-gpui = { version = "0.1", default-features = false, features = ["gpui-fast"] }
```

## Platform notes

| Platform | Backend                        | Left click                    | Menu           |
| -------- | ------------------------------ | ----------------------------- | -------------- |
| Linux    | `ksni` (StatusNotifierItem)    | menu / action, fixed at creation (`TrayOptions`) | `DBusMenu`     |
| macOS    | `objc2` `NSStatusItem`         | menu / action, fixed at creation (`TrayOptions`) | `NSMenu`        |
| Windows  | `tray-icon` (`Shell_NotifyIcon`) | menu / action, fixed at creation (`TrayOptions`) | `HMENU`         |

On Linux the desktop shell draws the menu, so the tray icon only appears when
the session provides a StatusNotifierItem host. The protocol rides the session
D-Bus, so the same code path serves Wayland and X11: KDE Plasma hosts the tray
natively; GNOME needs the AppIndicator extension; wlroots compositors
(Hyprland, Sway, …) need a panel shipping an SNI host, e.g. waybar's `tray`
module. When the host goes away (extension toggle, shell restart) the tray
reports `Unavailable` but stays registered — the icon re-registers when the
host is back, no application restart needed.

Platform contracts, expanded in
`docs/archive/platform-limitations.md`: on Linux the `position` is the
StatusNotifierItem activation *hint* — many hosts, especially on Wayland,
send `(0, 0)` — with nominal scale `1.0` and no icon rectangle
(`Tray::rect()` returns `None`); on Windows accepted is not placed
(`rect()` distinguishes it); on macOS activation carries no rectangle.
Activation positions are hints only and must never anchor popups.

### Desktop environment guide (Linux)

The `tray_probe` registration failures map one-to-one onto the session's
missing piece; details per compositor live in
`docs/archive/linux-compositor-hosts.md`:

| Environment | Requirement | Probe outcome |
| ----------- | ----------- | ------------- |
| KDE Plasma (Wayland/X11) | none — the shell hosts natively | registered, icon visible |
| GNOME without AppIndicator | enable the AppIndicator extension | `Watcher`/`WontShow` → `Unavailable(NoStatusNotifierHost)` |
| GNOME + AppIndicator | extension enabled | registered; tooltip/attention rendering is host-dependent |
| Hyprland / Sway (wlroots) | a panel with an SNI host (e.g. waybar `tray`) | registered once the panel runs, else `Watcher`/`WontShow` |
| Headless / no session bus | a session D-Bus | `Dbus` → `Unavailable(Native(...))` |
| Sandbox without bus forwarding | forward the session bus | `Dbus` failure — *not* a missing extension |

### Windows restoration and first-add placement

`tray-icon` re-registers the icon itself when the shell comes back (its
window procedure handles the `TaskbarCreated` broadcast), so no in-library
listener is needed; the rectangle cache refreshes on the next event. After a
`NIM_ADD` the library queries the icon rectangle once: queryable →
`Available`, not queryable → `Registering` ("accepted but not placed"). A
re-show (`set_visible(true)`) or the first rectangle-carrying event flips it
to `Available` — no periodic polling in the library; the probe's `--renotify`
keeps the manual re-show verification. Failing re-registration still reports
`Unavailable` rather than silent success.

## Examples

`examples/tray_demo` shows a tray icon with a native menu, a generated icon, a
tooltip and left-click wiring:

```bash
cargo run -p tray-gpui-examples --bin tray_demo
```

`examples/tray_probe` bypasses the tray crates (and GPUI) to isolate platform
failures: on Windows it probes `Shell_NotifyIcon` placement, on Linux it
registers a bare `StatusNotifierItem` and distinguishes the three registration
failure causes — no session D-Bus, no watcher, watcher without a host:

```bash
cargo run -p tray_probe
```

`examples/tray_matrix` runs scripted verification scenarios against the real
desktop session, one per platform behavior documented in
`docs/archive/platform-limitations.md` — event hints, watcher
offline/online recovery (`--expect-flip <secs>` exits non-zero when the
`Unavailable → Available` flip never happens), live `set_*`/`bind_menu`
updates, `LeftClick::Menu` + `show_menu()` probe, `request_attention`, and
deterministic `remove()`:

```bash
cargo run -p tray-gpui-examples --bin tray_matrix -- events
cargo run -p tray-gpui-examples --bin tray_matrix -- recovery --expect-flip 60
cargo run -p tray-gpui-examples --bin tray_matrix -- live-update --tick 3
cargo run -p tray-gpui-examples --bin tray_matrix -- left-menu
cargo run -p tray-gpui-examples --bin tray_matrix -- attention --tick 5
cargo run -p tray-gpui-examples --bin tray_matrix -- remove --hold 15
```

## License

Apache-2.0
