//! The CPUI [`Tray`] handle.

use std::collections::VecDeque;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use cpui::{Ui, Waker};
use parking_lot::Mutex;
use tray_core::runtime::TrayRuntime;
use tray_core::{
    PlatformTrayBackend, TrayBackend, TrayError, TrayEvent, TrayIcon, TrayId, TrayRect,
};

use crate::dispatch::{HostState, dispatch_event};
use crate::menu::TrayMenu;
use crate::options::TrayOptions;

/// A handle to the system tray for a CPUI application.
///
/// Owns the runtime: the platform backend, its driver thread, the dispatch
/// handler table and the availability state. Cheaply cloneable — clones share
/// one runtime. The tray belongs to the CPUI main thread, like every other
/// handle into application state; the type is deliberately `!Send` so
/// platform threading constraints are enforced at compile time. Create it on
/// the main thread and call [`Tray::pump`] once per frame at the top of
/// `App::ui`.
///
/// Native events are produced by the core driver thread and forwarded into a
/// pending queue by a bridge thread that also wakes the CPUI event loop, so a
/// tray event arriving between frames still prompts a redraw. All application
/// callbacks and subscribers run inside [`Tray::pump`] on the main thread.
#[derive(Clone)]
pub struct Tray {
    core: TrayRuntime,
    state: Arc<HostState>,
    /// Native events waiting to be dispatched on the next pump.
    pending: Arc<Mutex<VecDeque<TrayEvent>>>,
    /// Refreshed every pump so events arriving between frames wake the
    /// most-recently pumping window.
    waker: Arc<Mutex<Option<Waker>>>,
    _main_thread: PhantomData<Rc<()>>,
}

impl Tray {
    /// Create the tray on the current platform.
    ///
    /// Must be called on the CPUI main thread (the thread that will later
    /// call [`Tray::pump`]); on macOS the backend additionally requires the
    /// main thread. The supplied waker (usually `ui.waker()`) wakes the event
    /// loop when native events arrive between frames; [`Tray::pump`] refreshes
    /// it on every call. Never blocks on desktop startup. If the platform
    /// tray is unavailable, [`Tray::availability`] reports it and the app runs
    /// normally.
    pub fn new(waker: Waker, options: TrayOptions) -> Result<Self, TrayError> {
        let (host_tx, host_rx) = flume::unbounded::<TrayEvent>();
        let shared = Arc::new(tray_core::runtime::RuntimeShared::new());
        let (backend, driver) =
            PlatformTrayBackend::create(&options.core, Arc::clone(&shared), host_tx)?;
        let state = Arc::new(HostState::new(options.left_click));
        let core = TrayRuntime {
            options: options.core,
            backend,
            shared: Arc::clone(&shared),
        };

        let pending = Arc::new(Mutex::new(VecDeque::new()));
        let waker = Arc::new(Mutex::new(Some(waker)));

        // The core driver owns the native event loop; it reports events into
        // `host_tx`. Same execution strategy as `tray-host-egui`.
        std::thread::spawn(move || {
            pollster::block_on(driver.run());
        });

        // Bridge: move events from the native channel into the pending queue
        // and wake the CPUI event loop. Only native threads `send`; all user
        // code runs on the main thread inside `pump`. The loop blocks in recv
        // (no polling) and ends when the channel closes on shutdown.
        let bridge_pending = Arc::clone(&pending);
        let bridge_waker = Arc::clone(&waker);
        std::thread::spawn(move || {
            while let Ok(event) = host_rx.recv() {
                bridge_pending.lock().push_back(event);
                if let Some(waker) = bridge_waker.lock().as_ref() {
                    waker.wake();
                }
            }
        });

        Ok(Self {
            core,
            state,
            pending,
            waker,
            _main_thread: PhantomData,
        })
    }

    /// Refresh the stored event-loop waker, usually with `ui.waker()`.
    /// [`Tray::pump`] already does this on every call, so most applications
    /// never call this directly.
    pub fn set_waker(&self, waker: Waker) {
        *self.waker.lock() = Some(waker);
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

    /// Drain pending native events and run their actions, callbacks and
    /// subscribers on the calling thread. Call once per CPUI frame at the top
    /// of `App::ui`; returns the number of events dispatched. The stored
    /// waker is refreshed from `ui` on every call.
    pub fn pump(&self, ui: &mut Ui) -> usize {
        *self.waker.lock() = Some(ui.waker());
        let mut count = 0;
        loop {
            let event = self.pending.lock().pop_front();
            match event {
                Some(event) => {
                    if self.core.shared.is_closed() {
                        break;
                    }
                    count += 1;
                    dispatch_event(&self.state, ui, event);
                }
                None => break,
            }
        }
        count
    }

    /// Subscribe to tray events. The handler runs on the CPUI main thread
    /// inside [`Tray::pump`], after any configured item callback, and receives
    /// the pumping frame's `Ui`.
    pub fn on_event(
        &self,
        handler: impl for<'a> FnMut(TrayEvent, &mut Ui<'a>) + Send + 'static,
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
    /// The menu is resolved into a render snapshot plus a handler table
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

    /// Remove the tray deterministically: the native icon disappears, the
    /// driver and bridge threads wind down, and no further events are
    /// delivered. Subsequent operations on any clone report
    /// [`TrayError::Closed`] via the backend.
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
}
