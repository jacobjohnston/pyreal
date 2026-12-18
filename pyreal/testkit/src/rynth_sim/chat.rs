//! The run's record of the chat the client shows: a frame hook around the plugin host's that
//! copies each frame's lines and hands everything on as it is, so RynthSuite sees the frame it
//! would see without it.

use std::any::Any;
use std::cell::RefCell;
use std::rc::Rc;

use pyreal_client_runtime::frame_hook::{FrameHook, HookFrame, PluginQueryAnswer};

/// The plugin host's hook, with its chat copied.
#[derive(Debug)]
pub struct ChatTap {
    inner: Box<dyn FrameHook>,
    lines: Rc<RefCell<Vec<String>>>,
}

impl ChatTap {
    /// `inner`, its frames' chat lines copied into `lines`.
    #[must_use]
    pub fn new(inner: Box<dyn FrameHook>, lines: Rc<RefCell<Vec<String>>>) -> Self {
        Self { inner, lines }
    }
}

impl FrameHook for ChatTap {
    fn step(&mut self, frame: &mut HookFrame<'_>) {
        self.lines
            .borrow_mut()
            .extend(frame.chat.iter().map(|m| m.body.clone()));
        let before = frame.printed().len();
        self.inner.step(frame);
        // The host's own lines (RynthSuite's chat lines, the navigation's), as the chat shows them.
        self.lines
            .borrow_mut()
            .extend(frame.printed()[before..].iter().map(|m| m.body.clone()));
    }

    fn plugin_list(&self) -> Option<String> {
        self.inner.plugin_list()
    }

    fn plugin_query(&self, asked: &str) -> Option<PluginQueryAnswer> {
        self.inner.plugin_query(asked)
    }

    fn wants_messages(&self) -> bool {
        self.inner.wants_messages()
    }

    fn wants_ticks(&self) -> bool {
        self.inner.wants_ticks()
    }

    // The plugin host's own type stays reachable through the tap.
    fn as_any(&self) -> &dyn Any {
        self.inner.as_any()
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self.inner.as_any_mut()
    }
}

/// A hook that does nothing, to hold the place while the plugin host's is wrapped.
#[derive(Debug)]
pub struct NoHook;

impl FrameHook for NoHook {
    fn step(&mut self, _frame: &mut HookFrame<'_>) {}

    fn as_any(&self) -> &dyn Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}
