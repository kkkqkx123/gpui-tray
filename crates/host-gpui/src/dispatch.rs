//! Main-thread dispatch of tray events.
//!
//! The core backend forwards native [`TrayEvent`](tray_core::TrayEvent)s into
//! a channel; the host pumps that channel on the GPUI main thread and runs
//! everything that touches application state here: action dispatch, item
//! callbacks and subscriber notification.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use tray_core::{TrayEvent, TrayItemId};

use crate::menu::{AnyAction, HandlerMap};

/// A subscribed event listener. Runs on the main thread, after any configured
/// action/callback dispatch.
pub(crate) type Listener = Box<dyn FnMut(TrayEvent, &mut gpui::App) + Send>;

/// Host-owned dispatch state: the action/callback table, the subscriber
/// table and the action for tray activation. The core owns the backend and
/// the shared availability/visibility state; this owns everything that runs
/// user code.
pub(crate) struct HostState {
    pub(crate) handlers: Mutex<HandlerMap>,
    listeners: Mutex<HashMap<u64, Listener>>,
    next_listener_id: AtomicU64,
    pub(crate) left_action: Option<AnyAction>,
}

impl HostState {
    pub(crate) fn new(left_action: Option<AnyAction>) -> Self {
        Self {
            handlers: Mutex::new(HandlerMap::new()),
            listeners: Mutex::new(HashMap::new()),
            next_listener_id: AtomicU64::new(0),
            left_action,
        }
    }

    pub(crate) fn add_listener(&self, listener: Listener) -> u64 {
        let id = self.next_listener_id.fetch_add(1, Ordering::SeqCst);
        self.listeners.lock().insert(id, listener);
        id
    }

    pub(crate) fn remove_listener(&self, id: u64) {
        self.listeners.lock().remove(&id);
    }
}

/// Deliver an event from the native side: dispatch the configured action,
/// fall back to the item callback, then notify subscribers.
pub(crate) fn dispatch_event(state: &Arc<HostState>, app: &gpui::AsyncApp, event: TrayEvent) {
    match event {
        TrayEvent::MenuItemActivated { id } => {
            dispatch_menu_item(state, app, &id);
            notify_listeners(state, app, TrayEvent::MenuItemActivated { id });
        }
        TrayEvent::Activated { .. } => {
            if let Some(action) = &state.left_action {
                let action = Arc::clone(action);
                app.update(|cx| cx.dispatch_action(&*action));
            }
            notify_listeners(state, app, event);
        }
        TrayEvent::AvailabilityChanged { .. } => {
            // Availability bookkeeping happens where the state changes; this
            // event only reaches subscribers.
            notify_listeners(state, app, event);
        }
        event => notify_listeners(state, app, event),
    }
}

fn dispatch_menu_item(state: &Arc<HostState>, app: &gpui::AsyncApp, id: &TrayItemId) {
    let mut handlers = state.handlers.lock();
    let Some(handler) = handlers.get_mut(id) else {
        return;
    };
    if let Some(action) = &handler.action {
        let action = Arc::clone(action);
        drop(handlers);
        app.update(|cx| cx.dispatch_action(&*action));
        return;
    }
    if let Some(callback) = handler.on_activate.as_mut() {
        app.update(|cx| callback(cx));
    }
}

/// Send an event to every subscriber. Runs on the main thread.
fn notify_listeners(state: &Arc<HostState>, app: &gpui::AsyncApp, event: TrayEvent) {
    let mut listeners = state.listeners.lock();
    for listener in listeners.values_mut() {
        let event = event.clone();
        app.update(|cx| listener(event, cx));
    }
}
