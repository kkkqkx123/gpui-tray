//! GPUI tray menu: the authored menu DSL with action dispatch targets.
//!
//! The structure (ids, labels, check states, accelerators, icons) is the
//! framework-free [`tray_core::menu`] model; this module pairs each item with
//! its dispatch target — either a GPUI [`Action`](gpui::Action) or a plain
//! callback — keyed by the same [`TrayItemId`]. [`Tray::set_menu`](crate::Tray::set_menu)
//! validates the structure through the core and installs the handlers here.

use std::collections::HashMap;
use std::sync::Arc;

use tray_core::menu::{self as core_menu, TrayItemId};

/// A boxed, sendable GPUI action stored by the tray menu. `Sync` is required so
/// the action can live behind the shared state and cross the bridge task.
pub type AnyAction = Arc<dyn gpui::Action + Send + Sync + 'static>;

/// Dispatch handler kept alive for the lifetime of a rendered menu.
pub(crate) struct Handler {
    pub(crate) action: Option<AnyAction>,
    pub(crate) on_activate: Option<Box<dyn FnMut(&mut gpui::App) + Send>>,
}

/// The dispatch handlers of one resolved menu, keyed by item id.
pub(crate) type HandlerMap = HashMap<TrayItemId, Handler>;

/// Builder for a dispatched menu item, created by [`TrayMenuBuilder::item`].
///
/// Chain `with_action` or `with_callback` with the structural `with_*`
/// methods; the item is appended when the next menu-level call happens.
pub struct TrayItemBuilder {
    id: TrayItemId,
    core: core_menu::TrayItemBuilder,
    action: Option<AnyAction>,
    on_activate: Option<Box<dyn FnMut(&mut gpui::App) + Send>>,
}

impl TrayItemBuilder {
    fn new(id: TrayItemId, label: String) -> Self {
        Self {
            core: core_menu::TrayItem::builder(id.clone(), label),
            id,
            action: None,
            on_activate: None,
        }
    }

    /// Dispatch a GPUI action when the item is activated.
    // `Send + Sync` are required by `AnyAction`; clippy calls the `Send`
    // bound redundant, but removing it breaks the build.
    #[allow(clippy::implied_bounds_in_impls)]
    pub fn with_action(&mut self, action: impl gpui::Action + Send + Sync + 'static) -> &mut Self {
        self.action = Some(Arc::new(action));
        self
    }

    /// Run a callback when the item is activated; used when there is no action.
    pub fn with_callback(
        &mut self,
        callback: impl FnMut(&mut gpui::App) + Send + 'static,
    ) -> &mut Self {
        self.on_activate = Some(Box::new(callback));
        self
    }

    /// Set whether the item can be activated.
    pub fn with_enabled(&mut self, enabled: bool) -> &mut Self {
        self.core.with_enabled(enabled);
        self
    }

    /// Render the item with a check state.
    pub fn with_checked(&mut self, checked: bool) -> &mut Self {
        self.core.with_checked(checked);
        self
    }

    /// Show a shortcut next to the label.
    pub fn with_accelerator(&mut self, accelerator: gpui::Keystroke) -> &mut Self {
        self.core.with_accelerator(accelerator_of(&accelerator));
        self
    }

    /// Show an icon next to the label.
    pub fn with_icon(&mut self, icon: tray_core::TrayIcon) -> &mut Self {
        self.core.with_icon(icon);
        self
    }

    fn finish(self) -> (TrayItemId, core_menu::TrayItem, Option<Handler>) {
        let handler = match (self.action, self.on_activate) {
            (None, None) => None,
            (action, on_activate) => Some(Handler {
                action,
                on_activate,
            }),
        };
        (self.id, self.core.build(), handler)
    }
}

/// Translate a GPUI keystroke into the framework-free accelerator the core
/// model and the platform backends consume.
fn accelerator_of(keystroke: &gpui::Keystroke) -> tray_core::TrayAccelerator {
    let mut modifiers = tray_core::TrayModifiers::new();
    modifiers.set_control(keystroke.modifiers.control);
    modifiers.set_alt(keystroke.modifiers.alt);
    modifiers.set_shift(keystroke.modifiers.shift);
    modifiers.set_platform(keystroke.modifiers.platform);
    tray_core::TrayAccelerator::new(modifiers, keystroke.key.to_string())
}

/// The authored tray menu: render structure plus dispatch handlers.
#[derive(Default)]
pub struct TrayMenu {
    entries: Vec<core_menu::TrayEntry>,
    handlers: HandlerMap,
}

impl TrayMenu {
    /// Split the menu into its core structure and its dispatch handlers.
    pub(crate) fn into_parts(self) -> (core_menu::TrayMenu, HandlerMap) {
        (
            core_menu::TrayMenu::from_entries(self.entries),
            self.handlers,
        )
    }
}

/// Builder for [`TrayMenu`], used by [`tray_menu`].
#[derive(Default)]
pub struct TrayMenuBuilder {
    menu: TrayMenu,
    /// Shared with nested submenu builders so auto-generated ids stay unique
    /// across the whole menu.
    next_id: std::rc::Rc<std::cell::Cell<usize>>,
    /// The item started by [`Self::item`], flushed by the next menu-level call.
    pending_builder: Option<TrayItemBuilder>,
}

impl TrayMenuBuilder {
    fn fresh_id(&mut self) -> TrayItemId {
        let n = self.next_id.get();
        self.next_id.set(n + 1);
        TrayItemId::new(format!("__tray_item_{n}"))
    }

    fn flush_pending(&mut self) {
        if let Some(builder) = self.pending_builder.take() {
            let (id, item, handler) = builder.finish();
            if let Some(handler) = handler {
                self.menu.handlers.insert(id, handler);
            }
            self.menu.entries.push(core_menu::TrayEntry::Item(item));
        }
    }

    fn push_dispatched(
        &mut self,
        label: impl Into<String>,
        action: Option<AnyAction>,
        on_activate: Option<Box<dyn FnMut(&mut gpui::App) + Send>>,
        checked: Option<bool>,
    ) -> &mut Self {
        self.flush_pending();
        let id = self.fresh_id();
        let mut builder = core_menu::TrayItem::builder(id.clone(), label);
        if let Some(checked) = checked {
            builder.with_checked(checked);
        }
        if action.is_some() || on_activate.is_some() {
            self.menu.handlers.insert(
                id,
                Handler {
                    action,
                    on_activate,
                },
            );
        }
        self.menu
            .entries
            .push(core_menu::TrayEntry::Item(builder.build()));
        self
    }

    /// Start an item with a stable id. Chain the returned builder's `with_*`
    /// methods; the item is appended when the next menu-level call happens.
    ///
    /// ```ignore
    /// tray_menu(|m| {
    ///     m.item("quit", "Quit").with_action(Quit);
    /// })
    /// ```
    pub fn item(
        &mut self,
        id: impl Into<TrayItemId>,
        label: impl Into<String>,
    ) -> &mut TrayItemBuilder {
        self.flush_pending();
        self.pending_builder = Some(TrayItemBuilder::new(id.into(), label.into()));
        self.pending_builder.as_mut().unwrap()
    }

    /// Append an action item with an automatically generated id.
    pub fn action<A: gpui::Action + Send + Sync + 'static>(
        &mut self,
        action: A,
        label: impl Into<String>,
    ) -> &mut Self {
        self.push_dispatched(label, Some(Arc::new(action)), None, None)
    }

    /// Append a checkable action item with an automatically generated id.
    pub fn check<A: gpui::Action + Send + Sync + 'static>(
        &mut self,
        checked: bool,
        action: A,
        label: impl Into<String>,
    ) -> &mut Self {
        self.push_dispatched(label, Some(Arc::new(action)), None, Some(checked))
    }

    /// Append an item that runs a callback instead of an action.
    pub fn callback(
        &mut self,
        label: impl Into<String>,
        on_activate: Box<dyn FnMut(&mut gpui::App) + Send>,
    ) -> &mut Self {
        self.push_dispatched(label, None, Some(on_activate), None)
    }

    /// Append a separator.
    pub fn separator(&mut self) -> &mut Self {
        self.flush_pending();
        self.menu.entries.push(core_menu::TrayEntry::Separator);
        self
    }

    /// Append a submenu built by the supplied closure.
    pub fn submenu(
        &mut self,
        label: impl Into<String>,
        f: impl FnOnce(&mut TrayMenuBuilder),
    ) -> &mut Self {
        self.flush_pending();
        let mut sub = TrayMenuBuilder {
            menu: TrayMenu::default(),
            // Nested builders share the id counter so auto-generated ids stay
            // unique across the whole menu.
            next_id: std::rc::Rc::clone(&self.next_id),
            pending_builder: None,
        };
        f(&mut sub);
        sub.flush_pending();
        self.menu.handlers.extend(sub.menu.handlers);
        self.menu.entries.push(core_menu::TrayEntry::Submenu(
            core_menu::TraySubmenu::new(label, sub.menu.entries),
        ));
        self
    }

    /// Finish building and return the [`TrayMenu`].
    pub fn build(mut self) -> TrayMenu {
        self.flush_pending();
        self.menu
    }
}

/// Build a [`TrayMenu`] from a closure that populates a [`TrayMenuBuilder`].
///
/// ```ignore
/// use tray_host_gpui::*;
/// let menu = tray_menu(|m| {
///     m.action(Quit, "Quit");
///     m.separator();
///     m.submenu("More", |m| {
///         m.action(ShowWindow, "Show Window");
///     });
/// });
/// # actions!(demo, [Quit, ShowWindow]);
/// ```
pub fn tray_menu(f: impl FnOnce(&mut TrayMenuBuilder)) -> TrayMenu {
    let mut builder = TrayMenuBuilder::default();
    f(&mut builder);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    gpui::actions!(menu_test, [Run, Quit]);

    #[test]
    fn builder_records_handlers_for_dispatched_items() {
        let menu = tray_menu(|m| {
            m.action(Run, "Run");
            m.separator();
            m.item("plain", "Plain");
        });
        assert_eq!(menu.handlers.len(), 1);
        assert!(!menu.handlers.contains_key(&TrayItemId::new("plain")));
    }

    #[test]
    fn submenu_handlers_merge_into_parent() {
        let menu = tray_menu(|m| {
            m.submenu("More", |s| {
                s.action(Run, "Run");
            });
        });
        assert_eq!(menu.handlers.len(), 1);
    }

    #[test]
    fn stable_item_without_dispatch_has_no_handler() {
        let menu = tray_menu(|m| {
            m.item("quit", "Quit");
            m.separator();
        });
        assert!(menu.handlers.is_empty());
    }

    #[test]
    fn callback_registers_handler() {
        let menu = tray_menu(|m| {
            m.callback("Run", Box::new(|_cx: &mut gpui::App| {}));
        });
        assert_eq!(menu.handlers.len(), 1);
    }

    #[test]
    fn check_marks_handler_and_check_state() {
        let menu = tray_menu(|m| {
            m.check(true, Quit, "Flag");
        });
        assert_eq!(menu.handlers.len(), 1);
        let (core, _) = menu.into_parts();
        let resolved = core_menu::resolve_menu(core).unwrap();
        assert_eq!(resolved.entries().len(), 1);
    }
}
