//! Host creation-time options for a CPUI tray.
//!
//! The structure (id, title, tooltip, icon) is the framework-free
//! [`tray_core::options`] model; the left-click behavior is the host's own
//! type because the dispatch variants carry a CPUI action or callback.

use cpui::{Action, Ui};
use tray_core::options as core_options;

use crate::menu::{ActionTrigger, ItemCallback, trigger_of};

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
    /// Trigger a CPUI action when the tray icon is activated.
    Action(ActionTrigger),
    /// Run a callback with the pumping `Ui` when the tray icon is activated.
    Callback(ItemCallback),
}

/// Creation-time options for a [`Tray`](crate::Tray).
///
/// Built through [`TrayOptions::builder`]. Items that cannot safely change at
/// runtime — most notably the left-click behavior — are fixed here.
pub struct TrayOptions {
    pub(crate) core: core_options::TrayOptions,
    pub(crate) left_click: LeftClick,
}

impl TrayOptions {
    /// Start building options for a tray with the given id.
    pub fn builder(id: impl Into<tray_core::TrayId>) -> TrayOptionsBuilder {
        TrayOptionsBuilder {
            core: core_options::TrayOptions::builder(id),
            left_click: LeftClick::Menu,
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
}

impl TrayOptionsBuilder {
    /// Set what a left click (activation) does. Defaults to
    /// [`LeftClick::Menu`].
    pub fn with_left_click(mut self, behavior: LeftClick) -> Self {
        let core_behavior = match &behavior {
            LeftClick::None => core_options::LeftClick::None,
            LeftClick::Menu => core_options::LeftClick::Menu,
            LeftClick::Action(_) | LeftClick::Callback(_) => core_options::LeftClick::Dispatch,
        };
        self.core = self.core.with_left_click(core_behavior);
        self.left_click = behavior;
        self
    }

    /// Trigger a CPUI action on left click. Equivalent to
    /// `with_left_click(LeftClick::Action(...))`.
    pub fn with_left_action<A: Action + Send + Sync + 'static>(self, action: A) -> Self {
        self.with_left_click(LeftClick::Action(trigger_of(action)))
    }

    /// Run a callback with the pumping `Ui` on left click. Equivalent to
    /// `with_left_click(LeftClick::Callback(...))`.
    pub fn with_left_callback<F>(self, callback: F) -> Self
    where
        F: for<'a> FnMut(&mut Ui<'a>) + Send + 'static,
    {
        self.with_left_click(LeftClick::Callback(Box::new(callback)))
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builder_defaults_to_menu() {
        let options = TrayOptions::builder("com.example.tray").build();
        assert_eq!(options.id().as_str(), "com.example.tray");
        assert!(matches!(options.left_click(), LeftClick::Menu));
        assert!(options.title().is_none());
    }

    #[test]
    fn left_action_maps_to_dispatch() {
        #[derive(Clone, Copy, PartialEq, Eq)]
        struct Show;
        impl Action for Show {
            fn name(self) -> &'static str {
                "show"
            }
            fn all() -> &'static [Self] {
                &[Show]
            }
        }
        let options = TrayOptions::builder("com.example.tray")
            .with_left_action(Show)
            .build();
        assert!(matches!(options.left_click(), LeftClick::Action(_)));
        assert_eq!(options.core.left_click(), core_options::LeftClick::Dispatch);
    }
}
