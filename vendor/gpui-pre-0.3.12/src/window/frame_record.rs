//! Open Bible Software's patch (`vendor/README.md`, #469): what a window's last drawn frame
//! showed, for the app's automation (`OBS_STEPS`) to find text and buttons in without an
//! assistive technology and without GPUI's test support.
//!
//! Off until [`Window::set_frame_record`] turns it on for a window; while off, painting an
//! element with an id or a line of text only checks that it is off (`Window::frame_record`). While on, each frame records every element with an id that has an
//! accessible role, name or value (the AccessKit node GPUI would build for it, written by the
//! element's own `write_a11y_info`), and every line of text painted through [`ShapedLine`] or
//! [`WrappedLine`] as it was painted (a masked field's mask, not its text).
//!
//! [`ShapedLine`]: crate::ShapedLine
//! [`WrappedLine`]: crate::WrappedLine

use crate::{Bounds, Element, Pixels, Role, SharedString, Window, px};

/// The elements and text a window's last drawn frame showed ([`Window::frame_record`]).
#[derive(Clone, Debug, Default)]
pub struct FrameRecord {
    /// Elements in the order they were painted.
    pub elements: Vec<RecordedElement>,
    /// Lines of text in the order they were painted.
    pub texts: Vec<RecordedText>,
}

/// An element's accessible facts in a drawn frame.
#[derive(Clone, Debug)]
pub struct RecordedElement {
    /// Its accessible role, if it has one.
    pub role: Option<Role>,
    /// Its accessible name.
    pub label: Option<SharedString>,
    /// Its accessible value.
    pub value: Option<SharedString>,
    /// It is marked disabled.
    pub disabled: bool,
    /// Where it was laid out, in the window.
    pub bounds: Bounds<Pixels>,
    /// Some of it was inside the window and its clip, at an opacity above zero.
    pub visible: bool,
}

/// A line of text a drawn frame painted.
#[derive(Clone, Debug)]
pub struct RecordedText {
    /// The line, as painted.
    pub text: SharedString,
    /// Where it was painted, in the window.
    pub bounds: Bounds<Pixels>,
    /// Some of it was inside the window and its clip, at an opacity above zero.
    pub visible: bool,
}

impl Window {
    /// Record what each frame this window draws from now on shows ([`Self::frame_record`]),
    /// or stop.
    pub fn set_frame_record(&mut self, on: bool) {
        match (on, self.frame_record.is_some()) {
            (true, false) => self.frame_record = Some(FrameRecord::default()),
            (false, true) => self.frame_record = None,
            _ => {}
        }
    }

    /// What the window's last drawn frame showed, while [`Self::set_frame_record`] is on.
    pub fn frame_record(&self) -> Option<&FrameRecord> {
        self.frame_record.as_ref()
    }

    /// Whether `bounds`, painted now, shows: inside the window and the clip, not transparent.
    fn shows(&self, bounds: Bounds<Pixels>) -> bool {
        let clipped = bounds
            .intersect(&self.content_mask().bounds)
            .intersect(&Bounds::new(Default::default(), self.viewport_size));
        self.element_opacity > 0.0 && clipped.size.width > px(0.) && clipped.size.height > px(0.)
    }

    /// Records `element`, painted now at `bounds`, if it has an accessible role, name or value.
    pub(crate) fn record_element<E: Element>(&mut self, element: &E, bounds: Bounds<Pixels>) {
        if self.frame_record.is_none() {
            return;
        }
        let role = element.a11y_role();
        let mut node = accesskit::Node::new(role.unwrap_or(Role::Unknown));
        element.write_a11y_info(&mut node);
        let label = node.label().map(|l| SharedString::from(l.to_owned()));
        let value = node.value().map(|v| SharedString::from(v.to_owned()));
        if role.is_none() && label.is_none() && value.is_none() {
            return;
        }
        let visible = self.shows(bounds);
        if let Some(record) = self.frame_record.as_mut() {
            record.elements.push(RecordedElement {
                role,
                label,
                value,
                disabled: node.is_disabled(),
                bounds,
                visible,
            });
        }
    }

    /// Records a line of `text` painted now at `bounds`.
    pub(crate) fn record_text(&mut self, text: &SharedString, bounds: Bounds<Pixels>) {
        if self.frame_record.is_none() || text.is_empty() {
            return;
        }
        let visible = self.shows(bounds);
        if let Some(record) = self.frame_record.as_mut() {
            record.texts.push(RecordedText {
                text: text.clone(),
                bounds,
                visible,
            });
        }
    }

    /// Forgets the frame before, as a frame starts drawing.
    pub(crate) fn begin_frame_record(&mut self) {
        if let Some(record) = self.frame_record.as_mut() {
            record.elements.clear();
            record.texts.clear();
        }
    }
}
