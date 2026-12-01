# Linux Compositor Host Requirements (Archive)

Date: 2026-12-01. Companion to `platform-limitations.md` §1.
Scope: only the already-verified matrix, reorganized per compositor. No new
session claims; no XEmbed fallback (X11-only, meaningless on Wayland).

## Roles: watcher versus host

Registration fails in exactly the three `ksni` shapes `tray_probe`
distinguishes: no session D-Bus (`Dbus`), no `StatusNotifierWatcher`
(`Watcher`), watcher present but no `StatusNotifierHost` attached
(`WontShow`). The watcher is the bus name the item registers against; the
host is the shell or panel that actually draws the icon and menu. Both must
exist before anything is visible. At runtime the service stays registered
and availability flips to `Unavailable` when the watcher goes away, then
re-registers when it returns — no application restart.

## Per-environment requirements

| Environment | Requirement | Expected behavior |
| ----------- | ----------- | ----------------- |
| KDE Plasma (Wayland/X11) | None; the shell hosts natively | Icon, `Activate` hint, `DBusMenu`, live status changes |
| GNOME Wayland/X11, no extension | Install/enable the AppIndicator extension | `Unavailable(NoStatusNotifierHost)`; the app keeps running |
| GNOME Wayland/X11 + AppIndicator | Extension enabled | Icon and menu; tooltip/attention rendering is host-dependent; shell restart re-registers without restart |
| Hyprland/Sway (wlroots) | A panel with an SNI host module, e.g. waybar `tray` | Icon and menu once the panel runs; without it, `Watcher` or `WontShow` |
| Headless / no session bus | A session D-Bus | `Unavailable(Native(session D-Bus unreachable…))` |
| Sandbox without bus forwarding | Forward the session bus | `Dbus` failure, which is not a missing extension |
| Sandbox without a well-known bus name | Probe with the nameless mode | Registration without owning a name; exercises the flatpak-shaped path |

## Diagnostics

The probe prints the session shape first (`XDG_SESSION_TYPE`,
`WAYLAND_DISPLAY`, `DBUS_SESSION_BUS_ADDRESS`), then the registration
outcome in the three shapes above, then the live signals: raw
`Activate`/`SecondaryActivate` coordinate hints (frequently `(0, 0)` on
Wayland), `Scroll`, the `DBusMenu` click, and watcher offline/online
transitions. The core crate maps the same failures onto availability
(`Dbus` to `Native`, `Watcher`/`WontShow` to `NoStatusNotifierHost`) and
never blocks startup. So the triage order stays: probe first for the
environment, crate behavior second.

## Non-goals

No XEmbed fallback and no client-side `gtk/qt` popup. Either would only
cover the no-host case with an icon the shell does not draw or a menu
anchored at an unreliable hint, at the cost of heavy toolkit dependencies
against the framework-free core.
