//! Main-thread dispatch of tray events for the CPUI host.
//!
//! The core backend forwards native [`TrayEvent`](tray_core::TrayEvent)s into
//! a channel; [`crate::Tray::pump`] drains that channel on the CPUI main thread
//! and runs everything that touches application state here: action triggers,
//! item callbacks and subscriber notification. Every callback receives the
//! pumping frame's `Ui`, so it can trigger actions or drive the UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use cpui::Ui;
use parking_lot::Mutex;
use tray_core::{TrayEvent, TrayItemId};

use crate::menu::{ActionTrigger, HandlerMap, ItemCallback};
use crate::options::LeftClick;

/// A subscribed event listener. Runs on the CPUI main thread inside
/// [`crate::Tray::pump`], after any configured action/callback dispatch.
pub(crate) type Listener = Box<dyn for<'a> FnMut(TrayEvent, &mut Ui<'a>) + Send>;

/// Host-owned dispatch state: the item-handler table, the subscriber table
/// and the left-click dispatch target. The core owns the backend and the
/// shared availability/visibility state; this owns everything that runs user
/// code.
pub(crate) struct HostState {
    pub(crate) handlers: Mutex<HandlerMap>,
    listeners: Mutex<HashMap<u64, Listener>>,
    next_listener_id: AtomicU64,
    /// An action is an `Fn`, so it can be called behind a shared reference.
    left_action: Option<ActionTrigger>,
    /// A callback is `FnMut`, so it is taken out of the state for the call and
    /// put back afterwards (matching `host-egui`'s `on_activate`).
    left_callback: Mutex<Option<ItemCallback>>,
}

impl HostState {
    pub(crate) fn new(left_click: LeftClick) -> Self {
        let (left_action, left_callback) = match left_click {
            LeftClick::None | LeftClick::Menu => (None, None),
            LeftClick::Action(action) => (Some(action), None),
            LeftClick::Callback(callback) => (None, Some(callback)),
        };
        Self {
            handlers: Mutex::new(HandlerMap::new()),
            listeners: Mutex::new(HashMap::new()),
            next_listener_id: AtomicU64::new(0),
            left_action,
            left_callback: Mutex::new(left_callback),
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

/// Deliver an event from the native side: dispatch the configured action or
/// callback, then notify subscribers. User code runs outside the handler
/// locks, so a callback that re-enters the menu table cannot deadlock.
pub(crate) fn dispatch_event(state: &Arc<HostState>, ui: &mut Ui, event: TrayEvent) {
    match event {
        TrayEvent::MenuItemActivated { id } => {
            dispatch_menu_item(state, ui, &id);
            notify_listeners(state, ui, TrayEvent::MenuItemActivated { id });
        }
        TrayEvent::Activated { .. } => {
            dispatch_activation(state, ui);
            notify_listeners(state, ui, event);
        }
        TrayEvent::AvailabilityChanged { .. } => {
            // Availability bookkeeping happens where the state changes; this
            // event only reaches subscribers.
            notify_listeners(state, ui, event);
        }
        event => notify_listeners(state, ui, event),
    }
}

/// Take a menu item's handler out, run its action/callback with `ui`, then put
/// it back so it persists across activations. The lock is never held while
/// user code runs.
fn dispatch_menu_item(state: &Arc<HostState>, ui: &mut Ui, id: &TrayItemId) {
    let mut handler = state.handlers.lock().remove(id);
    if let Some(handler) = handler.as_mut() {
        if let Some(action) = handler.action.as_ref() {
            action(ui);
        }
        if let Some(callback) = handler.on_activate.as_mut() {
            callback(ui);
        }
    }
    if let Some(handler) = handler {
        state.handlers.lock().insert(id.clone(), handler);
    }
}

/// Run the left-click dispatch target, if any.
fn dispatch_activation(state: &Arc<HostState>, ui: &mut Ui) {
    if let Some(action) = state.left_action.as_ref() {
        action(ui);
    }
    // Take the `FnMut` callback out of the state, run it, then put it back.
    // The lock is not held across user code, so a callback that re-enters the
    // tray cannot deadlock.
    let mut callback = state.left_callback.lock().take();
    if let Some(callback) = callback.as_mut() {
        callback(ui);
    }
    if let Some(callback) = callback {
        *state.left_callback.lock() = Some(callback);
    }
}

/// Send an event to every subscriber, with the pumping `Ui`.
fn notify_listeners(state: &Arc<HostState>, ui: &mut Ui, event: TrayEvent) {
    let mut listeners = state.listeners.lock();
    for listener in listeners.values_mut() {
        let event = event.clone();
        listener(event, ui);
    }
}
