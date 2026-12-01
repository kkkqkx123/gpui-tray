//! The tray runtime: the single owner of availability state and the bridge
//! channel endpoint.
//!
//! Action dispatch targets, callbacks and subscriptions live in the host
//! adapter: a backend only reports [`BackendSignal`]s into the channel, and
//! the host pumps that channel on its own event loop. This module never
//! touches a UI framework.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use parking_lot::Mutex;

use crate::backend::TrayBackend as _;
use crate::error::TrayAvailability;
use crate::event::TrayEvent;
use crate::event::TrayRect;
use crate::event::TrayPoint;
use crate::event::TraySize;
use crate::options::TrayOptions;

/// A signal sent from a native backend thread to the bridge task.
///
/// [`BackendSignal::Event`] is a public [`TrayEvent`] the host dispatches;
/// [`BackendSignal::Refresh`] is an internal command (Linux nudges the
/// StatusNotifierItem to re-read its state) and never reaches the
/// application.
pub enum BackendSignal {
    /// A native event for the host to dispatch.
    Event(TrayEvent),
    /// Re-read backend state; handled inside the driver.
    Refresh,
    /// Tear the native service down and exit the bridge loop.
    Shutdown,
}

/// State shared between the runtime, the bridge task and the native threads
/// that report events.
pub struct RuntimeShared {
    closed: AtomicBool,
    availability: Mutex<TrayAvailability>,
    visible: AtomicBool,
    /// The last reported icon rectangle; `None` where the platform does not
    /// report one (Linux).
    // Written by the Windows event pump; dead on other targets.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    rect: Mutex<Option<TrayRect>>,
    /// The bridge task's receive side is paired with this sender; backends
    /// without a direct handle to the bridge use it to deliver events.
    // Used by the Windows global router; dead on other targets.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    event_sender: Mutex<Option<flume::Sender<BackendSignal>>>,
}

impl RuntimeShared {
    /// Initial shared state for a new tray.
    pub fn new() -> Self {
        Self {
            closed: AtomicBool::new(false),
            availability: Mutex::new(TrayAvailability::Registering),
            visible: AtomicBool::new(true),
            rect: Mutex::new(None),
            event_sender: Mutex::new(None),
        }
    }

    // The event-sender plumbing below is used by the Windows global router;
    // dead on other targets.
    /// Store the bridge task's event sender; the global router on Windows
    /// uses it to hand native events to the right runtime.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn set_event_sender(&self, sender: flume::Sender<BackendSignal>) {
        *self.event_sender.lock() = Some(sender);
    }

    /// The installed bridge-task sender. Used by the Windows global router.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn event_sender(&self) -> flume::Sender<BackendSignal> {
        self.event_sender
            .lock()
            .clone()
            .expect("bridge task installed an event sender")
    }

    /// Deliver a signal to the bridge task; a closed tray drops it.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn send_backend_signal(&self, signal: BackendSignal) {
        if self.is_closed() {
            return;
        }
        if let Some(sender) = self.event_sender.lock().as_ref() {
            let _ = sender.send(signal);
        }
    }

    /// Whether the tray was removed.
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// Mark the tray removed.
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    /// The current availability state.
    pub fn availability(&self) -> TrayAvailability {
        self.availability.lock().clone()
    }

    /// Update the availability state; returns the previous value.
    pub fn set_availability(
        &self,
        availability: TrayAvailability,
    ) -> TrayAvailability {
        let mut guard = self.availability.lock();
        std::mem::replace(&mut guard, availability)
    }

    /// Whether the icon is currently shown.
    pub fn is_visible(&self) -> bool {
        self.visible.load(Ordering::SeqCst)
    }

    /// Record a visibility change.
    pub fn set_visible(&self, visible: bool) {
        self.visible.store(visible, Ordering::SeqCst);
    }

    /// Record the last reported icon rectangle. Written by the Windows
    /// event pump; dead on other targets.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub fn store_rect(&self, rect: Option<TrayRect>) {
        *self.rect.lock() = rect;
    }

    /// The last reported icon rectangle, if any.
    pub fn rect(&self) -> Option<TrayRect> {
        *self.rect.lock()
    }
}

impl Default for RuntimeShared {
    fn default() -> Self {
        Self::new()
    }
}

/// The single state owner behind a tray: the creation options, the platform
/// backend and the shared dispatch state.
#[derive(Clone)]
pub struct TrayRuntime {
    /// The creation options.
    pub options: TrayOptions,
    /// The platform backend.
    pub backend: crate::platform::PlatformTrayBackend,
    /// The shared state.
    pub shared: Arc<RuntimeShared>,
}

impl TrayRuntime {
    /// Shut the tray down: close the shared state (so late events are
    /// dropped) and let the backend remove the native icon.
    pub fn shutdown(&self) {
        self.shared.close();
        self.backend.shutdown();
    }
}

/// Convenience for backends that report availability changes from a native
/// thread: store the new state and emit the change event over `tx`.
pub fn set_availability_and_notify(
    shared: &Arc<RuntimeShared>,
    tx: &flume::Sender<BackendSignal>,
    availability: TrayAvailability,
) {
    let previous = shared.set_availability(availability.clone());
    if previous != availability {
        let _ = tx.send(BackendSignal::Event(TrayEvent::AvailabilityChanged {
            availability,
        }));
    }
}

/// Build a [`TrayRect`] from physical-pixel position and size parts.
// Used by the Windows event pump; dead on other targets.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
pub fn make_rect(
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    scale_factor: f32,
) -> TrayRect {
    TrayRect::new(
        TrayPoint::new(x, y, scale_factor),
        TraySize::new(width, height),
    )
}

/// Build a [`TrayPoint`] from physical-pixel coordinates.
pub fn make_point(x: f64, y: f64, scale_factor: f32) -> TrayPoint {
    TrayPoint::new(x, y, scale_factor)
}

/// Helper used by backends to translate a native error into a [`TrayError`].
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn native_error(error: impl std::fmt::Display) -> crate::error::TrayError {
    crate::error::TrayError::Native(format!("{error}"))
}
