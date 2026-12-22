use egui::{Align2, Color32, DragValue, Grid, Rect, Ui};
use segs_ui::style::CtxStyleExt;
use serde::{Deserialize, Serialize};

use crate::{
    dataflow::DataValue,
    ui::{components::tag, widget_settings::WidgetSetting},
};

/// Independently enabled lower and upper limits a numeric value is checked against.
///
/// Each limit keeps its value while disabled, so turning it back on restores it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Thresholds {
    /// Whether values below `lower` are flagged.
    pub lower_enabled: bool,
    /// Lowest value that is not flagged, in the stream's own units.
    pub lower: f64,
    /// Whether values above `upper` are flagged.
    pub upper_enabled: bool,
    /// Highest value that is not flagged, in the stream's own units.
    pub upper: f64,
}

/// Side of an enabled threshold that a value has crossed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Breach {
    /// The value is greater than the upper threshold.
    Over {
        /// Upper threshold that was exceeded.
        limit: f64,
    },
    /// The value is less than the lower threshold.
    Under {
        /// Lower threshold that was undershot.
        limit: f64,
    },
}

impl Thresholds {
    /// Checks `value` against the enabled limits.
    ///
    /// Returns the crossed side, or `None` when the value is within every enabled limit,
    /// no limit is enabled, or the value is not numeric. The upper limit is reported first
    /// when a misconfigured pair has the lower limit above the upper one.
    pub fn check(&self, value: &DataValue) -> Option<Breach> {
        let value = value.as_f64()?;
        if self.upper_enabled && value > self.upper {
            Some(Breach::Over { limit: self.upper })
        } else if self.lower_enabled && value < self.lower {
            Some(Breach::Under { limit: self.lower })
        } else {
            None
        }
    }

    /// Returns the threshold settings shared by every numeric widget.
    ///
    /// Each limit is a checkbox, followed by its value only while the limit is enabled.
    pub fn settings(&mut self) -> Vec<WidgetSetting<'_>> {
        let (show_lower, show_upper) = (self.lower_enabled, self.upper_enabled);
        let mut settings = vec![WidgetSetting::checkbox(
            "lower_threshold_enabled",
            "Lower threshold",
            &mut self.lower_enabled,
        )];
        if show_lower {
            settings.push(value_setting("lower_threshold", "Lower value", &mut self.lower));
        }
        settings.push(WidgetSetting::checkbox(
            "upper_threshold_enabled",
            "Upper threshold",
            &mut self.upper_enabled,
        ));
        if show_upper {
            settings.push(value_setting("upper_threshold", "Upper value", &mut self.upper));
        }

        settings
    }
}

impl Breach {
    /// Returns the arrow marking a value past this threshold, `↑` above and `↓` below.
    pub fn marker(self) -> &'static str {
        match self {
            Self::Over { .. } => "↑",
            Self::Under { .. } => "↓",
        }
    }

    /// Returns the explanation shown when hovering a value past this threshold.
    pub fn description(self) -> String {
        match self {
            Self::Over { limit } => format!("Above the upper threshold of {limit}"),
            Self::Under { limit } => format!("Below the lower threshold of {limit}"),
        }
    }
}

/// Number of values past each side of their thresholds in a widget showing several values.
#[derive(Clone, Copy, Debug, Default)]
pub struct BreachCounts {
    /// Values above their upper threshold.
    pub over: usize,
    /// Values below their lower threshold.
    pub under: usize,
}

impl BreachCounts {
    /// Counts `breach` on its side, ignoring `None`.
    pub fn add(&mut self, breach: Option<Breach>) {
        match breach {
            Some(Breach::Over { .. }) => self.over += 1,
            Some(Breach::Under { .. }) => self.under += 1,
            None => {}
        }
    }
}

/// Paints the tag of a single value's `breach` in the `align` top corner of `rect`.
///
/// The tag sits beside the `beside` tag on the same line. Does nothing when `breach` is
/// `None` or no space is left for the tag.
pub fn paint_tag(ui: &Ui, rect: Rect, align: Align2, beside: Option<Rect>, breach: Option<Breach>) {
    let Some(breach) = breach else {
        return;
    };
    let text = match breach {
        Breach::Over { .. } => "↑ OVER BOUND",
        Breach::Under { .. } => "↓ UNDER BOUND",
    };
    tag::paint(
        ui,
        rect,
        align,
        beside,
        text.to_owned(),
        tag_colors(ui),
        breach.description(),
    );
}

/// Paints a tag counting the values above and below their thresholds, such as `↑2 ↓1`.
///
/// The tag sits beside the `beside` tag on the same line, and hovering it explains the
/// counts and that each value is marked with its own arrow. Does nothing when no value
/// is past a threshold or no space is left for the tag.
pub fn paint_summary_tag(ui: &Ui, rect: Rect, align: Align2, beside: Option<Rect>, counts: BreachCounts) {
    // Name only the sides that have values past them
    let mut sides = Vec::with_capacity(2);
    let mut explanation = Vec::with_capacity(2);
    if counts.over > 0 {
        sides.push(format!("↑{} OVER", counts.over));
        explanation.push(format!("{} above the upper threshold, marked ↑", counts.over));
    }
    if counts.under > 0 {
        sides.push(format!("↓{} UNDER", counts.under));
        explanation.push(format!("{} below the lower threshold, marked ↓", counts.under));
    }
    if sides.is_empty() {
        return; // Every value is within its thresholds
    }

    tag::paint(
        ui,
        rect,
        align,
        beside,
        sides.join("  "),
        tag_colors(ui),
        explanation.join("\n"),
    );
}

/// Shows a table editing the thresholds of several streams, one row per stream.
///
/// Each limit is a checkbox enabling it beside the value it compares against, which stays
/// editable while disabled so a limit can be prepared before turning it on.
pub fn show_stream_table(ui: &mut Ui, rows: Vec<(&str, &mut Thresholds)>) {
    if rows.is_empty() {
        ui.weak("Select streams to set their thresholds.");
        return;
    }

    Grid::new("stream_thresholds")
        .num_columns(3)
        .striped(true)
        .show(ui, |ui| {
            // Name the limit columns once above the rows
            ui.weak("Stream");
            ui.weak("Lower");
            ui.weak("Upper");
            ui.end_row();

            // Edit both limits of each stream on its own row
            for (name, thresholds) in rows {
                ui.label(name);
                limit_cell(ui, &mut thresholds.lower_enabled, &mut thresholds.lower);
                limit_cell(ui, &mut thresholds.upper_enabled, &mut thresholds.upper);
                ui.end_row();
            }
        });
}

/// Returns the color of a value past its threshold, softened toward the regular text color.
pub fn color(ui: &Ui) -> Color32 {
    ui.app_style()
        .error_fg_color
        .lerp_to_gamma(ui.visuals().text_color(), 0.2)
}

/// Returns muted tag colors: a background only tinted red, with text in the threshold color.
fn tag_colors(ui: &Ui) -> tag::TagColors {
    tag::TagColors {
        fill: ui
            .app_style()
            .error_fill
            .to_opaque()
            .lerp_to_gamma(ui.visuals().panel_fill, 0.75),
        text: Some(color(ui)),
    }
}

/// Shows one limit as a checkbox enabling it and the limit's value.
fn limit_cell(ui: &mut Ui, enabled: &mut bool, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.checkbox(enabled, "");
        ui.add(DragValue::new(value).speed(0.1));
    });
}

/// Returns an unbounded floating-point setting for one threshold value.
fn value_setting<'a>(id: &'static str, label: &'static str, value: &'a mut f64) -> WidgetSetting<'a> {
    WidgetSetting::float(id, label, value, f64::MIN..=f64::MAX, None, None)
}
