//! Host creation-time options for a tray.
//!
//! The structure (id, title, tooltip, icon) is the framework-free
//! [`tray_core::options`] model; the left-click behavior is the host's own
//! type because the dispatch variant carries a GPUI action.

use tray_core::options as core_options;

use crate::menu::AnyAction;

/// Behavior triggered when the tray icon is activated (typically a left click).
///
/// Fixed at creation time through [`TrayOptionsBuilder::with_left_click`]:
/// the Linux backend bakes the choice into the StatusNotifierItem at
/// registration, so it cannot change while the tray exists. To change the
/// behavior, remove the tray and create a new one.
pub enum LeftClick {
    /// The left click does nothing.
    None,
    /// Open the tray menu. On Linux the desktop shell draws the menu; on
    /// macOS/Windows the left click opens it. The menu stays reachable via
    /// right click.
    Menu,
    /// Dispatch an action when the tray icon is activated.
    Action(AnyAction),
}

/// Clone support: the stored action is shared behind an `Arc`.
impl Clone for LeftClick {
    fn clone(&self) -> Self {
        match self {
            LeftClick::None => LeftClick::None,
            LeftClick::Menu => LeftClick::Menu,
            LeftClick::Action(a) => LeftClick::Action(std::sync::Arc::clone(a)),
        }
    }
}

/// Creation-time options for a [`Tray`](crate::Tray).
///
/// Built through [`TrayOptions::builder`]. Items that cannot safely change at
/// runtime — most notably the left-click behavior, because the Linux backend
/// fixes it when the StatusNotifierItem is registered — are fixed here.
pub struct TrayOptions {
    pub(crate) core: core_options::TrayOptions,
    pub(crate) left_click: LeftClick,
    pub(crate) left_action: Option<AnyAction>,
}

impl TrayOptions {
    /// Start building options for a tray with the given id.
    pub fn builder(id: impl Into<tray_core::TrayId>) -> TrayOptionsBuilder {
        TrayOptionsBuilder {
            core: core_options::TrayOptions::builder(id),
            left_click: LeftClick::Menu,
            left_action: None,
        }
    }

    /// The tray id.
    pub fn id(&self) -> &tray_core::TrayId {
        self.core.id()
    }

    /// The configured left-click behavior.
    pub fn left_click(&self) -> &LeftClick {
        &self.left_click
    }

    /// The configured title, if any.
    pub fn title(&self) -> Option<&str> {
        self.core.title()
    }

    /// The configured tooltip, if any.
    pub fn tooltip(&self) -> Option<&str> {
        self.core.tooltip()
    }

    /// The configured icon, if any.
    pub fn icon(&self) -> Option<&tray_core::TrayIcon> {
        self.core.icon()
    }
}

/// Builder for [`TrayOptions`].
pub struct TrayOptionsBuilder {
    core: core_options::TrayOptionsBuilder,
    left_click: LeftClick,
    left_action: Option<AnyAction>,
}

impl TrayOptionsBuilder {
    /// Set what a left click (activation) does. Defaults to
    /// [`LeftClick::Menu`].
    pub fn with_left_click(mut self, behavior: LeftClick) -> Self {
        let core_behavior = match &behavior {
            LeftClick::None => core_options::LeftClick::None,
            LeftClick::Menu => core_options::LeftClick::Menu,
            LeftClick::Action(action) => {
                self.left_action = Some(std::sync::Arc::clone(action));
                core_options::LeftClick::Dispatch
            }
        };
        self.core = self.core.with_left_click(core_behavior);
        self.left_click = behavior;
        self
    }

    /// Set the initial title (Linux/macOS).
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.core = self.core.with_title(title);
        self
    }

    /// Set the initial tooltip.
    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        self.core = self.core.with_tooltip(tooltip);
        self
    }

    /// Set the initial icon.
    pub fn with_icon(mut self, icon: tray_core::TrayIcon) -> Self {
        self.core = self.core.with_icon(icon);
        self
    }

    /// Finish building.
    pub fn build(self) -> TrayOptions {
        TrayOptions {
            core: self.core.build(),
            left_click: self.left_click,
            left_action: self.left_action,
        }
    }
}
