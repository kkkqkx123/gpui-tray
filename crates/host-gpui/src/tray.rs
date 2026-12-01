//! The GPUI [`Tray`] handle.

use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use tray_core::runtime::TrayRuntime;
use tray_core::{
    PlatformTrayBackend, TrayBackend, TrayError, TrayEvent, TrayIcon, TrayId, TrayRect,
};

use crate::dispatch::{dispatch_event, HostState};
use crate::menu::TrayMenu;
use crate::options::TrayOptions;

/// A handle to the system tray.
///
/// Owns the runtime: the platform backend, its driver tasks, the dispatch
/// handler table and the availability state. Cheaply cloneable — clones share
/// one runtime. The tray belongs to the main thread, like every other handle
/// into application state; the type is deliberately `!Send` so platform
/// threading constraints are enforced at compile time. Must be created inside
/// `application().run(|cx| …)` on the main thread.
#[derive(Clone)]
pub struct Tray {
    core: TrayRuntime,
    state: Arc<HostState>,
    // Held so the backend driver and the dispatch pump live as long as the
    // tray; dropped when the last clone is dropped, which cancels both
    // loops. Shared behind `Rc` so clones extend the loops' lifetime, like
    // the shared runtime itself.
    _tasks: Rc<[gpui::Task<()>; 2]>,
    _main_thread: PhantomData<Rc<()>>,
}

impl Tray {

    /// Create the tray on the current platform.
    ///
    /// Never blocks on desktop startup. If the platform tray is unavailable,
    /// [`Tray::availability`] reports it and the app runs normally.
    pub fn new(cx: &mut gpui::App, options: TrayOptions) -> Result<Self, TrayError> {
        let (host_tx, host_rx) = flume::unbounded::<TrayEvent>();
        let shared = Arc::new(tray_core::runtime::RuntimeShared::new());
        let (backend, driver) =
            PlatformTrayBackend::create(&options.core, Arc::clone(&shared), host_tx)?;
        let state = Arc::new(HostState::new(options.left_action.clone()));
        let core = TrayRuntime {
            options: options.core,
            backend,
            shared: Arc::clone(&shared),
        };

        let driver_task = cx.spawn(move |_cx: &mut gpui::AsyncApp| async move {
            driver.run().await;
        });
        let pump_state = Arc::clone(&state);
        let pump_shared = Arc::clone(&shared);
        let app = cx.to_async();
        let pump_task = cx.spawn(move |_cx: &mut gpui::AsyncApp| {
            let state = pump_state;
            let shared = pump_shared;
            let app = app;
            async move {
                while let Ok(event) = host_rx.recv_async().await {
                    if shared.is_closed() {
                        break;
                    }
                    dispatch_event(&state, &app, event);
                }
            }
        });

        Ok(Self {
            core,
            state,
            _tasks: Rc::new([driver_task, pump_task]),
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

    /// Subscribe to tray events. The handler runs on the main thread, after
    /// any configured action/callback dispatch.
    pub fn on_event(
        &self,
        _cx: &mut gpui::App,
        handler: impl FnMut(TrayEvent, &mut gpui::App) + Send + 'static,
    ) -> gpui::Subscription {
        let state = Arc::clone(&self.state);
        let listener_id = state.add_listener(Box::new(handler));
        gpui::Subscription::new(move || {
            state.remove_listener(listener_id);
        })
    }

    /// Show or hide the tray icon.
    ///
    /// Visibility never changes availability: a hidden tray still reports
    /// [`tray_core::TrayAvailability::Available`].
    pub fn set_visible(&self, _cx: &mut gpui::App, visible: bool) -> Result<(), TrayError> {
        self.core.shared.set_visible(visible);
        self.backend().set_visible(visible)
    }

    /// Set the tray icon (or clear it with `None`).
    pub fn set_icon(&self, _cx: &mut gpui::App, icon: Option<TrayIcon>) -> Result<(), TrayError> {
        self.backend().set_icon(icon)
    }

    /// Set the hover tooltip text (or clear it with `None`).
    pub fn set_tooltip(&self, _cx: &mut gpui::App, tooltip: Option<String>) -> Result<(), TrayError> {
        self.backend().set_tooltip(tooltip)
    }

    /// Set the text shown next to the icon where the platform supports it
    /// (Linux, macOS).
    pub fn set_title(&self, _cx: &mut gpui::App, title: Option<String>) -> Result<(), TrayError> {
        self.backend().set_title(title)
    }

    /// Replace the entire menu.
    ///
    /// The menu is resolved into a render snapshot plus a handler table before
    /// it reaches the backend. Duplicate item ids are rejected here.
    pub fn set_menu(&self, _cx: &mut gpui::App, menu: TrayMenu) -> Result<(), TrayError> {
        let (core_menu, handlers) = menu.into_parts();
        let resolved = tray_core::menu::resolve_menu(core_menu)?;
        *self.state.handlers.lock() = handlers;
        self.backend().set_menu(&resolved)
    }

    /// Bind the menu to an entity: the menu is rebuilt from the supplied
    /// closure every time the entity notifies, so checked states and labels
    /// follow application state without manual `set_menu` calls.
    ///
    /// macOS rebuilds the native menu on each notify; if a menu is open the
    /// update applies on its next open. On Windows an open native menu keeps
    /// its contents until the next open.
    pub fn bind_menu<T: 'static>(
        &self,
        cx: &mut gpui::App,
        entity: gpui::Entity<T>,
        build: impl Fn(&T, &mut gpui::App) -> TrayMenu + Send + 'static,
    ) -> gpui::Subscription {
        let this = self.clone();
        cx.observe(&entity, move |entity, cx| {
            entity.update(cx, |state, cx| {
                let menu = build(state, cx);
                let _ = this.set_menu(cx, menu);
            });
        })
    }

    /// Open the menu programmatically, where the platform supports it.
    pub fn show_menu(&self, _cx: &mut gpui::App) -> Result<(), TrayError> {
        self.backend().show_menu()
    }

    /// Mark the icon as requesting attention, where the platform supports it
    /// (Linux `NeedsAttention`).
    pub fn request_attention(&self, _cx: &mut gpui::App, attention: bool) -> Result<(), TrayError> {
        self.backend().request_attention(attention)
    }

    /// Remove the tray deterministically: the native icon disappears and no
    /// further events are delivered. Subsequent operations on any clone report
    /// [`TrayError::Closed`].
    ///
    /// Dropping the last [`Tray`] handle also cancels the driver tasks, but
    /// native icon removal is best effort then; call `remove` when the tray
    /// must disappear at a defined point (e.g. application quit).
    pub fn remove(self, _cx: &mut gpui::App) {
        self.core.shutdown();
        self.state.handlers.lock().clear();
    }

    fn backend(&self) -> &PlatformTrayBackend {
        // Late events for a closed tray are dropped by the shared state; the
        // native calls themselves are harmless after shutdown.
        &self.core.backend
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    static_assertions::assert_not_impl_any!(Tray: Send, Sync);
}
