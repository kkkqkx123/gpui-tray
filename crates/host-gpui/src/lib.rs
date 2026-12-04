//! GPUI host adapter for the framework-free tray core.
//!
//! The tray owns a native platform icon (Linux `DBusMenu`, macOS `NSMenu`,
//! Windows `HMENU`) through [`tray_core`]; this crate adds only the GPUI
//! wiring: menu actions dispatched through the normal GPUI action pipeline,
//! callbacks and subscriptions that run on the GPUI main thread, and the
//! bridge tasks that pump native events into dispatch.
//!
//! Select exactly one GPUI flavor: `gpui-kit` (GPUI Kit's `gpui-pre` types,
//! the default) or `gpui-fast` (GPUI Fast). Disable default features when
//! selecting the alternative. The selected flavor must be the same GPUI the
//! application itself builds against. Core and hosts hold no shared service,
//! so mixing layers stays consistent; removal is only needed when the icon
//! itself must go away.

#[cfg(all(feature = "gpui-kit", feature = "gpui-fast"))]
compile_error!(
    "features `gpui-kit` and `gpui-fast` are mutually exclusive; use default-features = false and select exactly one backend"
);

#[cfg(not(any(feature = "gpui-kit", feature = "gpui-fast")))]
compile_error!("enable exactly one of the `gpui-kit` or `gpui-fast` features");

// Both flavors arrive under a renamed dependency, so the selected one takes
// the name `gpui` here.
#[cfg(all(feature = "gpui-kit", not(feature = "gpui-fast")))]
extern crate gpui_kit_backend as gpui;
#[cfg(all(feature = "gpui-fast", not(feature = "gpui-kit")))]
extern crate gpui_fast_backend as gpui;

mod dispatch;
mod menu;
mod options;
mod tray;

pub use menu::{tray_menu, AnyAction, TrayItemBuilder, TrayMenu, TrayMenuBuilder};
pub use options::{LeftClick, TrayOptions, TrayOptionsBuilder};
pub use tray::Tray;
pub use tray_core::{
    PlatformDriver, PlatformTrayBackend, ResolvedEntry, ResolvedItem, ResolvedMenu,
    ResolvedSubmenu, TrayAccelerator, TrayAvailability, TrayBackend, TrayButton, TrayButtonState,
    TrayError, TrayEvent, TrayIcon, TrayIconBitmap, TrayIconBitmapBuilder, TrayIconImage,
    TrayIconName, TrayModifiers, TrayPoint, TrayRect, TrayScrollOrientation, TraySize, TrayId,
    TrayItemId, TrayUnavailableReason,
};
