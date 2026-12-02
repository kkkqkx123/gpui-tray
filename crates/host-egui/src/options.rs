use tray_core::options as core_options;

/// Creation-time options for an egui [`crate::Tray`].
///
/// Built through [`TrayOptions::builder`]. Items that cannot safely change at
/// runtime — most notably the left-click behavior, because the Linux backend
/// fixes it when the StatusNotifierItem is registered — are fixed here.
pub struct TrayOptions {
    pub(crate) core: core_options::TrayOptions,
    pub(crate) on_activate: Option<Box<dyn FnMut() + Send>>,
}

impl TrayOptions {
    /// Start building options for a tray with the given id.
    pub fn builder(id: impl Into<tray_core::TrayId>) -> TrayOptionsBuilder {
        TrayOptionsBuilder {
            core: core_options::TrayOptions::builder(id),
            on_activate: None,
        }
    }

    /// The tray id.
    pub fn id(&self) -> &tray_core::TrayId {
        self.core.id()
    }

    /// The configured left-click behavior.
    pub fn left_click(&self) -> core_options::LeftClick {
        self.core.left_click()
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
    on_activate: Option<Box<dyn FnMut() + Send>>,
}

impl TrayOptionsBuilder {
    /// Set what a left click (activation) does. Defaults to
    /// [`tray_core::options::LeftClick::Menu`].
    pub fn with_left_click(mut self, behavior: core_options::LeftClick) -> Self {
        self.core = self.core.with_left_click(behavior);
        self
    }

    /// Run a callback when the tray icon is activated while the left-click
    /// behavior dispatches. Ignored when the behavior opens the menu.
    pub fn with_on_activate(mut self, callback: impl FnMut() + Send + 'static) -> Self {
        self.on_activate = Some(Box::new(callback));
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
            on_activate: self.on_activate,
        }
    }
}
