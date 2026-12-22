use std::time::Duration;

use egui::{
    Align2, CornerRadius, FontId, Frame, Label, Margin, Rect, RichText, ScrollArea, Sense, Ui, Vec2, pos2, vec2,
};
use segs_ui::style::CtxStyleExt;
use serde::{Deserialize, Serialize};

use crate::{
    dataflow::{StreamKey, store::DataStore},
    ui::{
        components::{
            staleness::{self, Freshness},
            threshold::{self, Breach, BreachCounts, Thresholds},
        },
        widget_settings::{WidgetDataSetting, WidgetSetting},
        widgets::WidgetTrait,
    },
};

const DEFAULT_TEXT_SIZE: i64 = 12;
const HEADER_TEXT_SIZE_SCALE: f32 = 1.25;
const INNER_MARGIN: i8 = 2;
const ROW_SPACING: f32 = 3.;
const STALE_VALUE_HORIZONTAL_PADDING: f32 = 3.;
const STALE_VALUE_VERTICAL_PADDING: f32 = 3.;

/// Displays the latest values of selected streams in a borderless table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MessageViewerWidget {
    /// Title displayed above the stream rows.
    header: String,
    /// Streams displayed in descriptor selection order.
    streams: Vec<StreamKey>,
    /// Persistent leaf names parallel to `streams`.
    stream_names: Vec<String>,
    /// Configured row text size in logical points.
    text_size: i64,
    /// Whether values are highlighted after no new samples have been received.
    show_stale_warning: bool,
    /// Milliseconds without a new sample before highlighting a value as stale.
    stale_after_ms: i64,
    /// Limits of each selected stream, past which its value is shown in red.
    stream_thresholds: Vec<StreamThresholds>,
}

impl Default for MessageViewerWidget {
    /// Creates an unconfigured message viewer with its standard presentation.
    fn default() -> Self {
        Self {
            header: "Values".to_owned(),
            streams: Vec::new(),
            stream_names: Vec::new(),
            text_size: DEFAULT_TEXT_SIZE,
            show_stale_warning: true,
            stale_after_ms: staleness::DEFAULT_STALE_AFTER_MS,
            stream_thresholds: Vec::new(),
        }
    }
}

impl WidgetTrait for MessageViewerWidget {
    fn show(&self, ui: &mut Ui, data_store: &mut DataStore) {
        let text_size = self.text_size as f32;

        let widget_rect = ui.max_rect();
        Frame::new().inner_margin(ui.spacing().window_margin).show(ui, |ui| {
            // Draw the inset header outside the scroll area so it remains fixed
            let mut header_right = widget_rect.left();
            if !self.header.is_empty() {
                header_right = Frame::new()
                    .inner_margin(Margin {
                        left: INNER_MARGIN,
                        right: INNER_MARGIN,
                        top: INNER_MARGIN,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(&self.header)
                                    .size(text_size * HEADER_TEXT_SIZE_SCALE)
                                    .strong(),
                            )
                            .extend()
                            .selectable(false),
                        )
                        .rect
                        .right()
                    })
                    .inner;
            }

            // Show the padded empty state without constructing grid geometry
            if self.streams.is_empty() {
                Frame::new().inner_margin(INNER_MARGIN).show(ui, |ui| {
                    ui.add(
                        Label::new(RichText::new("No fields selected").size(text_size).weak())
                            .extend()
                            .selectable(false),
                    );
                });
                return;
            }

            // Represent the laid-out data needed to paint one row without further measurement
            struct PreparedRow {
                name_galley: std::sync::Arc<egui::Galley>,
                value_galley: std::sync::Arc<egui::Galley>,
                name_baseline: f32,
                value_baseline: f32,
                freshness: Freshness,
                breach: Option<Breach>,
            }

            // Initialize shared rendering resources and grid geometry accumulators
            let app_style = ui.app_style();
            let text_color = ui.visuals().text_color();
            let weak_text_color = ui.visuals().weak_text_color();
            let threshold_color = threshold::color(ui);
            let timeout_fill = app_style.timeout_fill;
            let name_font = app_style.base_font_of(text_size);
            let value_font = FontId::monospace(text_size);
            let mut name_width: f32 = 0.;
            let mut value_width: f32 = 0.;
            // Track the largest distance above the shared baseline, including badge padding
            let mut row_ascent: f32 = 0.;
            // Track the largest distance below the shared baseline, including badge padding
            let mut row_descent: f32 = 0.;
            let mut stale_count = 0;
            let mut oldest = Freshness::Fresh;
            let mut breach_counts = BreachCounts::default();
            // Reserve a marker column only while a threshold can mark values
            let any_threshold = self
                .stream_thresholds
                .iter()
                .any(|entry| entry.thresholds.lower_enabled || entry.thresholds.upper_enabled);

            // Prepare each selected stream and accumulate grid measurements in the same pass
            let rows = self
                .streams
                .iter()
                .enumerate()
                .map(|(position, stream)| {
                    // Resolve the persistent display name and latest formatted stream value
                    let name = self
                        .stream_names
                        .get(position)
                        .map(String::as_str)
                        .unwrap_or("Unavailable field");
                    let latest = data_store.latest(*stream);
                    // Highlight values that have not been updated within the configured timeout
                    let freshness = match latest.as_ref() {
                        Some((timestamp, _)) if self.show_stale_warning => {
                            staleness::freshness(ui, data_store, *timestamp, self.stale_after_ms)
                        }
                        _ => Freshness::Fresh,
                    };

                    // Mark values past a threshold with their direction, in red unless the stale badge is behind them
                    let breach = latest.as_ref().and_then(|(_, value)| {
                        let entry = self.stream_thresholds.iter().find(|entry| entry.stream == *stream)?;
                        entry.thresholds.check(value)
                    });
                    breach_counts.add(breach);
                    let (value_text, value_color) = match (latest.as_ref(), breach) {
                        (Some((_, value)), Some(breach)) if freshness.is_stale() => {
                            (format!("{} {value}", breach.marker()), text_color)
                        }
                        (Some((_, value)), Some(breach)) => (format!("{} {value}", breach.marker()), threshold_color),
                        (Some((_, value)), None) if any_threshold => (format!("  {value}"), text_color),
                        (Some((_, value)), None) => (value.to_string(), text_color),
                        (None, _) => ("No data".to_owned(), weak_text_color),
                    };

                    // Keep the oldest stale value for the widget-level tag
                    if freshness.is_stale() {
                        stale_count += 1;
                        if freshness.age() > oldest.age() {
                            oldest = freshness;
                        }
                    }

                    // Lay out both text columns and cache their typographic baselines
                    let name_galley = ui
                        .painter()
                        .layout_no_wrap(name.to_owned(), name_font.clone(), text_color);
                    let value_galley = ui.painter().layout_no_wrap(value_text, value_font.clone(), value_color);
                    let name_baseline = galley_baseline(&name_galley);
                    let value_baseline = galley_baseline(&value_galley);
                    let value_visual_bounds = galley_visual_vertical_bounds(&value_galley);

                    // Accumulate the shared grid geometry before storing the prepared row
                    name_width = name_width.max(name_galley.size().x);
                    value_width = value_width.max(value_galley.size().x + STALE_VALUE_HORIZONTAL_PADDING * 2.);
                    row_ascent = row_ascent
                        .max(name_baseline.max(value_baseline - value_visual_bounds.0 + STALE_VALUE_VERTICAL_PADDING));
                    row_descent = row_descent.max(
                        (name_galley.size().y - name_baseline)
                            .max(value_visual_bounds.1 - value_baseline + STALE_VALUE_VERTICAL_PADDING),
                    );

                    PreparedRow {
                        name_galley,
                        value_galley,
                        name_baseline,
                        value_baseline,
                        freshness,
                        breach,
                    }
                })
                .collect::<Vec<_>>();

            // Finalize the shared row height and minimum unwrapped grid width
            let row_height = row_ascent + row_descent;
            let minimum_width = name_width + ui.spacing().item_spacing.x + value_width;

            // Fill the viewport and scroll whenever the unwrapped rows no longer fit
            ScrollArea::both()
                .id_salt("message_viewer_scroll")
                .auto_shrink([false, false])
                .min_scrolled_width(0.)
                .min_scrolled_height(0.)
                .content_margin(INNER_MARGIN)
                .show_viewport(ui, |ui, viewport| {
                    // Fit the grid to the padded viewport or preserve its minimum content width
                    ui.spacing_mut().item_spacing.y = ROW_SPACING;
                    let content_margin = f32::from(INNER_MARGIN) * 2.;
                    let available_width = (viewport.width() - content_margin).max(0.);
                    let row_width = available_width.max(minimum_width);
                    ui.set_min_width(row_width);

                    // Allocate each row and position both columns on the shared baseline
                    for prepared_row in rows {
                        let (row, row_response) = ui.allocate_exact_size(vec2(row_width, row_height), Sense::hover());
                        let name_position = pos2(row.left(), row.top() + row_ascent - prepared_row.name_baseline);
                        let value_position = pos2(
                            row.right() - STALE_VALUE_HORIZONTAL_PADDING - prepared_row.value_galley.size().x,
                            row.top() + row_ascent - prepared_row.value_baseline,
                        );

                        // Measure the value's rendered glyph bounds for its badge and hover area
                        let visual_bounds = galley_visual_vertical_bounds(&prepared_row.value_galley);
                        let value_rect = Rect::from_min_max(
                            pos2(
                                value_position.x - STALE_VALUE_HORIZONTAL_PADDING,
                                value_position.y + visual_bounds.0 - STALE_VALUE_VERTICAL_PADDING,
                            ),
                            pos2(
                                value_position.x + prepared_row.value_galley.size().x + STALE_VALUE_HORIZONTAL_PADDING,
                                value_position.y + visual_bounds.1 + STALE_VALUE_VERTICAL_PADDING,
                            ),
                        );

                        // Paint the badge behind stale values
                        let stale_age = prepared_row.freshness.age();
                        if stale_age.is_some() {
                            ui.painter()
                                .rect_filled(value_rect, CornerRadius::same(3), timeout_fill);
                        }

                        // Explain stale values and values past a threshold on hover
                        if stale_age.is_some() || prepared_row.breach.is_some() {
                            let mut explanation = Vec::new();
                            if let Some(breach) = prepared_row.breach {
                                explanation.push(breach.description());
                            }
                            if let Some(stale_age) = stale_age {
                                if matches!(prepared_row.freshness, Freshness::NoLink { .. }) {
                                    explanation.push("No frames are being received".to_owned());
                                }
                                explanation.push(format_stale_age(stale_age));
                            }
                            let value_response =
                                ui.interact(value_rect, row_response.id.with("value_warning"), Sense::hover());
                            if value_response.hovered() && stale_age.is_some() {
                                ui.ctx().request_repaint_after(Duration::from_secs(1));
                            }
                            value_response.on_hover_text(explanation.join("\n"));
                        }

                        // Paint the prepared name and value text over the completed row background
                        ui.painter().galley(name_position, prepared_row.name_galley, text_color);
                        ui.painter()
                            .galley(value_position, prepared_row.value_galley, text_color);
                    }
                });

            // Summarize stale rows and rows past a threshold in side-by-side tags above the scrolled content
            let tooltip = format!("{stale_count} of {} values stale", self.streams.len());
            let stale_tag = staleness::paint_tag(ui, widget_rect, Align2::RIGHT_TOP, oldest, Some(tooltip));
            // Keep the threshold tag clear of the header, skipping it when there is no room
            let mut threshold_area = widget_rect;
            threshold_area.min.x = header_right;
            threshold::paint_summary_tag(ui, threshold_area, Align2::RIGHT_TOP, stale_tag, breach_counts);
        });
    }

    fn data_settings(&mut self) -> Vec<WidgetDataSetting<'_>> {
        vec![WidgetDataSetting::multiple_streams_with_names(
            "streams",
            "Streams",
            &mut self.streams,
            &mut self.stream_names,
        )]
    }

    fn settings(&mut self) -> Vec<WidgetSetting<'_>> {
        let show_stale_after = self.show_stale_warning;
        let mut settings = vec![
            WidgetSetting::text_box("header", "Header", &mut self.header),
            WidgetSetting::integer(
                "text_size",
                "Text size",
                &mut self.text_size,
                1..=i64::MAX,
                Some(1),
                None,
            ),
            WidgetSetting::checkbox("show_stale_warning", "Show stale warning", &mut self.show_stale_warning),
        ];
        if show_stale_after {
            settings.push(staleness::stale_after_setting(&mut self.stale_after_ms));
        }
        // Keep one threshold entry per selected stream in display order, carrying limits across source changes
        let synchronized = self.stream_thresholds.len() == self.streams.len()
            && self
                .stream_thresholds
                .iter()
                .zip(&self.streams)
                .all(|(entry, stream)| entry.stream == *stream);
        if !synchronized {
            let previous = std::mem::take(&mut self.stream_thresholds);
            self.stream_thresholds = self
                .streams
                .iter()
                .map(|stream| {
                    let existing = previous
                        .iter()
                        .find(|entry| entry.stream == *stream)
                        .or_else(|| previous.iter().find(|entry| entry.stream.data_key == stream.data_key));
                    StreamThresholds {
                        stream: *stream,
                        thresholds: existing.map(|entry| entry.thresholds).unwrap_or_default(),
                    }
                })
                .collect();
        }

        // Edit every stream's limits in one table named like the rows
        let rows = self
            .stream_thresholds
            .iter_mut()
            .enumerate()
            .map(|(position, entry)| {
                let name = self
                    .stream_names
                    .get(position)
                    .map_or("Unavailable field", String::as_str);
                (name, &mut entry.thresholds)
            })
            .collect();
        settings.push(WidgetSetting::StreamThresholds {
            id: "stream_thresholds",
            label: "Thresholds",
            rows,
        });

        settings
    }

    fn display_name(&self) -> &'static str {
        "Message viewer"
    }

    fn default_size(&self) -> Vec2 {
        vec2(3., 2.)
    }
}

/// Thresholds configured for one displayed stream.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct StreamThresholds {
    /// Stream the limits apply to.
    stream: StreamKey,
    /// Lower and upper limits of the stream's values.
    thresholds: Thresholds,
}

/// Returns the first text row's baseline relative to the galley's top edge.
fn galley_baseline(galley: &egui::Galley) -> f32 {
    galley
        .rows
        .first()
        .and_then(|row| row.glyphs.first().map(|glyph| row.pos.y + glyph.pos.y))
        .unwrap_or(galley.size().y)
}

/// Returns the rendered glyph bounds from the galley's top edge.
///
/// The returned tuple contains the top and bottom positions in logical points.
fn galley_visual_vertical_bounds(galley: &egui::Galley) -> (f32, f32) {
    if galley.mesh_bounds.is_positive() {
        (galley.mesh_bounds.top(), galley.mesh_bounds.bottom())
    } else {
        (galley.rect.top(), galley.rect.bottom())
    }
}

/// Formats the elapsed sample age for a stale-value tooltip.
///
/// Returns a sentence using the largest fully elapsed whole time unit.
fn format_stale_age(age: f64) -> String {
    let seconds = age.floor() as u64;
    let (count, unit) = if seconds >= 86_400 {
        (seconds / 86_400, "day")
    } else if seconds >= 3_600 {
        (seconds / 3_600, "hour")
    } else if seconds >= 60 {
        (seconds / 60, "minute")
    } else {
        (seconds, "second")
    };
    let plural = if count == 1 { "" } else { "s" };

    format!("Last updated {count} {unit}{plural} ago")
}

#[cfg(test)]
mod tests {
    use crate::dataflow::testing::stream_key;

    use super::*;

    #[test]
    fn stream_names_round_trip_through_json() {
        let widget = MessageViewerWidget {
            header: "Telemetry".to_owned(),
            streams: vec![stream_key(0, 0)],
            stream_names: vec!["Altitude".to_owned()],
            text_size: 18,
            show_stale_warning: false,
            stale_after_ms: 2500,
            stream_thresholds: vec![StreamThresholds {
                stream: stream_key(0, 0),
                thresholds: Thresholds {
                    lower_enabled: true,
                    lower: -1.5,
                    upper_enabled: false,
                    upper: 10.,
                },
            }],
        };

        let json = serde_json::to_string(&widget).unwrap();
        let restored: MessageViewerWidget = serde_json::from_str(&json).unwrap();

        assert_eq!(restored, widget);
    }
}
