//! Tray menu model: a platform-agnostic description of items, submenus and
//! separators, plus the builder used from application code.
//!
//! The authored model ([`TrayMenu`]) carries only render data. Before a menu
//! reaches a backend it is resolved into a cloneable, callback-free snapshot
//! ([`ResolvedMenu`]); duplicate ids are rejected during resolution. Action
//! dispatch targets and callbacks live in the host adapter, keyed by the
//! same [`TrayItemId`]s.

use std::collections::HashMap;

use crate::error::TrayError;
use crate::icon::TrayIcon;

/// A stable identifier for a tray menu item, echoed back in
/// [`crate::event::TrayEvent::MenuItemActivated`] so the host can map a click
/// to the originating item without comparing labels.
///
/// Ids must be unique within one menu; resolution rejects duplicates. Ids must
/// not contain `:` — the native backends combine the tray id and the item id
/// into a single native identifier using that separator.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TrayItemId {
    id: String,
}

impl TrayItemId {
    /// Create an item id.
    pub fn new(id: impl Into<String>) -> Self {
        Self { id: id.into() }
    }

    /// The identifier as a string.
    pub fn as_str(&self) -> &str {
        &self.id
    }
}

impl From<&str> for TrayItemId {
    fn from(s: &str) -> Self {
        Self::new(s)
    }
}

impl From<String> for TrayItemId {
    fn from(s: String) -> Self {
        Self::new(s)
    }
}

impl std::fmt::Display for TrayItemId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.id)
    }
}

/// Modifier keys for a menu accelerator, independent of any UI framework.
///
/// `platform` is the Command key on macOS and the Super/Windows key
/// elsewhere. Host adapters translate their framework's keystroke type into
/// this structure when the application attaches an accelerator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TrayModifiers {
    control: bool,
    alt: bool,
    shift: bool,
    platform: bool,
}

impl TrayModifiers {
    /// No modifiers held.
    pub fn new() -> Self {
        Self::default()
    }

    /// Whether the control modifier is held.
    pub fn control(&self) -> bool {
        self.control
    }

    /// Whether the alt (option) modifier is held.
    pub fn alt(&self) -> bool {
        self.alt
    }

    /// Whether the shift modifier is held.
    pub fn shift(&self) -> bool {
        self.shift
    }

    /// Whether the platform modifier (Command on macOS, Super elsewhere) is
    /// held.
    pub fn platform(&self) -> bool {
        self.platform
    }

    /// Set the control modifier.
    pub fn set_control(&mut self, held: bool) {
        self.control = held;
    }

    /// Set the alt (option) modifier.
    pub fn set_alt(&mut self, held: bool) {
        self.alt = held;
    }

    /// Set the shift modifier.
    pub fn set_shift(&mut self, held: bool) {
        self.shift = held;
    }

    /// Set the platform modifier.
    pub fn set_platform(&mut self, held: bool) {
        self.platform = held;
    }
}

/// A menu accelerator: modifier keys plus the (non-modifier) key, in
/// framework-native key naming (`"a"`, `"f1"`, `"space"`, `"left"`, …).
///
/// Display only — an accelerator never grabs a system shortcut. Backends
/// render it next to the label; the exact presentation follows the platform.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayAccelerator {
    modifiers: TrayModifiers,
    key: String,
}

impl TrayAccelerator {
    /// Create an accelerator from its modifiers and key.
    pub fn new(modifiers: TrayModifiers, key: impl Into<String>) -> Self {
        Self {
            modifiers,
            key: key.into(),
        }
    }

    /// The modifier keys.
    pub fn modifiers(&self) -> TrayModifiers {
        self.modifiers
    }

    /// The (non-modifier) key.
    pub fn key(&self) -> &str {
        &self.key
    }
}

/// An entry in the authored tray menu: a leaf item, a submenu, or a separator.
pub enum TrayEntry {
    /// A horizontal rule between entries.
    Separator,
    /// A nested menu.
    Submenu(TraySubmenu),
    /// A leaf item.
    Item(TrayItem),
}

/// A labeled submenu container.
pub struct TraySubmenu {
    label: String,
    entries: Vec<TrayEntry>,
}

impl TraySubmenu {
    /// Create a submenu from its label and entries.
    pub fn new(label: impl Into<String>, entries: Vec<TrayEntry>) -> Self {
        Self {
            label: label.into(),
            entries,
        }
    }

    /// The label the platform shows for the submenu.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The entries the submenu holds, in display order.
    pub fn entries(&self) -> &[TrayEntry] {
        &self.entries
    }
}

/// The authored tray menu.
#[derive(Default)]
pub struct TrayMenu {
    entries: Vec<TrayEntry>,
}

impl TrayMenu {
    /// An empty menu.
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a menu from already-assembled entries.
    pub fn from_entries(entries: Vec<TrayEntry>) -> Self {
        Self { entries }
    }

    /// The entries of the menu, in display order.
    pub fn entries(&self) -> &[TrayEntry] {
        &self.entries
    }
}

/// A menu entry carrying render data only. Dispatch targets (actions and
/// callbacks) live in the host adapter, keyed by [`TrayItem::id`].
///
/// Construct through [`TrayItem::builder`].
pub struct TrayItem {
    id: TrayItemId,
    label: String,
    enabled: bool,
    checked: Option<bool>,
    accelerator: Option<TrayAccelerator>,
    icon: Option<TrayIcon>,
}

impl TrayItem {
    /// Start building an item with a stable id and label.
    pub fn builder(id: impl Into<TrayItemId>, label: impl Into<String>) -> TrayItemBuilder {
        TrayItemBuilder {
            item: Self {
                id: id.into(),
                label: label.into(),
                enabled: true,
                checked: None,
                accelerator: None,
                icon: None,
            },
        }
    }

    /// The identifier echoed back on activation.
    pub fn id(&self) -> &TrayItemId {
        &self.id
    }

    /// The label the platform shows for the item.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the item can be activated.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The check state of the item; `Some` renders it as a checkable item.
    pub fn checked(&self) -> Option<bool> {
        self.checked
    }

    /// The shortcut the platform shows next to the label. Display only — this
    /// is not a global hotkey.
    pub fn accelerator(&self) -> Option<&TrayAccelerator> {
        self.accelerator.as_ref()
    }

    /// The icon the platform shows next to the label.
    pub fn icon(&self) -> Option<&TrayIcon> {
        self.icon.as_ref()
    }
}

/// Builder for [`TrayItem`], created by [`TrayItem::builder`].
pub struct TrayItemBuilder {
    item: TrayItem,
}

impl TrayItemBuilder {
    /// Set whether the item can be activated.
    pub fn with_enabled(&mut self, enabled: bool) -> &mut Self {
        self.item.enabled = enabled;
        self
    }

    /// Render the item with a check state.
    pub fn with_checked(&mut self, checked: bool) -> &mut Self {
        self.item.checked = Some(checked);
        self
    }

    /// Show a shortcut next to the label.
    pub fn with_accelerator(&mut self, accelerator: TrayAccelerator) -> &mut Self {
        self.item.accelerator = Some(accelerator);
        self
    }

    /// Show an icon next to the label.
    pub fn with_icon(&mut self, icon: TrayIcon) -> &mut Self {
        self.item.icon = Some(icon);
        self
    }

    /// Finish building.
    pub fn build(self) -> TrayItem {
        self.item
    }
}

/// Builder for [`TrayMenu`], used directly or driven by a host adapter that
/// records dispatch targets alongside the structure.
#[derive(Default)]
pub struct TrayMenuBuilder {
    menu: TrayMenu,
    /// The item started by [`Self::item`], flushed by the next menu-level call.
    pending_builder: Option<TrayItemBuilder>,
}

impl TrayMenuBuilder {
    fn flush_pending(&mut self) {
        if let Some(builder) = self.pending_builder.take() {
            self.menu.entries.push(TrayEntry::Item(builder.build()));
        }
    }

    /// Append a finished item.
    pub fn push_item(&mut self, item: TrayItem) -> &mut Self {
        self.flush_pending();
        self.menu.entries.push(TrayEntry::Item(item));
        self
    }

    /// Append a submenu assembled from already-built entries.
    pub fn push_submenu(
        &mut self,
        label: impl Into<String>,
        entries: Vec<TrayEntry>,
    ) -> &mut Self {
        self.flush_pending();
        self.menu
            .entries
            .push(TrayEntry::Submenu(TraySubmenu::new(label, entries)));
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
        self.pending_builder = Some(TrayItemBuilder {
            item: TrayItem::builder(id, label).build(),
        });
        self.pending_builder.as_mut().unwrap()
    }

    /// Append a separator.
    pub fn separator(&mut self) -> &mut Self {
        self.flush_pending();
        self.menu.entries.push(TrayEntry::Separator);
        self
    }

    /// Append a submenu built by the supplied closure.
    pub fn submenu(
        &mut self,
        label: impl Into<String>,
        f: impl FnOnce(&mut TrayMenuBuilder),
    ) -> &mut Self {
        self.flush_pending();
        let mut sub = TrayMenuBuilder::default();
        f(&mut sub);
        self.menu.entries.push(TrayEntry::Submenu(TraySubmenu::new(
            label,
            sub.menu.entries,
        )));
        self
    }

    /// Finish building and return the [`TrayMenu`].
    pub fn build(mut self) -> TrayMenu {
        self.flush_pending();
        self.menu
    }
}

/// A cloneable, callback-free menu snapshot handed to the backends.
#[derive(Clone)]
pub struct ResolvedMenu {
    pub(crate) entries: Vec<ResolvedEntry>,
}

impl ResolvedMenu {
    /// The resolved entries, in display order.
    pub fn entries(&self) -> &[ResolvedEntry] {
        &self.entries
    }

    /// An empty snapshot.
    pub fn empty() -> Self {
        Self { entries: Vec::new() }
    }
}

/// A resolved entry: leaf item, submenu, or separator.
#[derive(Clone)]
pub enum ResolvedEntry {
    /// A horizontal rule.
    Separator,
    /// A nested menu.
    Submenu(ResolvedSubmenu),
    /// A leaf item.
    Item(ResolvedItem),
}

/// A resolved submenu.
#[derive(Clone)]
pub struct ResolvedSubmenu {
    pub(crate) label: String,
    pub(crate) entries: Vec<ResolvedEntry>,
}

impl ResolvedSubmenu {
    /// The label the platform shows for the submenu.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// The resolved entries of the submenu.
    pub fn entries(&self) -> &[ResolvedEntry] {
        &self.entries
    }
}

/// A resolved leaf item: render data only, no dispatch targets.
#[derive(Clone)]
pub struct ResolvedItem {
    pub(crate) id: TrayItemId,
    pub(crate) label: String,
    pub(crate) enabled: bool,
    pub(crate) checked: Option<bool>,
    pub(crate) accelerator: Option<TrayAccelerator>,
    pub(crate) icon: Option<TrayIcon>,
}

impl ResolvedItem {
    /// The identifier echoed back on activation.
    pub fn id(&self) -> &TrayItemId {
        &self.id
    }

    /// The label the platform shows for the item.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// Whether the item can be activated.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// The check state; `Some` renders it as a checkable item.
    pub fn checked(&self) -> Option<bool> {
        self.checked
    }

    /// The shortcut displayed next to the label.
    pub fn accelerator(&self) -> Option<&TrayAccelerator> {
        self.accelerator.as_ref()
    }

    /// The icon displayed next to the label.
    pub fn icon(&self) -> Option<&TrayIcon> {
        self.icon.as_ref()
    }
}

/// Resolve an authored menu into a render-safe snapshot. Duplicate ids are
/// rejected here, before any native call; dispatch targets stay with the
/// host adapter, keyed by the same ids.
pub fn resolve_menu(menu: TrayMenu) -> Result<ResolvedMenu, TrayError> {
    let mut seen = HashMap::new();
    let entries = resolve_entries(menu.entries, &mut seen)?;
    Ok(ResolvedMenu { entries })
}

fn resolve_entries(
    entries: Vec<TrayEntry>,
    seen: &mut HashMap<TrayItemId, ()>,
) -> Result<Vec<ResolvedEntry>, TrayError> {
    entries
        .into_iter()
        .map(|entry| match entry {
            TrayEntry::Separator => Ok(ResolvedEntry::Separator),
            TrayEntry::Submenu(sub) => {
                let sub_entries = resolve_entries(sub.entries, seen)?;
                Ok(ResolvedEntry::Submenu(ResolvedSubmenu {
                    label: sub.label,
                    entries: sub_entries,
                }))
            }
            TrayEntry::Item(item) => {
                let id = item.id.clone();
                if seen.contains_key(&id) {
                    return Err(TrayError::InvalidMenu(
                        format!("duplicate item id `{id}`"),
                    ));
                }
                if id.as_str().contains(':') {
                    return Err(TrayError::InvalidMenu(
                        format!("item id `{id}` must not contain `:`"),
                    ));
                }
                seen.insert(id.clone(), ());
                Ok(ResolvedEntry::Item(ResolvedItem {
                    id,
                    label: item.label,
                    enabled: item.enabled,
                    checked: item.checked,
                    accelerator: item.accelerator,
                    icon: item.icon,
                }))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu_with(entries: Vec<TrayEntry>) -> TrayMenu {
        TrayMenu::from_entries(entries)
    }

    #[test]
    fn resolve_accepts_stable_ids() {
        let quit = TrayItem::builder("quit", "Quit").build();
        let menu = menu_with(vec![TrayEntry::Item(quit)]);
        let render = resolve_menu(menu).unwrap();
        assert_eq!(render.entries.len(), 1);
    }

    #[test]
    fn resolve_rejects_duplicate_ids() {
        let item = || TrayEntry::Item(TrayItem::builder("quit", "Quit").build());
        let menu = menu_with(vec![item(), item()]);
        assert!(resolve_menu(menu).is_err());
    }

    #[test]
    fn resolve_rejects_colon_in_ids() {
        let item = TrayItem::builder("a:b", "Bad").build();
        let menu = menu_with(vec![TrayEntry::Item(item)]);
        assert!(resolve_menu(menu).is_err());
    }

    #[test]
    fn builder_nests_submenu_items() {
        let mut builder = TrayMenuBuilder::default();
        builder.push_item(TrayItem::builder("quit", "Quit").build());
        builder.separator();
        builder.push_submenu(
            "More",
            vec![TrayEntry::Item(
                TrayItem::builder("show", "Show").build(),
            )],
        );
        let render = resolve_menu(builder.build()).unwrap();
        assert_eq!(render.entries.len(), 3);
    }

    #[test]
    fn builder_pending_item_flushes_on_next_call() {
        let mut builder = TrayMenuBuilder::default();
        builder
            .item("quit", "Quit")
            .with_enabled(false)
            .with_checked(true);
        builder.separator();
        let render = resolve_menu(builder.build()).unwrap();
        assert_eq!(render.entries.len(), 2);
        let ResolvedEntry::Item(item) = &render.entries[0] else {
            panic!("expected a single menu item");
        };
        assert_eq!(item.id.as_str(), "quit");
        assert!(!item.is_enabled());
        assert_eq!(item.checked(), Some(true));
    }
}
