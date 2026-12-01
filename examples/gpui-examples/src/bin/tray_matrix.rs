//! `tray_matrix`: scripted scenarios for real-session verification of the
//! tray backends (Linux SNI on Wayland/X11, macOS, Windows), one scenario per
//! known platform behavior, each printing timestamped transitions to stdout.
//!
//! ```sh
//! cargo run -p tray-gpui-examples --bin tray_matrix -- events
//! cargo run -p tray-gpui-examples --bin tray_matrix -- recovery --expect-flip 60
//! cargo run -p tray-gpui-examples --bin tray_matrix -- live-update --tick 3
//! cargo run -p tray-gpui-examples --bin tray_matrix -- left-menu
//! cargo run -p tray-gpui-examples --bin tray_matrix -- attention --tick 5
//! cargo run -p tray-gpui-examples --bin tray_matrix -- remove --hold 15
//! ```
//!
//! - `events`: every [`TrayEvent`] with the RAW activation hint — SNI hosts
//!   (especially on Wayland) may legitimately send `(0, 0)`.
//! - `recovery`: watch `AvailabilityChanged` while the tray host is toggled
//!   (GNOME extension, panel restart). `--expect-flip <secs>` exits 0 iff an
//!   `Unavailable → Available` flip is seen — the scripted regression for
//!   the `watcher_offline` keep-alive path.
//! - `live-update`: cycle tooltip → named icon → bitmap icon → title →
//!   `bind_menu` check state; the host must reflect each change.
//! - `left-menu`: `LeftClick::Menu` plus a `show_menu()` probe (expected
//!   `UnsupportedPlatform` on Linux: the shell owns the menu).
//! - `attention`: toggle `request_attention` (`Status::NeedsAttention` on
//!   SNI), rendering is host-dependent.
//! - `remove`: after `--hold` seconds remove the tray, then prove operations
//!   on a clone report `TrayError::Closed`.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use gpui_kit::*;
use tray_host_gpui::*;

actions!(tray_matrix, [ShowWindow, ToggleFlag, Quit]);

fn start() -> &'static Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now)
}

fn log(args: std::fmt::Arguments<'_>) {
    println!("t={:6.1}s {}", start().elapsed().as_secs_f64(), args);
}

macro_rules! log {
    ($($a:tt)*) => { log(format_args!($($a)*)) };
}

/// Keeps menu/event subscriptions alive for the app lifetime; dropping a
/// [`Subscription`] would unsubscribe.
struct Keep(Mutex<Vec<Subscription>>);
impl gpui::Global for Keep {}

fn keep(cx: &mut App, sub: Subscription) {
    cx.global::<Keep>().0.lock().unwrap().push(sub);
}

/// State behind `bind_menu` in the live-update scenario.
#[derive(Default)]
struct FlagState {
    checked: bool,
}

struct FlagHolder(Entity<FlagState>);
impl gpui::Global for FlagHolder {}

/// Solid circle bitmaps at 16 and 32 px (scale 1 each); the SNI host picks
/// the best fit. Deliberately no scale>1 variants.
fn bitmap_icon() -> TrayIcon {
    let make = |size: u32| {
        let mut rgba = Vec::with_capacity((size * size * 4) as usize);
        let r = size as f32 / 2.0;
        for y in 0..size {
            for x in 0..size {
                let dx = x as f32 - r + 0.5;
                let dy = y as f32 - r + 0.5;
                let a = if dx * dx + dy * dy <= r * r { 255 } else { 0 };
                rgba.extend_from_slice(&[80u8, 160, 255, a]);
            }
        }
        TrayIconImage::new(size, size, 1, rgba).expect("icon image")
    };
    TrayIcon::Bitmap(
        TrayIconBitmap::builder()
            .with_image(make(16))
            .with_image(make(32))
            .build(),
    )
}

fn named_icon() -> TrayIcon {
    TrayIcon::Named(TrayIconName::new("audio-volume-high"))
}

fn options(id: &str, left: LeftClick) -> TrayOptions {
    TrayOptions::builder(id)
        .with_left_click(left)
        .with_tooltip("tray_matrix")
        .with_icon(bitmap_icon())
        .build()
}

fn print_instructions(lines: &[&str]) {
    println!("--- what to check ---");
    for l in lines {
        println!("  {l}");
    }
}

/// Register the shared quit action and print the current availability.
fn baseline(cx: &mut App, tray: &Tray) {
    cx.on_action(|_: &Quit, cx| cx.quit());
    log!("availability now: {:?}", tray.availability());
}

// ---------------------------------------------------------------------------
// Scenarios
// ---------------------------------------------------------------------------

fn scenario_events(cx: &mut App) {
    let tray = Tray::new(
        cx,
        options(
            "com.example.tray-matrix.events",
            LeftClick::Action(Arc::new(ShowWindow)),
        ),
    )
    .expect("tray");
    tray.set_menu(
        cx,
        tray_menu(|m| {
            m.action(ShowWindow, "Show Window (action)");
            m.separator();
            m.submenu("Nested", |s| {
                s.action(Quit, "Quit (submenu)");
            });
            m.separator();
            m.action(Quit, "Quit");
        }),
    )
    .expect("menu");
    let sub = tray.on_event(cx, |ev, _cx| match &ev {
        TrayEvent::Activated {
            button,
            position,
            rect,
            ..
        } => {
            log!(
                "Activated button={:?} raw=({}, {}) scale={} rect={:?}",
                button,
                position.x(),
                position.y(),
                position.scale_factor(),
                rect
            );
        }
        other => log!("event {other:?}"),
    });
    keep(cx, sub);
    cx.on_action(|_: &ShowWindow, _cx| log!("ShowWindow action dispatched"));
    baseline(cx, &tray);
    print_instructions(&[
        "left/middle click, scroll, open the menu: each stdout line is one \
         TrayEvent with the RAW host hint — (0,0) is normal on many Wayland \
         hosts (docs/archive/linux-wayland-limitations.md)",
        "two rapid left clicks must produce two Activated lines (SNI has no \
         double-click signal)",
        "menu items must dispatch, submenu entries included",
    ]);
}

fn scenario_recovery(cx: &mut App, expect_flip_secs: Option<u64>) {
    let flip_seen = Arc::new(AtomicBool::new(false));
    let prev: Arc<Mutex<Option<TrayAvailability>>> = Arc::new(Mutex::new(None));
    let tray = Tray::new(
        cx,
        options("com.example.tray-matrix.recovery", LeftClick::Menu),
    )
    .expect("tray");
    tray.set_menu(
        cx,
        tray_menu(|m| {
            m.action(Quit, "Quit");
        }),
    )
    .expect("menu");
    let seen = flip_seen.clone();
    let tracker = prev.clone();
    let sub = tray.on_event(cx, move |ev, _cx| {
        if let TrayEvent::AvailabilityChanged { availability } = &ev {
            let old = tracker.lock().unwrap().replace(availability.clone());
            log!("availability {old:?} -> {availability:?}");
            if matches!(old, Some(TrayAvailability::Unavailable(_)))
                && matches!(availability, TrayAvailability::Available)
            {
                seen.store(true, Ordering::SeqCst);
                log!("FLIP Unavailable -> Available observed (icon should be back)");
            }
        }
    });
    keep(cx, sub);
    *prev.lock().unwrap() = Some(tray.availability());
    baseline(cx, &tray);
    print_instructions(&[
        "GNOME: disable + re-enable the AppIndicator extension; on Xorg \
         also Alt-F2 r restarts the shell",
        "KDE: quit + restart plasmashell or the panel",
        "wlroots: stop + start the tray host (e.g. waybar)",
        "expect: Unavailable(...) then Available, and the icon back WITHOUT \
         restarting this app (the watcher_offline keep-alive path)",
    ]);
    if let Some(secs) = expect_flip_secs {
        let seen = flip_seen;
        cx.spawn(async move |cx| {
            cx.background_executor()
                .timer(Duration::from_secs(secs))
                .await;
            let ok = seen.load(Ordering::SeqCst);
            let _ = cx.update(|_cx| {
                if ok {
                    println!("RECOVERY PASS: flip observed within {secs}s");
                } else {
                    println!("RECOVERY FAIL: no Unavailable->Available flip within {secs}s");
                }
            });
            std::process::exit(if ok { 0 } else { 1 });
        })
        .detach();
    }
}

fn scenario_live_update(cx: &mut App, tick: u64) {
    let tray = Tray::new(
        cx,
        options("com.example.tray-matrix.live-update", LeftClick::Menu),
    )
    .expect("tray");
    let flag = cx.new(|_cx| FlagState::default());
    cx.set_global(FlagHolder(flag.clone()));
    let bind = tray.bind_menu(cx, flag, |state, _cx| {
        tray_menu(|m| {
            m.check(state.checked, ToggleFlag, "Flag (bind_menu)");
            m.separator();
            m.action(Quit, "Quit");
        })
    });
    keep(cx, bind);
    cx.on_action(|_: &ToggleFlag, cx| {
        let holder = cx.global::<FlagHolder>();
        let flag = holder.0.clone();
        flag.update(cx, |s, cx| {
            s.checked = !s.checked;
            cx.notify();
        });
    });
    baseline(cx, &tray);
    let step = Arc::new(AtomicU32::new(0));
    let cycle_tray = tray.clone();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(tick))
                .await;
            let n = step.fetch_add(1, Ordering::SeqCst);
            let _ = cx.update(|cx| match n % 5 {
                0 => {
                    let r = cycle_tray.set_tooltip(cx, Some(format!("tooltip A ({n})")));
                    log!("set_tooltip A -> {r:?} (hover the icon)");
                }
                1 => {
                    let r = cycle_tray.set_icon(cx, Some(named_icon()));
                    log!("set_icon named \"audio-volume-high\" -> {r:?} (resolved by the HOST's theme)");
                }
                2 => {
                    let r = cycle_tray.set_icon(cx, Some(bitmap_icon()));
                    log!("set_icon 16+32 bitmap -> {r:?} (exact pixels, theme-free)");
                }
                3 => {
                    let r = cycle_tray.set_title(cx, Some(format!("title-{n}")));
                    log!("set_title -> {r:?} (renders only on hosts showing item titles)");
                }
                _ => {
                    let holder = cx.global::<FlagHolder>();
                    let flag = holder.0.clone();
                    flag.update(cx, |s, cx| {
                        s.checked = !s.checked;
                        cx.notify();
                    });
                    log!("bind_menu check state toggled (open the menu; it must follow)");
                }
            });
        }
    })
    .detach();
    print_instructions(&[
        "watch the icon for ~30s: tooltip, icon swaps and title must update \
         live; an ALREADY-OPEN menu may only refresh on reopen, per host",
        "if the named icon goes blank but the bitmap returns, the host \
         cannot resolve the theme name (expected on stripped themes)",
    ]);
}

fn scenario_left_menu(cx: &mut App) {
    let tray = Tray::new(
        cx,
        options("com.example.tray-matrix.left-menu", LeftClick::Menu),
    )
    .expect("tray");
    tray.set_menu(
        cx,
        tray_menu(|m| {
            m.action(ShowWindow, "Show Window");
            m.separator();
            m.action(Quit, "Quit");
        }),
    )
    .expect("menu");
    let sub = tray.on_event(cx, |ev, _cx| log!("event {ev:?}"));
    keep(cx, sub);
    cx.on_action(|_: &ShowWindow, _cx| log!("ShowWindow dispatched"));
    let probe = tray.clone();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(Duration::from_secs(2)).await;
        let r = cx.update(|cx| probe.show_menu(cx));
        log!("show_menu() -> {r:?}");
    })
    .detach();
    baseline(cx, &tray);
    print_instructions(&[
        "left click must open the menu via the SHELL; spec-following hosts \
         send no Activated when menu-on-activate is set",
        "the show_menu() probe above is expected to print \
         Err(UnsupportedPlatform) on Linux — the menu lives inside the host \
         process; SNI has no server->host open signal",
        "hosts that ignore menu-on-activate DO send Activated; either is \
         compliant",
    ]);
}

fn scenario_attention(cx: &mut App, tick: u64) {
    let tray = Tray::new(
        cx,
        options("com.example.tray-matrix.attention", LeftClick::Menu),
    )
    .expect("tray");
    tray.set_menu(
        cx,
        tray_menu(|m| {
            m.action(Quit, "Quit");
        }),
    )
    .expect("menu");
    baseline(cx, &tray);
    let on = Arc::new(AtomicBool::new(false));
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(tick))
                .await;
            let next = !on.load(Ordering::SeqCst);
            on.store(next, Ordering::SeqCst);
            let _ = cx.update(|cx| {
                let r = tray.request_attention(cx, next);
                log!("request_attention({next}) -> {r:?}");
            });
        }
    })
    .detach();
    print_instructions(&[
        "watch the icon: KDE highlights NeedsAttention; GNOME's extension \
         varies, possibly nothing visible — all compliant (limitations §6)",
    ]);
}

fn scenario_remove(cx: &mut App, hold: u64) {
    let tray = Tray::new(
        cx,
        options("com.example.tray-matrix.remove", LeftClick::Menu),
    )
    .expect("tray");
    tray.set_menu(
        cx,
        tray_menu(|m| {
            m.action(Quit, "Quit");
        }),
    )
    .expect("menu");
    baseline(cx, &tray);
    let spare = tray.clone();
    let closed_ok = Arc::new(AtomicBool::new(false));
    let seen = closed_ok.clone();
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(hold))
            .await;
        let _ = cx.update(|cx| {
            tray.remove(cx);
            log!("remove() called — the native icon must disappear NOW");
            let r = spare.set_tooltip(cx, Some("after remove".into()));
            log!("set_tooltip on clone after remove -> {r:?} (expect Err(Closed))");
            if matches!(r, Err(TrayError::Closed)) {
                seen.store(true, Ordering::SeqCst);
            }
        });
        // Leave a short window for the human to see the icon gone.
        cx.background_executor()
            .timer(Duration::from_secs(hold.clamp(2, 5)))
            .await;
        let ok = seen.load(Ordering::SeqCst);
        let _ = cx.update(|_cx| {
            if ok {
                println!("REMOVE PASS: icon gone and clone reports Closed");
            } else {
                println!("REMOVE FAIL: clone did not report TrayError::Closed");
            }
        });
        std::process::exit(if ok { 0 } else { 1 });
    })
    .detach();
    print_instructions(&[
        "verify the icon PHYSICALLY vanishes at remove(): that is the \
         deterministic removal set_visible(false)/Passive cannot promise",
    ]);
}

// ---------------------------------------------------------------------------

fn main() {
    let mut argv = std::env::args().skip(1);
    let scenario = argv.next().unwrap_or_else(|| {
        println!(
            "usage: tray_matrix <events|recovery|live-update|left-menu|attention|remove> [flags]\n\
             flags: --expect-flip <secs> (recovery), --tick <secs> (live-update/attention), \
             --hold <secs> (remove)"
        );
        std::process::exit(2);
    });
    let mut expect_flip: Option<u64> = None;
    let mut tick: u64 = 3;
    let mut hold: u64 = 15;
    let args: Vec<String> = argv.collect();
    let mut i = 0;
    while i + 1 < args.len() {
        match args[i].as_str() {
            "--expect-flip" => expect_flip = args[i + 1].parse().ok(),
            "--tick" => tick = args[i + 1].parse().unwrap_or(tick),
            "--hold" => hold = args[i + 1].parse().unwrap_or(hold),
            _ => {}
        }
        i += 2;
    }

    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        cx.set_global(Keep(Mutex::new(Vec::new())));
        log!("[{scenario}] starting");
        match scenario.as_str() {
            "events" => scenario_events(cx),
            "recovery" => scenario_recovery(cx, expect_flip),
            "live-update" => scenario_live_update(cx, tick),
            "left-menu" => scenario_left_menu(cx),
            "attention" => scenario_attention(cx, tick),
            "remove" => scenario_remove(cx, hold),
            other => {
                eprintln!("unknown scenario {other:?}");
                std::process::exit(2);
            }
        }
    });
}
