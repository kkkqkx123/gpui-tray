//! egui host adapter for the framework-free tray core.
//!
//! The tray owns a native platform icon (Linux `DBusMenu`, macOS `NSMenu`,
//! Windows `HMENU`) through [`tray_core`]; this crate adds only the egui
//! wiring: plain callbacks that run on the egui UI thread, a subscriber list,
//! and a per-frame pump that drains native events.
//!
//! The backend driver runs on a dedicated background thread. Native threads
//! only send events; all application callbacks run inside [`Tray::pump`],
//! which the application calls once per egui update. The pump schedules the
//! next wakeup itself, so events arriving between frames are observed on the
//! next frame without a resident polling thread. Core and hosts hold no shared
//! service, so mixing layers stays consistent; removal is only needed when the
//! icon itself must go away.

mod dispatch;
mod menu;
mod options;
mod tray;

pub use menu::{TrayMenu, TrayMenuBuilder, tray_menu};
pub use options::{TrayOptions, TrayOptionsBuilder};
pub use tray::{Tray, TraySubscription};
pub use tray_core::{
    PlatformDriver, PlatformTrayBackend, ResolvedEntry, ResolvedItem, ResolvedMenu,
    ResolvedSubmenu, TrayAccelerator, TrayAvailability, TrayBackend, TrayButton, TrayButtonState,
    TrayError, TrayEvent, TrayIcon, TrayIconBitmap, TrayIconBitmapBuilder, TrayIconImage,
    TrayIconName, TrayModifiers, TrayPoint, TrayRect, TrayScrollOrientation, TraySize, TrayId,
    TrayItemId, TrayUnavailableReason,
};
