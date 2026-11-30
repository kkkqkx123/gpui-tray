[English](README.md) | 简体中文

# gpui-tray

System tray / menu-bar icon support for
[GPUI](https://github.com/zed-industries/zed) applications.

- One API for macOS, Windows and Linux; every operation takes the selected
  GPUI flavor's `gpui::App`.
- Menu items carry a GPUI `Action` (dispatched through the normal action
  pipeline) or a plain callback, so a tray menu behaves like the application
  menu and the keybinding paths already in GPUI.
- Native menus on every platform: `DBusMenu` on Linux, `NSMenu` on macOS and
  `HMENU` on Windows.
- The tray never blocks startup. When the platform has no usable tray (GNOME
  without the AppIndicator extension, for instance), `Tray::is_available()`
  returns `false` and the application runs normally.

## Usage

```toml
[dependencies]
gpui-kit = "0.8"
gpui-tray = { version = "0.1", default-features = false, features = ["gpui-kit"] }
```

```rust
use gpui_kit::*;
use gpui_tray::*;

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
when it registers.

## GPUI flavors

Select exactly one flavor, and select the one the application itself builds
against — the tray takes that flavor's `gpui::App` and dispatches that
flavor's `Action`.

| Feature     | GPUI it binds to                    |
| ----------- | ----------------------------------- |
| `gpui-kit`  | GPUI Kit's snapshot (`gpui-pre`)    |
| `gpui-fast` | GPUI Fast (`gpui-fast`)             |

`gpui-kit` is the default. Choosing the other one means disabling the default
features:

```toml
gpui-tray = { version = "0.1", default-features = false, features = ["gpui-fast"] }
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

Two Linux contract notes, expanded in
`docs/archive/linux-wayland-limitations.md`: the `position` carried by Linux
events is the StatusNotifierItem activation *hint* — many hosts, especially on
Wayland, send `(0, 0)` — and the scale factor there is always the nominal
`1.0`; the icon rectangle is never reported (`Tray::rect()` returns `None`).

## Examples

`examples/tray_demo` shows a tray icon with a native menu, a generated icon, a
tooltip and left-click wiring:

```bash
cargo run -p tray_demo
```

`examples/tray_probe` bypasses gpui-tray (and GPUI) to isolate platform
failures: on Windows it probes `Shell_NotifyIcon` placement, on Linux it
registers a bare `StatusNotifierItem` and distinguishes the three registration
failure causes — no session D-Bus, no watcher, watcher without a host:

```bash
cargo run -p tray_probe
```

`examples/tray_matrix` runs scripted verification scenarios against the real
desktop session, one per platform behavior documented in
`docs/archive/linux-wayland-limitations.md` — event hints, watcher
offline/online recovery (`--expect-flip <secs>` exits non-zero when the
`Unavailable → Available` flip never happens), live `set_*`/`bind_menu`
updates, `LeftClick::Menu` + `show_menu()` probe, `request_attention`, and
deterministic `remove()`:

```bash
cargo run -p tray_matrix -- events
cargo run -p tray_matrix -- recovery --expect-flip 60
cargo run -p tray_matrix -- live-update --tick 3
cargo run -p tray_matrix -- left-menu
cargo run -p tray_matrix -- attention --tick 5
cargo run -p tray_matrix -- remove --hold 15
```

## License

Apache-2.0
