//! CPUI tray menu: the authored menu DSL with action dispatch targets.
//!
//! The structure (ids, labels, check states, accelerators, icons) is the
//! framework-free [`tray_core::menu`] model; this module pairs each item with
//! its dispatch target — either a CPUI [`Action`](cpui::Action) or a plain
//! callback — keyed by the same [`TrayItemId`].
//!
//! [`cpui::Action`] is `Copy + Eq + 'static` and deliberately **not**
//! dyn-compatible, so an action cannot be stored as `Arc<dyn Action>` the way
//! the GPUI host stores its actions. Instead, [`with_action`](TrayItemBuilder::with_action)
//! captures the action into an [`ActionTrigger`] closure at build time, and
//! [`Tray::pump`](crate::Tray::pump) fires it via `Ui::trigger` on the pumping
//! frame.

use std::collections::HashMap;

use cpui::{Action, Key, KeyCode, Shortcut, Ui};
use tray_core::menu::{self as core_menu, TrayItemId};

/// A boxed CPUI action trigger, run inside [`crate::Tray::pump`].
///
/// `Send + Sync` lets the trigger live behind the shared dispatch state;
/// capturing a `Copy` action makes the closure an `Fn`, so it can fire on
/// every activation without being consumed.
pub type ActionTrigger = Box<dyn for<'a> Fn(&mut Ui<'a>) + Send + Sync + 'static>;

/// A boxed menu-item callback, run inside [`crate::Tray::pump`] with the
/// pumping frame's `Ui`.
pub type ItemCallback = Box<dyn for<'a> FnMut(&mut Ui<'a>) + Send + 'static>;

/// Dispatch handler kept alive for the lifetime of a rendered menu.
pub(crate) struct Handler {
    pub(crate) action: Option<ActionTrigger>,
    pub(crate) on_activate: Option<ItemCallback>,
}

/// The dispatch handlers of one resolved menu, keyed by item id.
pub(crate) type HandlerMap = HashMap<TrayItemId, Handler>;

/// Wrap a CPUI action as an [`ActionTrigger`].
pub(crate) fn trigger_of<A: Action + Send + Sync + 'static>(action: A) -> ActionTrigger {
    Box::new(move |ui: &mut Ui| {
        ui.trigger(action);
    })
}

/// Translate a CPUI shortcut into the framework-free accelerator the core
/// model and the platform backends consume.
///
/// Modifier mapping is `ctrl` to control, `alt` to alt, `shift` to shift, and
/// `cmd` to platform (Command on macOS, Super elsewhere). Keys CPUI cannot
/// name fall back to a name that never matches a real accelerator, mirroring
/// [`cpui_key_name`] and the `hotkey_from_cpui` helper of the sibling
/// `global-hotkey-host-cpui` crate.
pub fn accelerator_from_cpui(shortcut: Shortcut) -> tray_core::TrayAccelerator {
    let mut modifiers = tray_core::TrayModifiers::new();
    modifiers.set_control(shortcut.mods.ctrl);
    modifiers.set_alt(shortcut.mods.alt);
    modifiers.set_shift(shortcut.mods.shift);
    modifiers.set_platform(shortcut.mods.cmd);
    tray_core::TrayAccelerator::new(modifiers, cpui_key_name(shortcut.key))
}

/// The key name a shortcut contributes to an accelerator.
fn cpui_key_name(key: KeyCode) -> String {
    match key {
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Named(Key::Backspace) => "backspace".to_owned(),
        KeyCode::Named(Key::Delete) => "delete".to_owned(),
        KeyCode::Named(Key::Left | Key::WordLeft) => "left".to_owned(),
        KeyCode::Named(Key::Right | Key::WordRight) => "right".to_owned(),
        KeyCode::Named(Key::Up) => "up".to_owned(),
        KeyCode::Named(Key::Down) => "down".to_owned(),
        KeyCode::Named(Key::Home) => "home".to_owned(),
        KeyCode::Named(Key::End) => "end".to_owned(),
        KeyCode::Named(Key::Enter) => "enter".to_owned(),
        KeyCode::Named(Key::Tab) => "tab".to_owned(),
        KeyCode::Named(Key::Space) => "space".to_owned(),
        KeyCode::Named(Key::Escape) => "escape".to_owned(),
        KeyCode::Named(Key::PageUp) => "pageup".to_owned(),
        KeyCode::Named(Key::PageDown) => "pagedown".to_owned(),
        KeyCode::Named(Key::SelectAll) => "a".to_owned(),
        KeyCode::Named(Key::Copy) => "c".to_owned(),
        KeyCode::Named(Key::Cut) => "x".to_owned(),
        KeyCode::Named(Key::F1) => "f1".to_owned(),
        KeyCode::Named(Key::F2) => "f2".to_owned(),
        KeyCode::Named(Key::F3) => "f3".to_owned(),
        KeyCode::Named(Key::F4) => "f4".to_owned(),
        KeyCode::Named(Key::F5) => "f5".to_owned(),
        KeyCode::Named(Key::F6) => "f6".to_owned(),
        KeyCode::Named(Key::F7) => "f7".to_owned(),
        KeyCode::Named(Key::F8) => "f8".to_owned(),
        KeyCode::Named(Key::F9) => "f9".to_owned(),
        KeyCode::Named(Key::F10) => "f10".to_owned(),
        KeyCode::Named(Key::F11) => "f11".to_owned(),
        KeyCode::Named(Key::F12) => "f12".to_owned(),
        // `cpui::Key` is `#[non_exhaustive]`: future keys fall back to a name
        // that never matches a real accelerator instead of breaking the build.
        KeyCode::Named(_) => "unknown".to_owned(),
    }
}

/// Builder for a menu item with a CPUI dispatch target.
///
/// Chain `with_action` or `with_callback` with the structural `with_*`
/// methods; the item is appended when the next menu-level call happens.
pub struct TrayItemBuilder {
    id: TrayItemId,
    core: core_menu::TrayItemBuilder,
    action: Option<ActionTrigger>,
    on_activate: Option<ItemCallback>,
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

    /// Trigger a CPUI action when the item is activated.
    pub fn with_action<A: Action + Send + Sync + 'static>(&mut self, action: A) -> &mut Self {
        self.action = Some(trigger_of(action));
        self
    }

    /// Run a callback with the pumping frame's `Ui` when the item is
    /// activated; used when there is no action.
    pub fn with_callback<F>(&mut self, callback: F) -> &mut Self
    where
        F: for<'a> FnMut(&mut Ui<'a>) + Send + 'static,
    {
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

    /// Show a shortcut next to the label, from a CPUI shortcut.
    pub fn with_accelerator(&mut self, accelerator: Shortcut) -> &mut Self {
        self.core.with_accelerator(accelerator_from_cpui(accelerator));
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

/// The authored CPUI tray menu: render structure plus dispatch handlers.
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
        action: Option<ActionTrigger>,
        on_activate: Option<ItemCallback>,
        checked: Option<bool>,
    ) -> &mut Self {
        self.flush_pending();
        let id = self.fresh_id();
        let mut builder = core_menu::TrayItem::builder(id.clone(), label);
        if let Some(checked) = checked {
            builder.with_checked(checked);
        }
        if action.is_some() || on_activate.is_some() {
            self.menu
                .handlers
                .insert(id, Handler { action, on_activate });
        }
        self.menu
            .entries
            .push(core_menu::TrayEntry::Item(builder.build()));
        self
    }

    /// Start an item with a stable id. Chain the returned builder's `with_*`
    /// methods; the item is appended when the next menu-level call happens.
    /// ```ignore
    /// tray_menu(|m| {
    ///     m.item("quit", "Quit").with_action(Quit);
    /// });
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

    /// Append an item that triggers a CPUI action, with an auto-generated id.
    pub fn action<A: Action + Send + Sync + 'static>(
        &mut self,
        action: A,
        label: impl Into<String>,
    ) -> &mut Self {
        self.push_dispatched(label, Some(trigger_of(action)), None, None)
    }

    /// Append a checkable action item with an auto-generated id.
    pub fn check<A: Action + Send + Sync + 'static>(
        &mut self,
        checked: bool,
        action: A,
        label: impl Into<String>,
    ) -> &mut Self {
        self.push_dispatched(label, Some(trigger_of(action)), None, Some(checked))
    }

    /// Append an item that runs a callback with the pumping `Ui`.
    pub fn callback<F>(&mut self, label: impl Into<String>, callback: F) -> &mut Self
    where
        F: for<'a> FnMut(&mut Ui<'a>) + Send + 'static,
    {
        self.push_dispatched(label, None, Some(Box::new(callback)), None)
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
/// ```ignore
/// use tray_host_cpui::*;
/// let menu = tray_menu(|m| {
///     m.action(Quit, "Quit");
///     m.separator();
///     m.submenu("More", |m| {
///         m.action(ShowWindow, "Show Window");
///     });
/// });
/// ```
pub fn tray_menu(f: impl FnOnce(&mut TrayMenuBuilder)) -> TrayMenu {
    let mut builder = TrayMenuBuilder::default();
    f(&mut builder);
    builder.build()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq)]
    struct Run;
    impl Action for Run {
        fn name(self) -> &'static str {
            "run"
        }
        fn all() -> &'static [Self] {
            &[Run]
        }
    }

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
            m.callback("Run", |_ui: &mut Ui| {});
        });
        assert_eq!(menu.handlers.len(), 1);
    }

    #[test]
    fn check_marks_handler_and_check_state() {
        let menu = tray_menu(|m| {
            m.check(true, Run, "Flag");
        });
        assert_eq!(menu.handlers.len(), 1);
        let (core, _) = menu.into_parts();
        let resolved = core_menu::resolve_menu(core).unwrap();
        assert_eq!(resolved.entries().len(), 1);
    }

    #[test]
    fn accelerator_from_cpui_maps_modifiers() {
        let shortcut = Shortcut::parse("ctrl-shift-t").unwrap();
        let accelerator = accelerator_from_cpui(shortcut);
        assert!(accelerator.modifiers().control());
        assert!(accelerator.modifiers().shift());
        assert_eq!(accelerator.key(), "t");
    }
}
