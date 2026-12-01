//! Minimal tray probe: bypasses tray-host-gpui entirely to isolate platform tray
//! failures from the tray crate's own bridging.
//!
//! On Windows the probe drives `tray-icon` (`Shell_NotifyIcon`):
//!
//! ```sh
//! cargo run -p tray_probe               # plain registration, 30s pump
//! cargo run -p tray_probe -- 10         # 10s variant
//! cargo run -p tray_probe -- 30 --renotify
//! cargo run -p tray_probe -- 15 --full          # all tray-host-gpui builder suspects
//! cargo run -p tray_probe -- 15 --menu         # only the muda menu attach
//! ```
//!
//! Every few seconds it reads `TrayIcon::rect()` (a
//! `Shell_NotifyIconGetRect` query): `None` means the shell accepted
//! `NIM_ADD` but has not actually placed the icon anywhere — the exact
//! "registered but invisible" state observed with tray-host-gpui. `--renotify`
//! then hides and re-shows the icon (`NIM_MODIFY`), the standard workaround
//! for a swallowed first `NIM_ADD`.
//!
//! Coordinate semantics: activation positions are display-server hints and
//! must never anchor popups — many Wayland hosts report `(0, 0)`; the icon
//! rectangle is `None` on Linux and macOS and queryable only on Windows,
//! where it doubles as the visibility signal.
//!
//! On Linux the probe drives `ksni` (StatusNotifierItem over the session
//! D-Bus — the same path tray-host-gpui uses on Wayland and X11 alike):
//!
//! ```sh
//! cargo run -p tray_probe               # register, pump host signals for 30s
//! cargo run -p tray_probe -- 10         # 10s variant
//! cargo run -p tray_probe -- 15 --nameless   # no well-known bus name (flatpak sandbox)
//! ```
//!
//! It reports which of the three ksni registration failures applies (no
//! session D-Bus, no StatusNotifierWatcher, or watcher without a host), then
//! logs every signal the host sends: `Activate`/`SecondaryActivate` with the
//! raw screen-coordinate hint (many hosts — especially on Wayland — send
//! `(0, 0)`), `Scroll`, the DBusMenu item click, and the watcher
//! offline/online transitions.

use std::time::{Duration, Instant};

#[cfg(target_os = "windows")]
mod probe {
    use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, PeekMessageW, PM_REMOVE, TranslateMessage, MSG,
    };

    use super::{Duration, Instant};

    pub fn run(seconds: u64, renotify: bool, menu: bool, id: bool, left_off: bool, template: bool) {
        TrayIconEvent::set_event_handler(Some(|event| {
            println!("probe event: {event:?}");
        }));
        if menu {
            tray_icon::menu::MenuEvent::set_event_handler(Some(|event| {
                println!("probe menu event: {event:?}");
            }));
        }

        // 32x32 solid blue, opaque — the same pixel recipe the lifecycle demo
        // uses.
        let mut rgba = Vec::with_capacity(32 * 32 * 4);
        for _ in 0..32 * 32 {
            rgba.extend_from_slice(&[80u8, 160, 255, 255]);
        }
        let icon = Icon::from_rgba(rgba, 32, 32).expect("icon");

        let mut builder = TrayIconBuilder::new().with_icon(icon).with_tooltip("tray-host-gpui probe");
        // Suspect flags mirroring tray-host-gpui's create_backend builder chain.
        if id {
            builder = builder.with_id("probe.tray");
        }
        if menu {
            builder = builder.with_menu(Box::new(tray_icon::menu::Menu::new()));
        }
        if left_off {
            builder = builder.with_menu_on_left_click(false);
        }
        if template {
            builder = builder.with_icon_as_template(false);
        }
        let tray = builder
            .build()
            .expect("probe: Shell_NotifyIconW(NIM_ADD) failed");

        println!("probe: NIM_ADD returned success; check the tray (expand ^) for 'tray-host-gpui probe'.");
        // First-add placement judgment — the same one-shot query the library
        // performs: `Some` = placed (`Available`), `None` = accepted only
        // (`Registering`, the swallowed first add). The periodic polling below
        // stays the judgment basis for placement changes; `--renotify` is the
        // manual re-show workaround. To verify explorer-restart recovery,
        // restart explorer.exe: tray-icon re-registers on the `TaskbarCreated`
        // broadcast and the rect polling turns `Some` again.
        match tray.rect() {
            Some(rect) => println!("probe initial placement: placed ({rect:?})"),
            None => println!(
                "probe initial placement: accepted but not placed (rect unqueryable); \
                 try --renotify to hide and re-show"
            ),
        }
        println!("probe: pumping messages for {seconds}s; printing TrayIcon::rect() every 3s.");

        let start = Instant::now();
        let deadline = Duration::from_secs(seconds);
        let mut next_report = Duration::from_secs(3);
        let mut renotified = false;
        let mut msg = MSG::default();
        unsafe {
            loop {
                let now = start.elapsed();
                if now >= deadline {
                    break;
                }
                if now >= next_report {
                    next_report += Duration::from_secs(3);
                    match tray.rect() {
                        Some(rect) => println!("probe t={now:?} rect=Some({rect:?})"),
                        None => println!("probe t={now:?} rect=None (shell has not placed the icon)"),
                    }
                    if renotify && !renotified {
                        println!("probe: renotify (set_visible false -> true)");
                        let _ = tray.set_visible(false);
                        let _ = tray.set_visible(true);
                        renotified = true;
                    }
                }
                // Pump this thread's messages so the hidden tray window stays
                // responsive — this is the half tray-host-gpui relies on gpui for.
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        // `tray` drops here: `TrayIcon::drop` sends `NIM_DELETE`, so the
        // probe never leaves a dead registration behind.
    }
}

#[cfg(target_os = "linux")]
mod probe {
    use super::{Duration, Instant};

    use ksni::menu::{MenuItem, StandardItem};
    use ksni::{Icon, OfflineReason, Orientation, ToolTip, Tray, TrayMethods};

    /// A StatusNotifierItem with no GPUI in sight. Left click must deliver
    /// `Activate` (not open the menu) so the raw coordinate hint is visible.
    struct ProbeTray;

    impl Tray for ProbeTray {
        const MENU_ON_ACTIVATE: bool = false;

        fn id(&self) -> String {
            "tray-host-gpui.probe".to_string()
        }

        fn title(&self) -> String {
            "tray-host-gpui probe".to_string()
        }

        fn icon_name(&self) -> String {
            String::new() // force the host to use the pixmap below
        }

        fn icon_pixmap(&self) -> Vec<Icon> {
            // 32x32 opaque blue, ARGB32 in network byte order ([a, r, g, b]) —
            // the same pixel recipe the Windows branch uses.
            let mut data = Vec::with_capacity(32 * 32 * 4);
            for _ in 0..32 * 32 {
                data.extend_from_slice(&[255u8, 80, 160, 255]);
            }
            vec![Icon {
                width: 32,
                height: 32,
                data,
            }]
        }

        fn tool_tip(&self) -> ToolTip {
            ToolTip {
                icon_name: String::new(),
                icon_pixmap: Vec::new(),
                title: "tray-host-gpui probe".to_string(),
                description: "tray_probe example".to_string(),
            }
        }

        fn menu(&self) -> Vec<MenuItem<Self>> {
            let mut item = StandardItem::default();
            item.label = "Probe menu item".to_string();
            item.enabled = true;
            item.activate = Box::new(|_| println!("probe event: DBusMenu item clicked"));
            vec![MenuItem::Standard(item)]
        }

        fn activate(&mut self, x: i32, y: i32) {
            println!(
                "probe event: Activate({x}, {y}) — the SNI spec makes this a hint; \
                 many hosts (especially on Wayland) send (0, 0)"
            );
        }

        fn secondary_activate(&mut self, x: i32, y: i32) {
            println!("probe event: SecondaryActivate({x}, {y})");
        }

        fn scroll(&mut self, delta: i32, orientation: Orientation) {
            println!("probe event: Scroll({delta}, {orientation:?})");
        }

        fn watcher_offline(&self, reason: OfflineReason) -> bool {
            println!(
                "probe event: watcher offline ({reason:?}) — staying registered; \
                 the icon re-registers when the host returns"
            );
            // ksni contract: `false` closes the service for good.
            true
        }

        fn watcher_online(&self) {
            println!("probe event: watcher online again — item re-registered");
        }
    }

    fn env_or_unset(name: &str) -> String {
        match std::env::var(name) {
            Ok(v) if !v.is_empty() => format!("{name}=set"),
            _ => format!("{name}=unset"),
        }
    }

    pub fn run(seconds: u64, nameless: bool) {
        println!(
            "probe env: {} | {} | {}",
            env_or_unset("XDG_SESSION_TYPE"),
            env_or_unset("WAYLAND_DISPLAY"),
            env_or_unset("DBUS_SESSION_BUS_ADDRESS"),
        );
        async_io::block_on(async move {
            // ksni detaches its service loop onto the thread-local async-io
            // reactor, so block_on must wrap the whole run, not just the
            // registration.
            let spawned = if nameless {
                ProbeTray.disable_dbus_name(true).spawn().await
            } else {
                ProbeTray.spawn().await
            };
            match spawned {
                Ok(handle) => {
                    println!(
                        "probe: registered ({nameless_mode}); watch the tray host for \
                         'tray-host-gpui probe' for {seconds}s — left/middle click, scroll, \
                         and open the menu to exercise the signals.",
                        nameless_mode = if nameless {
                            "without a well-known bus name"
                        } else {
                            "with a well-known bus name"
                        }
                    );
                    let start = Instant::now();
                    while start.elapsed() < Duration::from_secs(seconds) {
                        async_io::Timer::after(Duration::from_secs(1)).await;
                        if handle.is_closed() {
                            println!(
                                "probe t={:?} service stopped (connection closed)",
                                start.elapsed()
                            );
                            return;
                        }
                        if start.elapsed().as_secs() % 3 == 0 {
                            println!("probe t={:?} alive", start.elapsed());
                        }
                    }
                    handle.shutdown().await;
                    println!("probe: shut down after {seconds}s.");
                }
                Err(e) => match e {
                    ksni::Error::Dbus(_) => println!(
                        "probe: FAILED — session D-Bus unreachable: {e}\n\
                         (no bus at all, or a sandbox that does not forward one — \
                         NOT a missing AppIndicator extension)"
                    ),
                    ksni::Error::Watcher(_) => println!(
                        "probe: FAILED — no StatusNotifierWatcher accepted the item: {e}\n\
                         (on GNOME enable the AppIndicator extension; on wlroots \
                         compositors run a panel with an SNI host, e.g. waybar)"
                    ),
                    ksni::Error::WontShow => println!(
                        "probe: registered, but the watcher reports no StatusNotifierHost \
                         yet (a watcher exists; no host has attached)"
                    ),
                    other => println!("probe: FAILED: {other:?}"),
                },
            }
        });
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let seconds = args.next().and_then(|v| v.parse().ok()).unwrap_or(30u64);
    let flags: Vec<String> = args.collect();
    let has = |f: &str| flags.iter().any(|a| a == f);
    let renotify = has("--renotify");
    let menu = has("--menu");
    let id = has("--id");
    let left_off = has("--left-off");
    let template = has("--template");
    let nameless = has("--nameless");
    let (menu, id, left_off, template) = if has("--full") {
        (true, true, true, true)
    } else {
        (menu, id, left_off, template)
    };

    #[cfg(target_os = "windows")]
    {
        let _ = &nameless;
        probe::run(seconds, renotify, menu, id, left_off, template);
    }
    #[cfg(target_os = "linux")]
    {
        let _ = (renotify, menu, id, left_off, template);
        probe::run(seconds, nameless);
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = (seconds, renotify, menu, id, left_off, template, nameless);
        println!("tray_probe is Windows- and Linux-only");
    }
    println!("probe: done.");
}
