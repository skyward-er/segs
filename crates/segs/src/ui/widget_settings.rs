// TODO: remove when ComboBox is used
#![allow(unused)]

use std::ops::RangeInclusive;

use egui::Color32;

use crate::{dataflow::StreamKey, ui::components::mapping_table::IntegerTextMapping};

/// Restricts the values offered by a widget data-stream setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StreamValueFilter {
    /// Offer every selectable stream.
    Any,
    /// Offer only streams represented as integer values.
    Integer,
}

/// One selectable value displayed by a widget settings combobox.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComboBoxOption {
    /// Stable value stored by the widget.
    pub key: &'static str,
    /// User-facing option label.
    pub label: &'static str,
}

impl ComboBoxOption {
    /// Creates one selectable combobox option.
    ///
    /// Returns an option that stores `key` and displays `label`.
    pub const fn new(key: &'static str, label: &'static str) -> Self {
        Self { key, label }
    }
}

/// A widget configuration field rendered by the standard settings panel.
///
/// Values are borrowed directly from the widget configuration, so edits made
/// by the panel are immediately reflected by the widget.
pub enum WidgetSetting<'a> {
    /// Directed command configurations shown below the state mapping editor.
    StateTransitions {
        /// Stable settings identity.
        id: &'static str,
        /// Full-width section heading.
        label: &'static str,
        /// State mappings defining the available source and destination states.
        mappings: &'a mut Vec<IntegerTextMapping>,
        /// Persisted directed command drafts.
        transitions: &'a mut Vec<crate::ui::components::state_transitions::StateTransition>,
    },
    /// A single command configuration shown as a full-width section.
    Command {
        /// Stable settings identity.
        id: &'static str,
        /// Full-width section heading.
        label: &'static str,
        /// Persisted command draft edited in place.
        command: &'a mut crate::ui::components::state_transitions::CommandPreset,
    },
    /// A boolean setting rendered as a checkbox.
    Checkbox {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Boolean value edited in place.
        value: &'a mut bool,
    },
    /// A string setting selected from a fixed list.
    ComboBox {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Selected option key edited in place.
        selected: &'a mut String,
        /// Options available for selection.
        options: &'static [ComboBoxOption],
    },
    /// A free-form string setting.
    TextBox {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// String value edited in place.
        value: &'a mut String,
    },
    /// A color setting rendered with a color picker.
    Color {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Opaque color value edited in place.
        value: &'a mut Color32,
    },
    /// A whole-number setting rendered as a numeric field with optional step controls.
    Integer {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Integer value edited in place.
        value: &'a mut i64,
        /// Inclusive limits applied to typed and stepped values.
        range: RangeInclusive<i64>,
        /// Optional positive amount applied by each decrement or increment.
        step: Option<i64>,
        /// Optional total control width in logical points.
        desired_width: Option<f32>,
    },
    /// A floating-point setting rendered as a numeric field with optional step controls.
    Float {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Floating-point value edited in place.
        value: &'a mut f64,
        /// Inclusive finite limits applied to typed values.
        range: RangeInclusive<f64>,
        /// Optional positive amount applied by decrement and increment controls.
        step: Option<f64>,
        /// Optional total control width in logical points.
        desired_width: Option<f32>,
    },
    /// Per-stream lower and upper thresholds rendered as a full-width table, one row per stream.
    StreamThresholds {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing heading rendered by the settings panel.
        label: &'static str,
        /// Rows in display order, each a stream name and its thresholds edited in place.
        rows: Vec<(&'a str, &'a mut crate::ui::components::threshold::Thresholds)>,
    },
    /// An ordered integer-to-text mapping rendered as a full-width editable table.
    IntegerTextMappings {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing heading rendered by the settings panel.
        label: &'static str,
        /// Mapping rows edited in place, including unfinished integer drafts.
        mappings: &'a mut Vec<IntegerTextMapping>,
        /// Whether each row also edits an optional background color shown with its text.
        colors: bool,
    },
}

impl<'a> WidgetSetting<'a> {
    /// Creates a checkbox setting.
    ///
    /// Returns a setting that edits `value` directly.
    pub fn checkbox(id: &'static str, label: &'static str, value: &'a mut bool) -> Self {
        Self::Checkbox { id, label, value }
    }

    /// Creates a full-width command editor setting.
    ///
    /// Returns a setting that edits `command` directly.
    pub fn command(
        id: &'static str,
        label: &'static str,
        command: &'a mut crate::ui::components::state_transitions::CommandPreset,
    ) -> Self {
        Self::Command { id, label, command }
    }

    /// Creates a fixed-option string setting.
    ///
    /// Returns a setting that edits `selected` using `options`.
    pub fn combo_box(
        id: &'static str,
        label: &'static str,
        selected: &'a mut String,
        options: &'static [ComboBoxOption],
    ) -> Self {
        Self::ComboBox {
            id,
            label,
            selected,
            options,
        }
    }

    /// Creates a free-form string setting.
    ///
    /// Returns a setting that edits `value` directly.
    pub fn text_box(id: &'static str, label: &'static str, value: &'a mut String) -> Self {
        Self::TextBox { id, label, value }
    }

    /// Creates an opaque color setting.
    ///
    /// Returns a setting that edits `value` directly using a color picker.
    pub fn color(id: &'static str, label: &'static str, value: &'a mut Color32) -> Self {
        Self::Color { id, label, value }
    }

    /// Creates a bounded whole-number setting.
    ///
    /// Returns a setting that clamps edits to `range`, optionally changes
    /// `value` by `step`, and optionally requests `desired_width` logical
    /// points. The step and width must be positive when present, and the range
    /// must not be empty.
    pub fn integer(
        id: &'static str,
        label: &'static str,
        value: &'a mut i64,
        range: RangeInclusive<i64>,
        step: Option<i64>,
        desired_width: Option<f32>,
    ) -> Self {
        debug_assert!(
            step.is_none_or(|step| step > 0),
            "integer setting step must be positive"
        );
        debug_assert!(!range.is_empty(), "integer setting range must not be empty");
        debug_assert!(
            desired_width.is_none_or(|width| width > 0.),
            "integer setting width must be positive"
        );
        Self::Integer {
            id,
            label,
            value,
            range,
            step,
            desired_width,
        }
    }

    /// Creates a bounded floating-point setting.
    ///
    /// Returns a setting that clamps finite input to `range`, optionally
    /// changes `value` by `step`, and optionally requests `desired_width`
    /// logical points. The step must be finite and positive when present, the
    /// width must be positive when present, and both range endpoints must be
    /// finite with a non-empty range.
    pub fn float(
        id: &'static str,
        label: &'static str,
        value: &'a mut f64,
        range: RangeInclusive<f64>,
        step: Option<f64>,
        desired_width: Option<f32>,
    ) -> Self {
        debug_assert!(
            step.is_none_or(|step| step.is_finite() && step > 0.),
            "float setting step must be finite and positive"
        );
        debug_assert!(range.start().is_finite() && range.end().is_finite());
        debug_assert!(!range.is_empty(), "float setting range must not be empty");
        debug_assert!(
            desired_width.is_none_or(|width| width > 0.),
            "float setting width must be positive"
        );
        Self::Float {
            id,
            label,
            value,
            range,
            step,
            desired_width,
        }
    }

    /// Creates an integer-to-text mapping table under a standard heading and ID scope.
    /// Returns a setting that edits rows in place without reordering active drafts,
    /// including an optional per-row background color when `colors` is set.
    pub fn integer_text_mappings(
        id: &'static str,
        label: &'static str,
        mappings: &'a mut Vec<IntegerTextMapping>,
        colors: bool,
    ) -> Self {
        Self::IntegerTextMappings {
            id,
            label,
            mappings,
            colors,
        }
    }

    /// Returns the stable interaction identifier for this setting.
    pub fn id(&self) -> &'static str {
        match self {
            Self::Checkbox { id, .. }
            | Self::StateTransitions { id, .. }
            | Self::Command { id, .. }
            | Self::ComboBox { id, .. }
            | Self::TextBox { id, .. }
            | Self::Color { id, .. }
            | Self::Integer { id, .. }
            | Self::Float { id, .. }
            | Self::StreamThresholds { id, .. }
            | Self::IntegerTextMappings { id, .. } => id,
        }
    }
}

/// A widget configuration field that selects data streams.
///
/// Data settings are kept separate from regular widget settings so the
/// settings panel can render them separately.
pub enum WidgetDataSetting<'a> {
    SingleStream {
        /// Stable interaction identifier.
        id: &'static str,
        /// User-facing setting label.
        label: &'static str,
        /// Selected stream edited in place.
        stream: &'a mut Option<StreamKey>,
        /// Optional descriptor name persisted beside the selected stream.
        name: Option<&'a mut String>,
        /// Value-type restriction applied by the stream selector.
        filter: StreamValueFilter,
    },
    MultipleStreams {
        id: &'static str,
        label: &'static str,
        streams: &'a mut Vec<StreamKey>,
        names: Option<&'a mut Vec<String>>,
        /// Value-type restriction applied by the stream selector.
        filter: StreamValueFilter,
    },
}

impl<'a> WidgetDataSetting<'a> {
    pub fn single_stream(id: &'static str, label: &'static str, stream: &'a mut Option<StreamKey>) -> Self {
        Self::SingleStream {
            id,
            label,
            stream,
            name: None,
            filter: StreamValueFilter::Any,
        }
    }

    /// Creates a single-stream setting restricted to integer-valued streams.
    ///
    /// Returns a setting that edits `stream` and filters incompatible choices.
    pub fn integer_stream(id: &'static str, label: &'static str, stream: &'a mut Option<StreamKey>) -> Self {
        Self::SingleStream {
            id,
            label,
            stream,
            name: None,
            filter: StreamValueFilter::Integer,
        }
    }

    /// Creates a single-stream setting with a parallel persistent display name.
    pub fn single_stream_with_name(
        id: &'static str,
        label: &'static str,
        stream: &'a mut Option<StreamKey>,
        name: &'a mut String,
    ) -> Self {
        Self::SingleStream {
            id,
            label,
            stream,
            name: Some(name),
            filter: StreamValueFilter::Any,
        }
    }

    pub fn multiple_streams(id: &'static str, label: &'static str, streams: &'a mut Vec<StreamKey>) -> Self {
        Self::MultipleStreams {
            id,
            label,
            streams,
            names: None,
            filter: StreamValueFilter::Any,
        }
    }

    /// Creates a multiple-stream setting with parallel persistent display names.
    pub fn multiple_streams_with_names(
        id: &'static str,
        label: &'static str,
        streams: &'a mut Vec<StreamKey>,
        names: &'a mut Vec<String>,
    ) -> Self {
        Self::MultipleStreams {
            id,
            label,
            streams,
            names: Some(names),
            filter: StreamValueFilter::Any,
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            Self::SingleStream { id, .. } | Self::MultipleStreams { id, .. } => id,
        }
    }

    /// Assigns a stream to this setting when the widget has not configured one.
    pub fn set_stream_if_empty(&mut self, key: StreamKey) {
        match self {
            Self::SingleStream { stream, .. } => {
                stream.get_or_insert(key);
            }
            Self::MultipleStreams { streams, names, .. } => {
                if streams.is_empty() {
                    streams.push(key);
                    if let Some(names) = names {
                        names.push("Stream".to_owned());
                    }
                }
            }
        }
    }
}
