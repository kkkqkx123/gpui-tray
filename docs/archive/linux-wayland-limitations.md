# Linux / Wayland Tray — Known Limitations (Archive)

Date: 2026-11-30. Companion to the platform table in `README.md` and the Linux
design rationale in the gpui-kit repository at
`docs/plan/tray-linux-wayland.md`. The design record is in that file; this
document records the limitations that are **by design or imposed by the
platform**, so that applications and reviewers know what to expect before
filing an issue.

The Linux backend is `ksni` — the freedesktop/KDE **StatusNotifierItem**
(SNI) + **DBusMenu** specifications served on the session D-Bus. Everything
below follows from that one choice.

## 1. Wayland has no tray protocol; SNI is the only path

The Wayland core protocol defines no system tray, and compositors deliberately
refuse privileged status-area protocols. SNI over D-Bus is therefore not one
option among many — it *is* the Linux/Wayland tray mechanism, used identically
under X11. Consequences that cannot be engineered away inside this crate:

- **The icon and the menu are rendered by the host process** (the shell or a
  panel), never by this application. Colors, theme adaptation, ordering and
  click routing are the host's choices.
- **No XEmbed fallback is provided.** XEmbed (`tray-icon`'s libappindicator
  route aside) is X11-only and meaningless on Wayland; keeping a second path
  would double the state model for zero Wayland benefit.

## 2. Session must provide an SNI host

The tray is unavailable until a `org.kde.StatusNotifierWatcher` appears on the
session bus, and unusable for display until a host registers with it:

| Environment | Host status |
| ----------- | ----------- |
| KDE Plasma | native |
| GNOME | requires the AppIndicator extension (absent by default) |
| Hyprland / Sway / river / … | requires a panel with an SNI module (e.g. waybar `tray`) |
| headless / SSH without `DBUS_SESSION_BUS_ADDRESS` | no session bus at all |

`Tray::availability()` reports this honestly (`Registering` → `Available` /
`Unavailable(NoStatusNotifierHost | Native(…))`) and never blocks startup.
`examples/tray_probe` distinguishes the three registration failure classes —
no session bus (`Dbus`), no watcher (`Watcher`), watcher without host
(`WontShow`) — for triage.

A sandbox that blocks well-known bus names (flatpak) also fails at
`spawn()`: ksni's spec-violating `spawn_without_dbus_name()` workaround is not
currently exposed as an option.

## 3. Activation coordinates are a hint; no rectangle, no scale

The SNI spec defines the `Activate`/`SecondaryActivate` x/y pair as *"a hint to
the item where to show eventual windows"*. In practice:

- many hosts — especially on Wayland — send `(0, 0)`;
- the spec carries no monitor scale factor, so `TrayPoint::scale_factor()` is
  always the nominal `1.0` on Linux;
- there is no icon-rectangle query, so `Tray::rect()` returns `None` and the
  `rect` field on events is always `None`.

Treat Linux positions as "roughly where the click happened" — never as an
anchor for placing UI. The type-level documentation in `src/event.rs` states
this contract.

## 4. Menu behavior owned by the host

- `Tray::show_menu()` returns `UnsupportedPlatform`: SNI has no "open the menu"
  signal; the DBusMenu lives inside the host process.
- Menu contents are rebuilt from the snapshot on each host query; an already
  open menu applies property updates per the DBusMenu protocol, but hosts vary
  on whether a visible open menu re-reads immediately.
- Menu accelerators are mapped to the DBusMenu `shortcut` strings
  (`Control/Alt/Shift/Super` + key); rendering is host-dependent.
- Submenu depth and icon-in-menu support are host-dependent; the protocol
  allows them but e.g. GNOME's extension has historically varied.

## 5. Visibility and attention are advisory

- `set_visible(false)` sets `Status::Passive`. The spec asks the host to
  de-emphasize; some hosts do not hide the icon at all. For deterministic
  removal use `Tray::remove()` — availability is unaffected by visibility.
- `request_attention(true)` sets `Status::NeedsAttention`; hosts render this
  however they like (KDE: highlight; GNOME extension: partial or none).
- Double clicks never arrive on Linux: SNI has no double-click signal, so two
  rapid clicks arrive as two `TrayEvent::Activated`.

## 6. Left-click behavior is fixed at creation

`MENU_ON_ACTIVATE` is an associated constant of ksni's `Tray` trait; the
backend bakes the `LeftClick::Menu` vs `Action/None` choice into two concrete
item types at registration. Changing behavior requires `Tray::remove()` +
`Tray::new()`. This also means `LeftClick::Menu` paired with an empty menu
looks like a dead click on strict spec-following hosts.

## 7. Icons: theme names vs pixmaps

`icon_name` is resolved against the **host's** icon theme, not the
application's assets. A name that does not exist in the system theme renders as
a blank or fallback glyph on the host while working fine in-app.
`TrayIcon::Bitmap` avoids this by shipping ARGB32 pixmaps (`iiay` in the
spec); provide multiple sizes for host-side HiDPI picking. The `templated`
flag is a macOS concept and ignored on Linux.

## 8. Host lifecycle transitions

When the watcher disappears (shell restart, extension toggle), the service
stays registered and availability flips to `Unavailable`; when the watcher
reappears, ksni re-registers the item and availability returns to `Available`
without application action. (Historical note: until this change, the backend
returned `false` from `watcher_offline`, which per ksni's contract *shuts the
service down* — the icon would not come back. The current code returns `true`
to keep the service alive, as the old comment intended.)

## 9. Async runtime coupling

ksni's service loop is detached onto the thread-local async-io reactor created
by `spawn()`. The GPUI bridge task must keep driving the runtime (it does —
`run_bridge` awaits `recv_async` on the GPUI executor). The `tray_probe`
example documents the same requirement standalone: `async_io::block_on` must
wrap the *whole* pump loop, not just the registration.

## 10. What is intentionally *not* planned

- An in-app (GPUI-rendered) popup menu anchored at the icon: Wayland forbids
  self-positioned windows, and SNI provides no anchoring rectangle (§3).
- Per-platform feature flags beyond the two GPUI flavors: SNI is the single
  Linux path; a libappindicator/GTK route would conflict with GPUI's calloop
  event loop.

## Verification matrix (manual, real sessions)

| Environment | Expect |
| ----------- | ------ |
| KDE Plasma Wayland | icon, left-click hint, DBusMenu, status changes live |
| GNOME Wayland, no extension | `Unavailable(NoStatusNotifierHost)`, app runs |
| GNOME Wayland + AppIndicator | icon and menu; check tooltip/attention rendering |
| Hyprland/Sway + waybar `tray` | icon and menu |
| GNOME Xorg, restart shell (`Alt-F2 r`) | icon disappears then returns without restart |
| headless / no `DBUS_SESSION_BUS_ADDRESS` | `Unavailable(Native(session D-Bus unreachable…))` |

`cargo run -p tray_probe` is the first diagnostic step for any case above
(raw protocol/environment, bypassing the crate). For crate-level behavior,
`cargo run -p tray-gpui-examples --bin tray_matrix` scripts one scenario per limitation:

| Case | Scenario |
| ---- | -------- |
| §4 event routing, raw activation hint `(0,0)`, missing double-click | `tray_matrix events` |
| §8 host restart / extension toggle recovery | `tray_matrix recovery --expect-flip 60` (exit 0 iff the flip is seen) |
| §5 + §7 live `set_tooltip`/`set_icon`/`set_title`, `bind_menu` refresh | `tray_matrix live-update --tick 3` |
| §5 left-click menu ownership, `show_menu` probe | `tray_matrix left-menu` |
| §6 `NeedsAttention` rendering | `tray_matrix attention --tick 5` |
| §6 deterministic teardown, `Closed` after `remove()` | `tray_matrix remove --hold 15` |
