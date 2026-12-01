//! Framework-free system tray / menu-bar icon model and platform backends.
//!
//! This crate owns the parts of the tray that do not depend on any UI
//! framework: the event, icon, menu and option data model, the menu
//! resolution that validates an authored menu into a render snapshot, the
//! runtime shared state, and the native platform backends (Linux `ksni`,
//! macOS `NSStatusItem`, Windows `Shell_NotifyIcon`).
//!
//! Framework adapters live in sibling crates (for example
//! `tray-host-gpui`): a backend reports native events into the channel the
//! host hands to [`platform::PlatformTrayBackend::create`], and the host
//! pumps that channel on its own event loop to dispatch actions, run
//! callbacks and notify subscribers.

pub mod backend;
pub mod error;
pub mod event;
pub mod icon;
pub mod menu;
pub mod options;
pub mod platform;
pub mod runtime;

pub use backend::TrayBackend;
pub use error::{TrayAvailability, TrayError, TrayUnavailableReason};
pub use event::{
    TrayButton, TrayButtonState, TrayEvent, TrayPoint, TrayRect, TrayScrollOrientation, TraySize,
};
pub use icon::{TrayIcon, TrayIconBitmap, TrayIconBitmapBuilder, TrayIconImage, TrayIconName};
pub use menu::{
    ResolvedEntry, ResolvedItem, ResolvedMenu, ResolvedSubmenu, TrayAccelerator, TrayEntry,
    TrayItem, TrayItemBuilder, TrayItemId, TrayMenu, TrayMenuBuilder, TrayModifiers, TraySubmenu,
    resolve_menu,
};
pub use options::{LeftClick, TrayId, TrayOptions, TrayOptionsBuilder};
pub use platform::{PlatformDriver, PlatformTrayBackend};
