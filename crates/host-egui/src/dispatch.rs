use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;
use tray_core::{TrayEvent, TrayItemId};

/// A subscribed event listener. Runs on the egui UI thread inside
/// [`crate::Tray::pump`], after any configured item callback.
pub(crate) type Listener = Box<dyn FnMut(TrayEvent) + Send>;

/// An item-activation callback. Runs on the egui UI thread inside
/// [`crate::Tray::pump`].
pub(crate) type ItemCallback = Box<dyn FnMut() + Send>;

/// Dispatch handlers of one resolved menu, keyed by item id.
pub(crate) type HandlerMap = HashMap<TrayItemId, ItemCallback>;

/// Host-owned dispatch state: the item-callback table, the subscriber table
/// and the activation callback. The core owns the backend and the shared
/// availability/visibility state; this owns everything that runs user code.
pub(crate) struct HostState {
    pub(crate) handlers: Mutex<HandlerMap>,
    listeners: Mutex<HashMap<u64, Listener>>,
    next_listener_id: AtomicU64,
    pub(crate) on_activate: Mutex<Option<ItemCallback>>,
}

impl HostState {
    pub(crate) fn new(on_activate: Option<ItemCallback>) -> Self {
        Self {
            handlers: Mutex::new(HandlerMap::new()),
            listeners: Mutex::new(HashMap::new()),
            next_listener_id: AtomicU64::new(0),
            on_activate: Mutex::new(on_activate),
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

/// Deliver an event from the native side: run the item callback, fall back to
/// the activation callback, then notify subscribers. Every callback runs on
/// the calling thread, which is the egui UI thread inside `pump`.
pub(crate) fn dispatch_event(state: &Arc<HostState>, event: TrayEvent) {
    match event {
        TrayEvent::MenuItemActivated { id } => {
            dispatch_menu_item(state, &id);
            notify_listeners(state, TrayEvent::MenuItemActivated { id });
        }
        TrayEvent::Activated { .. } => {
            if let Some(mut on_activate) = state.on_activate.lock().take() {
                on_activate();
                *state.on_activate.lock() = Some(on_activate);
            }
            notify_listeners(state, event);
        }
        TrayEvent::AvailabilityChanged { .. } => {
            notify_listeners(state, event);
        }
        event => notify_listeners(state, event),
    }
}

fn dispatch_menu_item(state: &Arc<HostState>, id: &TrayItemId) {
    let mut handler = {
        let mut handlers = state.handlers.lock();
        handlers.remove(id)
    };
    if let Some(callback) = handler.as_mut() {
        callback();
    }
    if let Some(callback) = handler {
        state.handlers.lock().insert(id.clone(), callback);
    }
}

/// Send an event to every subscriber. Runs on the calling thread.
fn notify_listeners(state: &Arc<HostState>, event: TrayEvent) {
    let mut listeners = state.listeners.lock();
    for listener in listeners.values_mut() {
        listener(event.clone());
    }
}
