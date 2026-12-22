use serde::Deserialize;
use serde_json::Value;

use super::{CURRENT_LAYOUT_SCHEMA, Layout};

const FIRST_LAYOUT_SCHEMA: u32 = 1;

/// A current layout paired with the schema version found in its persisted file.
#[derive(Debug)]
pub(super) struct MigratedLayout {
    /// Layout converted to the current in-memory representation.
    pub layout: Layout,
    /// Schema version read before any migrations were applied.
    pub persisted_schema_version: u32,
}

/// A failure encountered while decoding or migrating a persisted layout.
#[derive(Debug)]
pub(super) enum LayoutMigrationError {
    /// The layout does not contain valid JSON for a supported schema.
    Json(serde_json::Error),
    /// The layout uses a schema version for which no migration path exists.
    UnsupportedSchema(String),
}

/// Migrates serialized layout JSON to the current schema and deserializes it.
///
/// Returns the current layout together with the schema version originally stored
/// in the JSON. Invalid JSON and schemas without a complete migration path return
/// a [`LayoutMigrationError`].
pub(super) fn migrate(bytes: &[u8]) -> Result<MigratedLayout, LayoutMigrationError> {
    // Parse the document and read the migration dispatch fields
    let mut value = serde_json::from_slice::<Value>(bytes).map_err(LayoutMigrationError::Json)?;
    let header = LayoutHeader::deserialize(&value).map_err(LayoutMigrationError::Json)?;
    let persisted_schema_version = header.schema_version;

    // Apply every adjacent migration until the current schema is reached
    let mut schema_version = persisted_schema_version;
    while schema_version != CURRENT_LAYOUT_SCHEMA {
        schema_version = match schema_version {
            FIRST_LAYOUT_SCHEMA => v1::migrate(&mut value),
            v1::NEXT_SCHEMA_VERSION => v2::migrate(&mut value),
            v2::NEXT_SCHEMA_VERSION => v3::migrate(&mut value),
            v3::NEXT_SCHEMA_VERSION => v4::migrate(&mut value),
            v4::NEXT_SCHEMA_VERSION => v5::migrate(&mut value),
            v5::NEXT_SCHEMA_VERSION => v6::migrate(&mut value),
            v6::NEXT_SCHEMA_VERSION => v7::migrate(&mut value),
            v7::NEXT_SCHEMA_VERSION => v8::migrate(&mut value),
            v8::NEXT_SCHEMA_VERSION => v9::migrate(&mut value),
            v9::NEXT_SCHEMA_VERSION => v10::migrate(&mut value),
            v10::NEXT_SCHEMA_VERSION => v11::migrate(&mut value),
            _ => return Err(LayoutMigrationError::UnsupportedSchema(header.slug)),
        };
    }

    // Deserialize only after the document has the complete current shape
    let layout = serde_json::from_value(value).map_err(LayoutMigrationError::Json)?;
    Ok(MigratedLayout {
        layout,
        persisted_schema_version,
    })
}

/// Fields required to select a layout migration path and report failures.
#[derive(Deserialize)]
struct LayoutHeader {
    /// Schema version stored in the layout file.
    schema_version: u32,
    /// Stable layout identifier used in migration errors.
    slug: String,
}

/// Migration from layout schema v1 to v2.
mod v1 {
    use serde_json::{Map, Value};

    pub const NEXT_SCHEMA_VERSION: u32 = 2;

    /// Adds the plot settings introduced in v2 and advances the version marker.
    ///
    /// Returns the next schema version.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Fill missing plot settings without replacing values already persisted
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(plot) = widget
                    .get_mut("variant")
                    .and_then(|variant| variant.get_mut("Plot"))
                    .and_then(Value::as_object_mut)
                else {
                    continue;
                };
                insert_plot_defaults(plot);
            }
        }

        // Mark the document ready for the next migration or current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }

    /// Inserts settings absent from the v1 plot representation.
    fn insert_plot_defaults(plot: &mut Map<String, Value>) {
        plot.entry("history_seconds")
            .or_insert_with(|| Value::String("90".to_owned()));
        plot.entry("auto_y_bounds").or_insert(Value::Bool(true));
        plot.entry("y_min").or_insert_with(|| Value::String("0".to_owned()));
        plot.entry("y_max").or_insert_with(|| Value::String("1".to_owned()));
    }
}

/// Migration from layout schema v2 to v3.
mod v2 {
    use serde_json::{Map, Number, Value};

    pub const NEXT_SCHEMA_VERSION: u32 = 3;
    const DEFAULT_VALUE_DISPLAY_TEXT_SIZE: i64 = 32;
    const DEFAULT_MESSAGE_VIEWER_TEXT_SIZE: i64 = 12;
    const DEFAULT_STALE_AFTER_SECONDS: f64 = 5.;
    const DEFAULT_HISTORY_SECONDS: f64 = 60.;
    const DEFAULT_Y_MIN: f64 = 0.;
    const DEFAULT_Y_MAX: f64 = 1.;
    const MIN_VALUE_DISPLAY_TEXT_SIZE: f32 = 1. / 0.75;

    /// Converts numeric widget strings to native JSON numbers and advances the version marker.
    ///
    /// Returns the next schema version.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Convert each supported widget without allocating a second document
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(variant) = widget.get_mut("variant").and_then(Value::as_object_mut) else {
                    continue;
                };

                if let Some(value_display) = variant.get_mut("ValueDisplay").and_then(Value::as_object_mut) {
                    migrate_text_size(value_display, DEFAULT_VALUE_DISPLAY_TEXT_SIZE, 2, |size| {
                        size >= MIN_VALUE_DISPLAY_TEXT_SIZE
                    });
                }
                if let Some(message_viewer) = variant.get_mut("MessageViewer").and_then(Value::as_object_mut) {
                    migrate_text_size(message_viewer, DEFAULT_MESSAGE_VIEWER_TEXT_SIZE, 1, |size| size > 0.);
                    migrate_positive_float(message_viewer, "stale_after", DEFAULT_STALE_AFTER_SECONDS);
                }
                if let Some(plot) = variant.get_mut("Plot").and_then(Value::as_object_mut) {
                    migrate_plot(plot);
                }
            }
        }

        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }

    /// Converts one text-size string to its nearest supported whole point.
    fn migrate_text_size(widget: &mut Map<String, Value>, default: i64, minimum: i64, valid: impl FnOnce(f32) -> bool) {
        // Preserve the old renderer's validity rules before rounding the value
        let size = widget
            .get("text_size")
            .and_then(Value::as_str)
            .and_then(|size| size.parse::<f32>().ok())
            .filter(|size| size.is_finite() && valid(*size))
            .map_or(default, |size| (size.round() as i64).clamp(minimum, i64::MAX));
        widget.insert("text_size".to_owned(), size.into());
    }

    /// Converts a positive floating-point string or substitutes its effective default.
    fn migrate_positive_float(widget: &mut Map<String, Value>, key: &str, default: f64) {
        // Retain only values previously accepted by the renderer
        let value = finite_string(widget.get(key))
            .filter(|value| *value > 0.)
            .unwrap_or(default);
        insert_f64(widget, key, value);
    }

    /// Converts plot duration and bound strings while preserving effective automatic bounds.
    fn migrate_plot(plot: &mut Map<String, Value>) {
        // Normalize the positive history duration independently
        migrate_positive_float(plot, "history_seconds", DEFAULT_HISTORY_SECONDS);

        // Convert endpoints and remember whether the old fixed bounds were usable
        let parsed_y_min = finite_string(plot.get("y_min"));
        let parsed_y_max = finite_string(plot.get("y_max"));
        let y_min = parsed_y_min.unwrap_or(DEFAULT_Y_MIN);
        let y_max = parsed_y_max.unwrap_or(DEFAULT_Y_MAX);
        insert_f64(plot, "y_min", y_min);
        insert_f64(plot, "y_max", y_max);

        // Keep malformed or non-increasing fixed bounds in their prior automatic mode
        let fixed_bounds_invalid = parsed_y_min.is_none() || parsed_y_max.is_none() || y_min >= y_max;
        if plot.get("auto_y_bounds").and_then(Value::as_bool) == Some(false) && fixed_bounds_invalid {
            plot.insert("auto_y_bounds".to_owned(), Value::Bool(true));
        }
    }

    /// Parses a finite float from an optional JSON string.
    fn finite_string(value: Option<&Value>) -> Option<f64> {
        value
            .and_then(Value::as_str)
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| value.is_finite())
    }

    /// Inserts a finite `f64` as a JSON number.
    fn insert_f64(object: &mut Map<String, Value>, key: &str, value: f64) {
        let number = Number::from_f64(value).expect("migration values are finite");
        object.insert(key.to_owned(), Value::Number(number));
    }
}

/// Migration from layout schema v3 to v4.
mod v3 {
    use egui::Color32;
    use serde_json::{Map, Number, Value};

    /// Schema version produced by this migration.
    pub const NEXT_SCHEMA_VERSION: u32 = 4;
    const DEFAULT_LINE_WIDTH: f64 = 1.5;

    /// Adds configurable plot line appearance and advances the version marker.
    ///
    /// Returns the next schema version after inserting defaults where needed.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Fill missing line settings without replacing values already persisted
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(plot) = widget
                    .get_mut("variant")
                    .and_then(|variant| variant.get_mut("Plot"))
                    .and_then(Value::as_object_mut)
                else {
                    continue;
                };
                insert_line_defaults(plot);
            }
        }

        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }

    /// Inserts the line appearance used before it became configurable.
    fn insert_line_defaults(plot: &mut Map<String, Value>) {
        // Serialize the native color type so the migration matches its current wire format
        plot.entry("line_color")
            .or_insert_with(|| serde_json::to_value(Color32::BLUE).expect("default line color is serializable"));
        plot.entry("line_width").or_insert_with(|| {
            Value::Number(Number::from_f64(DEFAULT_LINE_WIDTH).expect("default line width is finite"))
        });
    }
}

/// Migration from layout schema v4 to v5.
mod v4 {
    use serde_json::Value;

    /// Schema version produced by this migration.
    pub const NEXT_SCHEMA_VERSION: u32 = 5;

    /// Adds the persisted plot label settings and advances the version marker.
    ///
    /// Returns the next schema version after inserting the unknown-name sentinel.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Add label defaults without guessing stream names from opaque keys
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(plot) = widget
                    .get_mut("variant")
                    .and_then(|variant| variant.get_mut("Plot"))
                    .and_then(Value::as_object_mut)
                else {
                    continue;
                };
                plot.entry("stream_name")
                    .or_insert_with(|| Value::String("Unknown stream".to_owned()));
                plot.entry("show_latest_value").or_insert(Value::Bool(true));
            }
        }

        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }
}

/// Migration from layout schema v5 to v6.
mod v5 {
    use serde_json::Value;

    /// Schema version produced by this migration.
    pub const NEXT_SCHEMA_VERSION: u32 = 6;

    /// Advances layouts to the schema that supports mapped value widgets.
    ///
    /// Returns the next schema version without changing existing widget data.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Existing widget variants retain the same wire representation
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }
}

/// Migration from layout schema v6 to v7.
mod v6 {
    use serde_json::Value;

    /// Schema version supporting state machine widgets.
    pub const NEXT_SCHEMA_VERSION: u32 = 7;

    /// Returns the next schema version without changing existing widgets or metadata.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Existing variants keep their representation when the new variant is introduced
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }
        NEXT_SCHEMA_VERSION
    }
}

/// Migration from layout schema v7 to v8.
mod v7 {
    use serde_json::Value;

    /// Schema version adding an optional background color to mapped value mappings.
    pub const NEXT_SCHEMA_VERSION: u32 = 8;

    /// Advances the version marker without inserting colors.
    ///
    /// Returns the next schema version. An absent color means a transparent
    /// background, so existing mappings keep their previous appearance.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }
}

mod v8 {
    use serde_json::Value;

    /// Schema version adding a P&ID widget variant.
    pub const NEXT_SCHEMA_VERSION: u32 = 9;

    /// Advances the version marker without changing existing widgets.
    ///
    /// Returns the next schema version. Earlier layouts cannot contain the new
    /// variant, so their widgets are already valid.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }
}

/// Migration from layout schema v9 to v10.
mod v9 {
    use serde_json::Value;

    /// Schema version adding a button widget variant with a face color.
    pub const NEXT_SCHEMA_VERSION: u32 = 10;

    /// Advances the version marker without changing existing widgets.
    ///
    /// Returns the next schema version. Earlier layouts cannot contain the new
    /// variant, so their widgets are already valid.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }
}

/// Migration from layout schema v10 to v11.
mod v10 {
    use serde_json::{Map, Value};

    /// Schema version adding a millisecond stale threshold to every telemetry widget.
    pub const NEXT_SCHEMA_VERSION: u32 = 11;
    /// Threshold given to widgets that had no stale detection before.
    const DEFAULT_STALE_AFTER_MS: i64 = 1000;
    /// Variants that gain a stale threshold without having one before.
    const NEW_THRESHOLD_VARIANTS: [&str; 5] = ["ValueDisplay", "MappedValue", "StateMachine", "Pid", "Plot"];

    /// Adds `stale_after_ms` and converts the message viewer's seconds threshold to it.
    ///
    /// Returns the next schema version. Existing message viewer thresholds keep
    /// their duration, rounded to whole milliseconds and at least one millisecond.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Add or convert the threshold on every telemetry widget
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(variant) = widget.get_mut("variant").and_then(Value::as_object_mut) else {
                    continue;
                };
                for name in NEW_THRESHOLD_VARIANTS {
                    if let Some(widget) = variant.get_mut(name).and_then(Value::as_object_mut) {
                        widget.entry("stale_after_ms").or_insert(DEFAULT_STALE_AFTER_MS.into());
                    }
                }
                if let Some(message_viewer) = variant.get_mut("MessageViewer").and_then(Value::as_object_mut) {
                    convert_seconds_threshold(message_viewer);
                }
            }
        }

        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }

    /// Replaces the seconds `stale_after` field with its whole-millisecond equivalent.
    fn convert_seconds_threshold(message_viewer: &mut Map<String, Value>) {
        let Some(seconds) = message_viewer.remove("stale_after") else {
            message_viewer
                .entry("stale_after_ms")
                .or_insert(DEFAULT_STALE_AFTER_MS.into());
            return; // Already in the current shape
        };
        let milliseconds = seconds
            .as_f64()
            .filter(|seconds| seconds.is_finite())
            .map_or(DEFAULT_STALE_AFTER_MS, |seconds| {
                ((seconds * 1000.).round() as i64).max(1)
            });
        message_viewer.insert("stale_after_ms".to_owned(), milliseconds.into());
    }
}

/// Migration from layout schema v11 to v12.
mod v11 {
    use serde_json::{Value, json};

    /// Schema version adding lower and upper value thresholds to every numeric widget.
    pub const NEXT_SCHEMA_VERSION: u32 = 12;
    /// Variants that show one numeric value and gain widget-level thresholds.
    const THRESHOLD_VARIANTS: [&str; 2] = ["ValueDisplay", "Plot"];

    /// Adds disabled thresholds to numeric widgets and to every P&ID value display symbol.
    ///
    /// Single-value widgets gain `thresholds`, while message viewers gain `stream_thresholds`
    /// with one disabled entry per selected stream, in display order.
    ///
    /// Returns the next schema version.
    pub(super) fn migrate(layout: &mut Value) -> u32 {
        // Add disabled thresholds to numeric widgets, message viewer streams and P&ID value displays
        if let Some(widgets) = layout.get_mut("widgets").and_then(Value::as_array_mut) {
            for widget in widgets {
                let Some(variant) = widget.get_mut("variant").and_then(Value::as_object_mut) else {
                    continue;
                };
                for name in THRESHOLD_VARIANTS {
                    if let Some(widget) = variant.get_mut(name).and_then(Value::as_object_mut) {
                        widget.entry("thresholds").or_insert_with(disabled_thresholds);
                    }
                }
                if let Some(message_viewer) = variant.get_mut("MessageViewer").and_then(Value::as_object_mut) {
                    let entries = message_viewer
                        .get("streams")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|stream| json!({"stream": stream, "thresholds": disabled_thresholds()}))
                        .collect::<Vec<_>>();
                    message_viewer
                        .entry("stream_thresholds")
                        .or_insert(Value::Array(entries));
                }
                let elements = variant
                    .get_mut("Pid")
                    .and_then(|pid| pid.get_mut("elements"))
                    .and_then(Value::as_array_mut);
                for element in elements.into_iter().flatten() {
                    if let Some(display) = element
                        .pointer_mut("/symbol/ValueDisplay")
                        .and_then(Value::as_object_mut)
                    {
                        display.entry("thresholds").or_insert_with(disabled_thresholds);
                    }
                }
            }
        }

        // Mark the document ready for current deserialization
        if let Some(layout) = layout.as_object_mut() {
            layout.insert("schema_version".to_owned(), NEXT_SCHEMA_VERSION.into());
        }

        NEXT_SCHEMA_VERSION
    }

    /// Returns the wire shape of thresholds with both limits disabled.
    fn disabled_thresholds() -> Value {
        json!({"lower_enabled": false, "lower": 0.0, "upper_enabled": false, "upper": 0.0})
    }
}

#[cfg(test)]
mod tests {
    use egui::{Rect, pos2, vec2};
    use serde_json::json;

    use super::*;
    use crate::ui::{
        grid::GRect,
        widgets::{
            MappedValueWidget, MessageViewerWidget, PidWidget, PlotWidget, StateMachineWidget, ValueDisplayWidget,
        },
    };

    #[test]
    fn progressively_migrates_v1_layout_to_current_schema() {
        // Build a v1-shaped document with the plot settings that predate v2 omitted
        let mut layout = Layout::empty("Legacy".into(), "legacy-deadbeef".into());
        let rect = GRect::new(Rect::from_min_size(pos2(1., 2.), vec2(3., 4.)));
        layout.add_widget(PlotWidget::default().into(), rect);
        layout.add_widget(PlotWidget::default().into(), rect);
        layout.add_widget(MessageViewerWidget::default().into(), rect);
        layout.add_widget(ValueDisplayWidget::default().into(), rect);
        layout.add_widget(MappedValueWidget::default().into(), rect);
        layout.add_widget(StateMachineWidget::default().into(), rect);
        layout.add_widget(PidWidget::default().into(), rect);
        let mut value = serde_json::to_value(&layout).unwrap();
        value["schema_version"] = FIRST_LAYOUT_SCHEMA.into();

        // Exercise both v1 plot defaults and v2 numeric normalization in one migration chain
        let plot = value
            .pointer_mut("/widgets/0/variant/Plot")
            .unwrap()
            .as_object_mut()
            .unwrap();
        plot.remove("history_seconds");
        plot.remove("auto_y_bounds");
        plot.remove("y_min");
        plot.remove("y_max");
        plot.remove("line_color");
        plot.remove("line_width");
        plot.remove("stream_name");
        plot.remove("show_latest_value");
        let invalid_plot = value
            .pointer_mut("/widgets/1/variant/Plot")
            .unwrap()
            .as_object_mut()
            .unwrap();
        invalid_plot.insert("history_seconds".to_owned(), Value::String("invalid".to_owned()));
        invalid_plot.insert("auto_y_bounds".to_owned(), Value::Bool(false));
        invalid_plot.insert("y_min".to_owned(), Value::String("invalid".to_owned()));
        invalid_plot.insert("y_max".to_owned(), Value::String("4".to_owned()));
        invalid_plot.insert(
            "line_color".to_owned(),
            serde_json::to_value(egui::Color32::RED).unwrap(),
        );
        invalid_plot.insert("line_width".to_owned(), 2.5.into());
        invalid_plot.remove("stream_name");
        invalid_plot.remove("show_latest_value");
        value["widgets"][2]["variant"]["MessageViewer"]["text_size"] = Value::String("18.6".to_owned());
        value["widgets"][2]["variant"]["MessageViewer"]["stale_after"] = Value::String("invalid".to_owned());
        value["widgets"][3]["variant"]["ValueDisplay"]["text_size"] = Value::String("1.5".to_owned());

        // Run the production dispatcher and inspect the fully migrated wire shape
        let bytes = serde_json::to_vec(&value).unwrap();
        let migrated = migrate(&bytes).unwrap();
        let migrated_value = serde_json::to_value(&migrated.layout).unwrap();
        let plot = migrated_value.pointer("/widgets/0/variant/Plot").unwrap();
        assert_eq!(migrated.persisted_schema_version, FIRST_LAYOUT_SCHEMA);
        assert_eq!(migrated.layout.schema_version, CURRENT_LAYOUT_SCHEMA);
        assert_eq!(plot["history_seconds"], 90.);
        assert_eq!(plot["auto_y_bounds"], true);
        assert_eq!(plot["y_min"], 0.);
        assert_eq!(plot["y_max"], 1.);
        assert_eq!(plot["line_color"], serde_json::to_value(egui::Color32::BLUE).unwrap());
        assert_eq!(plot["line_width"], 1.5);
        assert_eq!(plot["stream_name"], "Unknown stream");
        assert_eq!(plot["show_latest_value"], true);
        let invalid_plot = migrated_value.pointer("/widgets/1/variant/Plot").unwrap();
        assert_eq!(invalid_plot["history_seconds"], 60.);
        assert_eq!(invalid_plot["auto_y_bounds"], true);
        assert_eq!(invalid_plot["y_min"], 0.);
        assert_eq!(invalid_plot["y_max"], 4.);
        assert_eq!(
            invalid_plot["line_color"],
            serde_json::to_value(egui::Color32::RED).unwrap()
        );
        assert_eq!(invalid_plot["line_width"], 2.5);
        assert_eq!(invalid_plot["stream_name"], "Unknown stream");
        assert_eq!(invalid_plot["show_latest_value"], true);
        let message_viewer = migrated_value.pointer("/widgets/2/variant/MessageViewer").unwrap();
        assert_eq!(message_viewer["text_size"], 19);
        assert_eq!(message_viewer["stale_after_ms"], 5000);
        assert!(message_viewer.get("stale_after").is_none());
        let value_display = migrated_value.pointer("/widgets/3/variant/ValueDisplay").unwrap();
        assert_eq!(value_display["text_size"], 2);

        // Verify previous mapped value rows advance unchanged with transparent backgrounds
        let mut previous = migrated_value.clone();
        previous["schema_version"] = 7.into();
        previous["widgets"][4]["variant"]["MappedValue"]["mappings"] = json!([
            {"value": 0, "text": "INIT"},
            {"value": 2, "text": "OK"}
        ]);
        let upgraded = migrate(&serde_json::to_vec(&previous).unwrap()).unwrap();
        let mut expected = previous;
        expected["schema_version"] = CURRENT_LAYOUT_SCHEMA.into();
        assert_eq!(upgraded.persisted_schema_version, 7);
        assert_eq!(serde_json::to_value(upgraded.layout).unwrap(), expected);

        // Verify previous layouts advance unchanged when the P&ID variant is added
        let mut previous = migrated_value.clone();
        previous["schema_version"] = 8.into();
        let upgraded = migrate(&serde_json::to_vec(&previous).unwrap()).unwrap();
        let mut expected = previous;
        expected["schema_version"] = CURRENT_LAYOUT_SCHEMA.into();
        assert_eq!(upgraded.persisted_schema_version, 8);
        assert_eq!(serde_json::to_value(upgraded.layout).unwrap(), expected);

        // Verify previous layouts advance unchanged when the button variant is added
        let mut previous = migrated_value.clone();
        previous["schema_version"] = 9.into();
        let upgraded = migrate(&serde_json::to_vec(&previous).unwrap()).unwrap();
        let mut expected = previous;
        expected["schema_version"] = CURRENT_LAYOUT_SCHEMA.into();
        assert_eq!(upgraded.persisted_schema_version, 9);
        assert_eq!(serde_json::to_value(upgraded.layout).unwrap(), expected);

        // Strip the v11 thresholds and restore the message viewer's seconds field
        let mut previous = migrated_value.clone();
        previous["schema_version"] = 10.into();
        for widget in previous["widgets"].as_array_mut().unwrap() {
            for variant in widget["variant"].as_object_mut().unwrap().values_mut() {
                variant.as_object_mut().unwrap().remove("stale_after_ms");
            }
        }
        previous["widgets"][2]["variant"]["MessageViewer"]["stale_after"] = 2.5.into();

        // Verify every telemetry widget gains a threshold and the viewer keeps its duration
        let upgraded = migrate(&serde_json::to_vec(&previous).unwrap()).unwrap();
        let upgraded_value = serde_json::to_value(&upgraded.layout).unwrap();
        assert_eq!(upgraded.persisted_schema_version, 10);
        assert_eq!(upgraded.layout.schema_version, CURRENT_LAYOUT_SCHEMA);
        let message_viewer = &upgraded_value["widgets"][2]["variant"]["MessageViewer"];
        assert_eq!(message_viewer["stale_after_ms"], 2500);
        assert!(message_viewer.get("stale_after").is_none());
        for (index, variant) in [
            (0, "Plot"),
            (1, "Plot"),
            (3, "ValueDisplay"),
            (4, "MappedValue"),
            (5, "StateMachine"),
            (6, "Pid"),
        ] {
            assert_eq!(
                upgraded_value["widgets"][index]["variant"][variant]["stale_after_ms"],
                1000
            );
        }

        // Strip the v12 thresholds and add a P&ID value display in its v11 shape
        let numeric_widgets = [(0, "Plot"), (1, "Plot"), (3, "ValueDisplay")];
        let mut previous = migrated_value.clone();
        previous["schema_version"] = 11.into();
        for (index, variant) in numeric_widgets {
            let widget = previous["widgets"][index]["variant"][variant].as_object_mut().unwrap();
            widget.remove("thresholds");
        }
        let viewer = previous["widgets"][2]["variant"]["MessageViewer"]
            .as_object_mut()
            .unwrap();
        viewer.remove("stream_thresholds");
        viewer.insert("streams".to_owned(), json!([{"source_key": 1, "data_key": 7}]));
        viewer.insert("stream_names".to_owned(), json!(["altitude"]));
        previous["widgets"][6]["variant"]["Pid"]["elements"] = json!([{
            "id": 0,
            "pos": {"x": 0.0, "y": 0.0},
            "rotation": "Deg0",
            "symbol": {"ValueDisplay": {
                "stream": null,
                "unit": "bar",
                "size": {"x": 10.0, "y": 4.0},
                "color": null,
                "decimals": 1
            }}
        }]);
        previous["widgets"][6]["variant"]["Pid"]["next_element_id"] = 1.into();

        // Verify every numeric widget and P&ID value display gains disabled thresholds
        let upgraded = migrate(&serde_json::to_vec(&previous).unwrap()).unwrap();
        let upgraded_value = serde_json::to_value(&upgraded.layout).unwrap();
        assert_eq!(upgraded.persisted_schema_version, 11);
        assert_eq!(upgraded.layout.schema_version, CURRENT_LAYOUT_SCHEMA);
        let disabled = json!({"lower_enabled": false, "lower": 0.0, "upper_enabled": false, "upper": 0.0});
        for (index, variant) in numeric_widgets {
            assert_eq!(
                upgraded_value["widgets"][index]["variant"][variant]["thresholds"],
                disabled
            );
        }
        assert_eq!(
            upgraded_value["widgets"][2]["variant"]["MessageViewer"]["stream_thresholds"],
            json!([{"stream": {"source_key": 1, "data_key": 7}, "thresholds": disabled}])
        );
        let display = &upgraded_value["widgets"][6]["variant"]["Pid"]["elements"][0]["symbol"]["ValueDisplay"];
        assert_eq!(display["thresholds"], disabled);
        assert_eq!(display["unit"], "bar");
        assert_eq!(display["decimals"], 1);
    }
}
