//! Platform backend selection. Each backend is compiled only for its target OS,
//! so a Linux build never pulls in `objc2` or `tray-icon`. Dispatch is static:
//! [`PlatformTrayBackend`] holds the one concrete backend of the current target
//! behind an `Arc` and forwards calls without a vtable.
//!
//! [`PlatformTrayBackend::create`] also returns a [`PlatformDriver`]: the
//! backend's event loop with the GPUI-specific pump replaced by forwarding.
//! The host adapter runs the driver on its own event loop and dispatches the
//! [`TrayEvent`](crate::event::TrayEvent)s the driver forwards.

use std::sync::Arc;

use crate::backend::TrayBackend;
use crate::error::TrayError;
use crate::event::TrayEvent;
use crate::icon::TrayIcon;
use crate::menu::ResolvedMenu;
use crate::options::TrayOptions;
use crate::runtime::RuntimeShared;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
// Fallback for any platform we do not implement: a no-op backend that always
// reports itself unavailable so the host can degrade gracefully.
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod null;

/// The concrete tray backend of the current target platform.
///
/// Exactly one inner backend exists per build, so every call forwards through
/// `Arc<T>` with static dispatch — no trait object is involved. The `Arc`
/// keeps the backend cheaply cloneable. The backend owns no event-loop task:
/// run the [`PlatformDriver`] returned by [`Self::create`] on the host event
/// loop, and call [`TrayBackend::shutdown`] to stop the native service
/// deterministically.
#[derive(Clone)]
pub struct PlatformTrayBackend {
    #[cfg(target_os = "linux")]
    inner: Arc<linux::LinuxBackend>,
    #[cfg(target_os = "macos")]
    inner: Arc<macos::MacBackend>,
    #[cfg(target_os = "windows")]
    inner: Arc<windows::WindowsBackend>,
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    inner: Arc<null::NullBackend>,
}

impl PlatformTrayBackend {
    /// Creates the backend of the current platform and its event-loop driver.
    ///
    /// Native events (and only native events) are forwarded into `host_tx`;
    /// the host dispatches them on its own event loop. State changes that do
    /// not need the host — availability bookkeeping, icon-rectangle caching —
    /// stay inside the driver.
    ///
    /// This is the host-adapter entry point: an application builds the
    /// backend through its host adapter, never directly.
    pub fn create(
        options: &TrayOptions,
        shared: Arc<RuntimeShared>,
        host_tx: flume::Sender<TrayEvent>,
    ) -> Result<(Self, PlatformDriver), TrayError> {
        #[cfg(target_os = "linux")]
        {
            let (inner, driver) = linux::create_backend(options, shared, host_tx)?;
            return Ok((
                Self {
                    inner: Arc::new(inner),
                },
                PlatformDriver { inner: driver },
            ));
        }
        #[cfg(target_os = "macos")]
        {
            let (inner, driver) = macos::create_backend(options, shared, host_tx)?;
            return Ok((
                Self {
                    inner: Arc::new(inner),
                },
                PlatformDriver { inner: driver },
            ));
        }
        #[cfg(target_os = "windows")]
        {
            let (inner, driver) = windows::create_backend(options, shared, host_tx)?;
            return Ok((
                Self {
                    inner: Arc::new(inner),
                },
                PlatformDriver { inner: driver },
            ));
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        {
            let (inner, driver) = null::create_backend(options, shared, host_tx)?;
            return Ok((
                Self {
                    inner: Arc::new(inner),
                },
                PlatformDriver { inner: driver },
            ));
        }
    }
}

// Exactly one `inner` exists per build, so these forwards compile down to
// static dispatch on the concrete backend type.
impl TrayBackend for PlatformTrayBackend {
    fn is_available(&self) -> bool {
        self.inner.is_available()
    }

    fn set_visible(&self, visible: bool) -> Result<(), TrayError> {
        self.inner.set_visible(visible)
    }

    fn set_icon(&self, icon: Option<TrayIcon>) -> Result<(), TrayError> {
        self.inner.set_icon(icon)
    }

    fn set_tooltip(&self, tooltip: Option<String>) -> Result<(), TrayError> {
        self.inner.set_tooltip(tooltip)
    }

    fn set_title(&self, title: Option<String>) -> Result<(), TrayError> {
        self.inner.set_title(title)
    }

    fn set_menu(&self, menu: &ResolvedMenu) -> Result<(), TrayError> {
        self.inner.set_menu(menu)
    }

    fn show_menu(&self) -> Result<(), TrayError> {
        self.inner.show_menu()
    }

    fn request_attention(&self, attention: bool) -> Result<(), TrayError> {
        self.inner.request_attention(attention)
    }

    fn shutdown(&self) {
        self.inner.shutdown();
    }
}

/// The backend's event loop, minus host dispatch.
///
/// The driver registers the native service (Linux) or wires the native event
/// sources (macOS, Windows), forwards native [`TrayEvent`]s into the host
/// channel, and ends when the backend shuts down. The host runs it with
/// [`Self::run`] on its own event loop.
pub struct PlatformDriver {
    #[cfg(target_os = "linux")]
    inner: linux::LinuxDriver,
    #[cfg(target_os = "macos")]
    inner: macos::MacDriver,
    #[cfg(target_os = "windows")]
    inner: windows::WindowsDriver,
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    inner: null::NullDriver,
}

impl PlatformDriver {
    /// Run the event loop until the backend shuts down.
    pub async fn run(self) {
        #[cfg(target_os = "linux")]
        self.inner.run().await;
        #[cfg(target_os = "macos")]
        self.inner.run().await;
        #[cfg(target_os = "windows")]
        self.inner.run().await;
        #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
        self.inner.run().await;
    }
}
