//! CPUI host adapter for the framework-free tray core.
//!
//! The tray owns a native platform icon (Linux `DBusMenu`, macOS `NSMenu`,
//! Windows `HMENU`) through [`tray_core`]; this crate adds only the CPUI
//! wiring: menu actions triggered through the normal CPUI action pipeline,
//! callbacks that receive `&mut Ui`, and a per-frame pump that drains native
//! events.
//!
//! The core backend driver runs on a dedicated background thread and forwards
//! native events into a channel. A bridge thread moves them into a pending
//! queue and wakes the CPUI event loop, so a tray event arriving between
//! frames still prompts a redraw. Native threads only ever `send`; all
//! application callbacks, action triggers and subscribers run on the main
//! thread inside [`Tray::pump`], which the application calls once per CPUI
//! frame at the top of `App::ui`. Core and hosts hold no shared service, so
//! mixing layers stays consistent; removal is only needed when the icon
//! itself must go away.
//!
//! [`cpui::Action`] is `Copy + Eq + 'static` and not dyn-compatible, so an
//! action is captured into a closure at menu-build time and fired with
//! `Ui::trigger` during the pump — the same shape as the sibling
//! `global-hotkey-host-cpui` crate.
//!
//! # Example
//!
//! ```ignore
//! use cpui::*;
//! use tray_host_cpui::*;
//!
//! actions! {
//!     enum Command {
//!         ShowWindow = "show-window",
//!         Quit = "quit",
//!     }
//! }
//!
//! fn ui(&mut self, ui: &mut Ui) {
//!     // Call once per frame, at the top of App::ui.
//!     self.tray.pump(ui);
//!     if ui.action(Command::Quit) {
//!         ui.quit();
//!     }
//! }
//! ```

mod dispatch;
mod menu;
mod options;
mod tray;

pub use menu::{
    ActionTrigger, TrayItemBuilder, TrayMenu, TrayMenuBuilder, accelerator_from_cpui, tray_menu,
};
pub use options::{LeftClick, TrayOptions, TrayOptionsBuilder};
pub use tray::{Tray, TraySubscription};
pub use tray_core::{
    PlatformDriver, PlatformTrayBackend, ResolvedEntry, ResolvedItem, ResolvedMenu,
    ResolvedSubmenu, TrayAccelerator, TrayAvailability, TrayBackend, TrayButton, TrayButtonState,
    TrayError, TrayEvent, TrayIcon, TrayIconBitmap, TrayIconBitmapBuilder, TrayIconImage,
    TrayIconName, TrayId, TrayItemId, TrayModifiers, TrayPoint, TrayRect,
    TrayScrollOrientation, TraySize, TrayUnavailableReason,
};
