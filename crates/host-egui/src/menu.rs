use tray_core::menu::{self as core_menu, TrayItemId};

use crate::dispatch::HandlerMap;

/// Builder for a menu item with an egui callback.
///
/// Chain `with_callback` with the structural `with_*` methods; the item is
/// appended when the next menu-level call happens.
pub struct TrayItemBuilder {
    id: TrayItemId,
    core: core_menu::TrayItemBuilder,
    on_activate: Option<Box<dyn FnMut() + Send>>,
}

impl TrayItemBuilder {
    fn new(id: TrayItemId, label: String) -> Self {
        Self {
            core: core_menu::TrayItem::builder(id.clone(), label),
            id,
            on_activate: None,
        }
    }

    /// Run a callback when the item is activated.
    pub fn with_callback(
        &mut self,
        callback: impl FnMut() + Send + 'static,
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
    pub fn with_accelerator(&mut self, accelerator: tray_core::TrayAccelerator) -> &mut Self {
        self.core.with_accelerator(accelerator);
        self
    }

    /// Show an icon next to the label.
    pub fn with_icon(&mut self, icon: tray_core::TrayIcon) -> &mut Self {
        self.core.with_icon(icon);
        self
    }

    fn finish(self) -> (TrayItemId, core_menu::TrayItem, Option<Box<dyn FnMut() + Send>>) {
        (self.id, self.core.build(), self.on_activate)
    }
}

/// The authored egui tray menu: render structure plus callbacks.
#[derive(Default)]
pub struct TrayMenu {
    entries: Vec<core_menu::TrayEntry>,
    handlers: HandlerMap,
}

impl TrayMenu {
    /// Split the menu into its core structure and its callbacks.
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

    fn push_callback(
        &mut self,
        label: impl Into<String>,
        on_activate: Box<dyn FnMut() + Send>,
    ) -> &mut Self {
        self.flush_pending();
        let id = self.fresh_id();
        let builder = core_menu::TrayItem::builder(id.clone(), label);
        self.menu.handlers.insert(id, on_activate);
        self.menu
            .entries
            .push(core_menu::TrayEntry::Item(builder.build()));
        self
    }

    /// Start an item with a stable id. Chain the returned builder's `with_*`
    /// methods; the item is appended when the next menu-level call happens.
    pub fn item(
        &mut self,
        id: impl Into<TrayItemId>,
        label: impl Into<String>,
    ) -> &mut TrayItemBuilder {
        self.flush_pending();
        self.pending_builder = Some(TrayItemBuilder::new(id.into(), label.into()));
        self.pending_builder.as_mut().unwrap()
    }

    /// Append an item that runs a callback, with an automatically generated id.
    pub fn callback(
        &mut self,
        label: impl Into<String>,
        on_activate: impl FnMut() + Send + 'static,
    ) -> &mut Self {
        self.push_callback(label, Box::new(on_activate))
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
pub fn tray_menu(f: impl FnOnce(&mut TrayMenuBuilder)) -> TrayMenu {
    let mut builder = TrayMenuBuilder::default();
    f(&mut builder);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_records_handlers_for_dispatched_items() {
        let menu = tray_menu(|m| {
            m.callback("Run", || {});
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
                s.callback("Run", || {});
            });
        });
        assert_eq!(menu.handlers.len(), 1);
    }

    #[test]
    fn stable_item_without_callback_has_no_handler() {
        let menu = tray_menu(|m| {
            m.item("quit", "Quit");
            m.separator();
        });
        assert!(menu.handlers.is_empty());
    }

    #[test]
    fn item_builder_callback_registers_handler() {
        let mut builder = TrayMenuBuilder::default();
        builder.item("run", "Run").with_callback(|| {});
        builder.separator();
        let menu = builder.build();
        assert_eq!(menu.handlers.len(), 1);
    }

    #[test]
    fn check_state_resolves() {
        let mut builder = TrayMenuBuilder::default();
        builder
            .item("flag", "Flag")
            .with_checked(true)
            .with_callback(|| {});
        builder.separator();
        let (core, _) = builder.build().into_parts();
        let resolved = core_menu::resolve_menu(core).unwrap();
        assert_eq!(resolved.entries().len(), 1);
    }

    #[test]
    fn handlers_map_type_stays_send() {
        fn assert_send<T: Send>() {}
        assert_send::<std::collections::HashMap<TrayItemId, Box<dyn FnMut() + Send>>>();
    }
}
