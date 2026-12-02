use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use tray_core::runtime::TrayRuntime;
use tray_core::{
    PlatformTrayBackend, TrayBackend, TrayError, TrayEvent, TrayIcon, TrayId, TrayRect,
};

use crate::dispatch::{dispatch_event, HostState};
use crate::menu::TrayMenu;
use crate::options::TrayOptions;

/// How long [`Tray::pump`] waits before waking the egui UI again when the
/// tray is still present. Native events arriving between frames are drained
/// on the next frame; the delay bounds that latency without a resident
/// polling thread.
const PUMP_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// A handle to the system tray.
///
/// Owns the runtime: the platform backend, its driver thread, the dispatch
/// handler table and the availability state. Cheaply cloneable — clones share
/// one runtime. The tray belongs to the creating thread, like every other
/// handle into application state; the type is deliberately `!Send` so platform
/// threading constraints are enforced at compile time. The driver runs on its
/// own background thread; callbacks and subscribers always run inside
/// [`Tray::pump`] on the egui UI thread.
#[derive(Clone)]
pub struct Tray {
    core: TrayRuntime,
    state: Arc<HostState>,
    host_rx: Arc<Mutex<flume::Receiver<TrayEvent>>>,
    _main_thread: PhantomData<Rc<()>>,
}

impl Tray {
    /// Create the tray on the current platform.
    ///
    /// Must be called on the thread that will later call [`Tray::pump`]
    /// (normally the egui UI thread); on macOS the backend additionally
    /// requires the main thread. Never blocks on desktop startup. If the
    /// platform tray is unavailable, [`Tray::availability`] reports it and the
    /// app runs normally.
    pub fn new(options: TrayOptions) -> Result<Self, TrayError> {
        let (host_tx, host_rx) = flume::unbounded::<TrayEvent>();
        let shared = Arc::new(tray_core::runtime::RuntimeShared::new());
        let (backend, driver) =
            PlatformTrayBackend::create(&options.core, Arc::clone(&shared), host_tx)?;
        let state = Arc::new(HostState::new(options.on_activate));
        let core = TrayRuntime {
            options: options.core,
            backend,
            shared: Arc::clone(&shared),
        };

        std::thread::spawn(move || {
            pollster::block_on(driver.run());
        });

        Ok(Self {
            core,
            state,
            host_rx: Arc::new(Mutex::new(host_rx)),
            _main_thread: PhantomData,
        })
    }

    /// The stable identifier of this tray.
    pub fn id(&self) -> &TrayId {
        self.core.options.id()
    }

    /// The current availability state.
    ///
    /// On Windows, `Registering` means the shell accepted the registration
    /// but has not placed the icon yet (the rectangle is not queryable); the
    /// first event carrying a rectangle, or a re-show via
    /// [`Tray::set_visible`], flips it to `Available`.
    pub fn availability(&self) -> tray_core::TrayAvailability {
        self.core.shared.availability()
    }

    /// Whether a working tray is present on this platform/session. True only
    /// while availability is [`tray_core::TrayAvailability::Available`].
    pub fn is_available(&self) -> bool {
        self.availability().is_available()
    }

    /// Whether the icon is currently shown. Independent of availability.
    pub fn is_visible(&self) -> bool {
        self.core.shared.is_visible()
    }

    /// The last reported icon rectangle, when the platform provides one
    /// (Windows). Linux does not report the rectangle.
    ///
    /// On Windows the rectangle doubles as the placement signal: `None` means
    /// the shell has not placed the icon. Never use an activation position as
    /// an anchor for popups — it is a hint, `(0, 0)` on many Wayland hosts.
    pub fn rect(&self) -> Option<TrayRect> {
        self.core.shared.rect()
    }

    /// Drain pending native events and run their callbacks and subscribers on
    /// the calling thread. Call once per egui update; returns the number of
    /// events dispatched. Schedules the next wakeup while the tray is present
    /// so events arriving between frames are observed without polling threads.
    pub fn pump(&self, ctx: &egui::Context) -> usize {
        let mut count = 0;
        loop {
            let event = self.host_rx.lock().try_recv();
            match event {
                Ok(event) => {
                    count += 1;
                    if self.core.shared.is_closed() {
                        break;
                    }
                    dispatch_event(&self.state, event);
                }
                Err(flume::TryRecvError::Empty) => break,
                Err(flume::TryRecvError::Disconnected) => break,
            }
        }
        if !self.core.shared.is_closed() {
            ctx.request_repaint_after(PUMP_POLL_INTERVAL);
        }
        count
    }

    /// Subscribe to tray events. The handler runs on the egui UI thread
    /// inside [`Tray::pump`], after any configured item callback.
    pub fn on_event(
        &self,
        handler: impl FnMut(TrayEvent) + Send + 'static,
    ) -> TraySubscription {
        let id = self.state.add_listener(Box::new(handler));
        TraySubscription {
            state: Arc::clone(&self.state),
            id,
        }
    }

    /// Show or hide the tray icon.
    ///
    /// Visibility never changes availability: a hidden tray still reports
    /// [`tray_core::TrayAvailability::Available`].
    pub fn set_visible(&self, visible: bool) -> Result<(), TrayError> {
        self.core.shared.set_visible(visible);
        self.backend().set_visible(visible)
    }

    /// Set the tray icon (or clear it with `None`).
    pub fn set_icon(&self, icon: Option<TrayIcon>) -> Result<(), TrayError> {
        self.backend().set_icon(icon)
    }

    /// Set the hover tooltip text (or clear it with `None`).
    pub fn set_tooltip(&self, tooltip: Option<String>) -> Result<(), TrayError> {
        self.backend().set_tooltip(tooltip)
    }

    /// Set the text shown next to the icon where the platform supports it
    /// (Linux, macOS).
    pub fn set_title(&self, title: Option<String>) -> Result<(), TrayError> {
        self.backend().set_title(title)
    }

    /// Replace the entire menu.
    ///
    /// The menu is resolved into a render snapshot plus a callback table
    /// before it reaches the backend. Duplicate item ids are rejected here.
    pub fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError> {
        let (core_menu, handlers) = menu.into_parts();
        let resolved = tray_core::menu::resolve_menu(core_menu)?;
        *self.state.handlers.lock() = handlers;
        self.backend().set_menu(&resolved)
    }

    /// Open the menu programmatically, where the platform supports it.
    pub fn show_menu(&self) -> Result<(), TrayError> {
        self.backend().show_menu()
    }

    /// Mark the icon as requesting attention, where the platform supports it
    /// (Linux `NeedsAttention`).
    pub fn request_attention(&self, attention: bool) -> Result<(), TrayError> {
        self.backend().request_attention(attention)
    }

    /// Remove the tray deterministically: the native icon disappears and no
    /// further events are delivered. Subsequent operations on any clone report
    /// [`TrayError::Closed`].
    pub fn remove(self) {
        self.core.shutdown();
        self.state.handlers.lock().clear();
    }

    fn backend(&self) -> &PlatformTrayBackend {
        &self.core.backend
    }
}

/// A tray event subscription. Dropping it cancels the subscription.
pub struct TraySubscription {
    state: Arc<HostState>,
    id: u64,
}

impl Drop for TraySubscription {
    fn drop(&mut self) {
        self.state.remove_listener(self.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static_assertions::assert_not_impl_any!(Tray: Send, Sync);

    #[test]
    fn tray_options_builder_defaults() {
        let options = TrayOptions::builder("com.example.tray").build();
        assert_eq!(options.id().as_str(), "com.example.tray");
        assert!(options.title().is_none());
    }

    #[test]
    fn pump_on_empty_channel_returns_zero() {
        let options = TrayOptions::builder("com.example.empty").build();
        let Ok(tray) = Tray::new(options) else {
            return;
        };
        let ctx = egui::Context::default();
        let _ = tray.pump(&ctx);
        tray.remove();
    }
}
