pub mod builder;
pub mod common;
pub mod event;
pub mod panel;

// Re-export for macro usage
#[doc(hidden)]
pub use objc2;
#[doc(hidden)]
pub use objc2_app_kit;
#[doc(hidden)]
pub use objc2_foundation;
#[doc(hidden)]
pub use pastey;

use std::{
    any::Any,
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
};

use objc2::runtime::ProtocolObject;
use objc2_app_kit::NSWindowDelegate;
use tauri::{
    plugin::{Builder, TauriPlugin},
    Manager, Runtime, WebviewWindow,
};

pub use builder::{
    CollectionBehavior, PanelBuilder, PanelLevel, ResizeDirection, StyleMask, TrackingAreaOptions,
};

// Re-export commonly used types for convenience
pub use objc2::runtime::AnyObject;
pub use objc2_app_kit::{NSPanel, NSResponder, NSView, NSWindow};
pub use objc2_foundation::{NSNotification, NSObject, NSPoint, NSRect, NSSize};

/// An error raised by AppKit while changing a panel's style mask.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum StyleMaskError {
    /// AppKit rejected the requested style mask with an Objective-C exception.
    ObjectiveCException(String),
    /// AppKit raised an Objective-C exception without an exception object.
    UnknownObjectiveCException,
}

impl fmt::Display for StyleMaskError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ObjectiveCException(reason) => {
                write!(formatter, "AppKit rejected the panel style mask: {reason}")
            }
            Self::UnknownObjectiveCException => {
                formatter.write_str("AppKit rejected the panel style mask")
            }
        }
    }
}

impl std::error::Error for StyleMaskError {}

#[doc(hidden)]
pub fn catch_style_mask_exception(operation: impl FnOnce()) -> Result<(), StyleMaskError> {
    match objc2::exception::catch(std::panic::AssertUnwindSafe(operation)) {
        Ok(()) => Ok(()),
        Err(Some(exception)) => Err(StyleMaskError::ObjectiveCException(exception.to_string())),
        Err(None) => Err(StyleMaskError::UnknownObjectiveCException),
    }
}

/// Trait for event handlers that can be used with panels
pub trait EventHandler {
    /// Get the NSWindowDelegate protocol object
    fn as_delegate(&self) -> ProtocolObject<dyn NSWindowDelegate>;
}

/// Common trait for all panel types
pub trait Panel<R: tauri::Runtime = tauri::Wry>: Send + Sync {
    /// Show the panel
    fn show(&self);

    /// Hide the panel
    fn hide(&self);

    /// Convert the panel back to a regular Tauri window.
    ///
    /// This restores Tauri-compatible native window ownership before returning the window.
    /// Convert before the user starts editing a native text field, as detaching the content view
    /// around the class change ends active editing in native text fields.
    fn to_window(&self) -> Option<tauri::WebviewWindow<R>>;

    /// Get a reference to the underlying NSPanel
    fn as_panel(&self) -> &objc2_app_kit::NSPanel;

    /// Get the panel label
    fn label(&self) -> &str;

    /// Downcast to concrete type
    fn as_any(&self) -> &dyn Any;

    /// Set the event handler (window delegate).
    ///
    /// The panel retains the handler until it is replaced or cleared, so the caller does not
    /// need to keep its own `Retained` handle alive. Pass `None` to restore the original Tauri
    /// window delegate.
    ///
    /// For behavior that changes at runtime, prefer installing one handler whose callbacks read
    /// shared state instead of repeatedly replacing the delegate.
    fn set_event_handler(&self, handler: Option<&ProtocolObject<dyn NSWindowDelegate>>);

    // Query methods
    /// Check if the panel is visible
    fn is_visible(&self) -> bool;

    /// Check if this is a floating panel
    fn is_floating_panel(&self) -> bool;

    /// Check if panel becomes key only if needed
    fn becomes_key_only_if_needed(&self) -> bool;

    /// Check if panel can become key window
    fn can_become_key_window(&self) -> bool;

    /// Check if panel can become main window
    fn can_become_main_window(&self) -> bool;

    /// Check if panel hides on deactivate
    fn hides_on_deactivate(&self) -> bool;

    // Window state methods
    /// Make the panel key window
    fn make_key_window(&self);

    /// Make the panel main window
    fn make_main_window(&self);

    /// Resign key window status
    fn resign_key_window(&self);

    /// Make key and order front
    fn make_key_and_order_front(&self);

    /// Order front regardless
    fn order_front_regardless(&self);

    /// Show and make key
    fn show_and_make_key(&self);

    // Configuration methods
    /// Set the window level
    fn set_level(&self, level: i64);

    /// Set whether this is a floating panel
    fn set_floating_panel(&self, value: bool);

    /// Set whether panel becomes key only if needed
    fn set_becomes_key_only_if_needed(&self, value: bool);

    /// Set whether panel hides on deactivate
    fn set_hides_on_deactivate(&self, value: bool);

    /// Set whether panel works when modal
    fn set_works_when_modal(&self, value: bool);

    /// Set the alpha value
    fn set_alpha_value(&self, value: f64);

    /// Set whether AppKit should release the panel when it closes.
    ///
    /// Keep this `false` when Tauri owns the window. [`Panel::to_window`] resets it to `false`
    /// before returning ownership to Tauri.
    fn set_released_when_closed(&self, released: bool);

    /// Set the content size
    fn set_content_size(&self, width: f64, height: f64);

    /// Set whether panel has shadow
    fn set_has_shadow(&self, value: bool);

    /// Set whether panel is opaque
    fn set_opaque(&self, value: bool);

    /// Set whether panel accepts mouse moved events
    fn set_accepts_mouse_moved_events(&self, value: bool);

    /// Set whether panel ignores mouse events
    fn set_ignores_mouse_events(&self, value: bool);

    /// Set whether panel is movable by window background
    fn set_movable_by_window_background(&self, value: bool);

    /// Set the collection behavior
    fn set_collection_behavior(&self, behavior: objc2_app_kit::NSWindowCollectionBehavior);

    /// Get the content view
    fn content_view(&self) -> objc2::rc::Retained<objc2_app_kit::NSView>;

    /// Resign main window status
    fn resign_main_window(&self);

    /// Replace the panel's style mask.
    ///
    /// Synchronizes application activation prevention with the nonactivating panel flag when
    /// AppKit provides the corresponding selector. Removing the flag restores normal activation.
    ///
    /// AppKit may reject structural changes to a live window. Such Objective-C exceptions are
    /// caught and returned instead of crossing into Rust and aborting the process.
    ///
    /// Add or remove the title bar through [`PanelBuilder::style_mask`] (or
    /// `WebviewWindowBuilder::decorations`) before conversion rather than on a live panel. On a
    /// live panel, removing [`NSWindowStyleMask::Titled`](objc2_app_kit::NSWindowStyleMask::Titled)
    /// returns an error when AppKit tears down title bar observers bound to the original window
    /// class, and adding `Titled` binds new title bar observers to the panel class, which can
    /// crash later when the window closes after [`Panel::to_window`].
    fn set_style_mask(
        &self,
        style_mask: objc2_app_kit::NSWindowStyleMask,
    ) -> Result<(), StyleMaskError>;

    /// Add flags to the panel's current style mask.
    ///
    /// Prefer this when enabling behavior such as
    /// [`NSWindowStyleMask::NonactivatingPanel`](objc2_app_kit::NSWindowStyleMask::NonactivatingPanel)
    /// without removing Tauri's existing structural window styles.
    ///
    /// Adding [`NSWindowStyleMask::Titled`](objc2_app_kit::NSWindowStyleMask::Titled) to a live
    /// borderless panel binds AppKit's title bar observers to the panel class and can crash later
    /// when the window closes after [`Panel::to_window`]; configure the title bar through
    /// [`PanelBuilder`] instead.
    fn add_style_mask(
        &self,
        style_mask: objc2_app_kit::NSWindowStyleMask,
    ) -> Result<(), StyleMaskError> {
        self.set_style_mask(self.as_panel().styleMask() | style_mask)
    }

    /// Make a view the first responder
    fn make_first_responder(&self, responder: Option<&objc2_app_kit::NSResponder>) -> bool;

    /// Set the corner radius for the panel
    fn set_corner_radius(&self, radius: f64);

    /// Set the panel background to be transparent
    fn set_transparent(&self, transparent: bool);
}

/// Trait for panels that can be created from a window
pub trait FromWindow<R: Runtime>: Panel<R> + Sized {
    /// Create panel from a Tauri window.
    ///
    /// Convert before the user starts editing a native text field; see
    /// [`WebviewWindowExt::to_panel`].
    fn from_window(window: WebviewWindow<R>, label: String) -> tauri::Result<Self>;
}

/// Type alias for shared panel references
pub type PanelHandle<R> = Arc<dyn Panel<R>>;

pub struct Store<R: Runtime> {
    panels: HashMap<String, PanelHandle<R>>,
}

impl<R: Runtime> Default for Store<R> {
    fn default() -> Self {
        Self {
            panels: HashMap::new(),
        }
    }
}

pub struct WebviewPanelManager<R: Runtime>(pub Mutex<Store<R>>);

impl<R: Runtime> Default for WebviewPanelManager<R> {
    fn default() -> Self {
        Self(Mutex::new(Store::default()))
    }
}

pub trait ManagerExt<R: Runtime> {
    fn get_webview_panel(&self, label: &str) -> Result<PanelHandle<R>, Error>;
    /// Remove a panel from the manager without converting it back to a window.
    ///
    /// To close a panel, call [`Panel::to_window`] instead, then close the window it returns. It
    /// removes the panel too. After this function, `to_window` returns `None`, and closing the
    /// window can crash the app.
    fn remove_webview_panel(&self, label: &str) -> Option<PanelHandle<R>>;
}

#[derive(Debug)]
pub enum Error {
    PanelNotFound,
}

impl<R: Runtime, T: Manager<R>> ManagerExt<R> for T {
    fn get_webview_panel(&self, label: &str) -> Result<PanelHandle<R>, Error> {
        let manager = self.state::<self::WebviewPanelManager<R>>();
        let manager = manager.0.lock().unwrap();

        match manager.panels.get(label) {
            Some(panel) => Ok(panel.clone()),
            None => Err(Error::PanelNotFound),
        }
    }

    fn remove_webview_panel(&self, label: &str) -> Option<PanelHandle<R>> {
        self.state::<self::WebviewPanelManager<R>>()
            .0
            .lock()
            .unwrap()
            .panels
            .remove(label)
    }
}

pub trait WebviewWindowExt<R: Runtime> {
    /// Convert window to specific panel type.
    ///
    /// Convert before the user starts editing a native text field, as detaching the content view
    /// around the class change ends active editing in native text fields.
    fn to_panel<P: FromWindow<R> + 'static>(&self) -> tauri::Result<PanelHandle<R>>;
}

impl<R: Runtime> WebviewWindowExt<R> for WebviewWindow<R> {
    fn to_panel<P: FromWindow<R> + 'static>(&self) -> tauri::Result<PanelHandle<R>> {
        let label = self.label().to_string();
        let panel = P::from_window(self.clone(), label.clone())?;
        let arc_panel = Arc::new(panel) as PanelHandle<R>;

        let manager = self.state::<WebviewPanelManager<R>>();
        manager
            .0
            .lock()
            .unwrap()
            .panels
            .insert(label, arc_panel.clone());

        Ok(arc_panel)
    }
}

/// Initializes the plugin.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("nspanel")
        .setup(|app, _api| {
            app.manage(self::WebviewPanelManager::<R>::default());

            Ok(())
        })
        .build()
}

#[cfg(test)]
mod tests {
    use objc2::rc::Retained;
    use objc2_foundation::{NSException, NSInternalInconsistencyException, NSString};

    use super::{catch_style_mask_exception, StyleMaskError};

    #[test]
    fn objective_c_exceptions_become_style_mask_errors() {
        let reason = NSString::from_str("invalid test style mask");
        let exception = unsafe {
            NSException::exceptionWithName_reason_userInfo(
                NSInternalInconsistencyException,
                Some(&reason),
                None,
            )
        };
        let exception =
            unsafe { Retained::cast_unchecked::<objc2::exception::Exception>(exception) };

        let error = catch_style_mask_exception(|| objc2::exception::throw(exception))
            .expect_err("the Objective-C exception should be returned as an error");

        assert_eq!(
            error,
            StyleMaskError::ObjectiveCException("invalid test style mask".into())
        );
    }
}
