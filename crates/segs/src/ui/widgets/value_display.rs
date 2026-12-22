use egui::{Align2, Ui};
use serde::{Deserialize, Serialize};

use crate::{
    dataflow::{DataValue, StreamKey, store::DataStore},
    ui::{
        components::{
            centered_value, staleness,
            threshold::{self, Thresholds},
        },
        widget_settings::{WidgetDataSetting, WidgetSetting},
        widgets::WidgetTrait,
    },
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ValueDisplayWidget {
    label: String,
    stream: Option<StreamKey>,
    auto_size: bool,
    text_size: i64,
    /// Milliseconds without a new sample after which the value is dimmed and tagged stale.
    stale_after_ms: i64,
    /// Limits past which the value is shown in red and tagged.
    thresholds: Thresholds,
}

impl Default for ValueDisplayWidget {
    /// Creates an unconfigured value display.
    fn default() -> Self {
        Self {
            label: "Value".to_owned(),
            stream: None,
            auto_size: true,
            text_size: centered_value::DEFAULT_TEXT_SIZE,
            stale_after_ms: staleness::DEFAULT_STALE_AFTER_MS,
            thresholds: Thresholds::default(),
        }
    }
}

impl WidgetTrait for ValueDisplayWidget {
    fn show(&self, ui: &mut Ui, data_store: &mut DataStore) {
        // Dim placeholders and values that stopped updating, and flag values past a threshold
        let (value, freshness, dimmed, breach) = match self.latest(data_store) {
            Ok((timestamp, value)) => {
                let freshness = staleness::freshness(ui, data_store, timestamp, self.stale_after_ms);
                let breach = self.thresholds.check(&value);
                (value.to_string(), freshness, freshness.is_stale(), breach)
            }
            Err(placeholder) => (placeholder.to_owned(), staleness::Freshness::Fresh, true, None),
        };
        centered_value::show(
            ui,
            &self.label,
            &value,
            &value,
            None,
            self.auto_size,
            self.text_size,
            true,
            dimmed,
            breach.is_some(),
        );

        // Place the threshold tag beside the stale tag in the same corner
        let rect = ui.max_rect();
        let stale_tag = staleness::paint_tag(ui, rect, Align2::RIGHT_TOP, freshness, None);
        threshold::paint_tag(ui, rect, Align2::RIGHT_TOP, stale_tag, breach);
    }

    fn data_settings(&mut self) -> Vec<WidgetDataSetting<'_>> {
        vec![WidgetDataSetting::single_stream("stream", "Stream", &mut self.stream)]
    }

    fn settings(&mut self) -> Vec<WidgetSetting<'_>> {
        let show_text_size = !self.auto_size;
        let mut settings = vec![
            WidgetSetting::text_box("label", "Label", &mut self.label),
            WidgetSetting::checkbox("auto_size", "Auto size", &mut self.auto_size),
        ];

        if show_text_size {
            settings.push(WidgetSetting::integer(
                "text_size",
                "Text size",
                &mut self.text_size,
                2..=500,
                Some(1),
                Some(centered_value::TEXT_SIZE_SETTING_WIDTH),
            ));
        }
        settings.push(staleness::stale_after_setting(&mut self.stale_after_ms));
        settings.extend(self.thresholds.settings());

        settings
    }

    /// Returns the widget's gallery name.
    fn display_name(&self) -> &'static str {
        "Value display"
    }
}

impl ValueDisplayWidget {
    /// Returns the latest sample of the selected stream.
    ///
    /// The returned tuple contains the sample's store-clock timestamp and its value.
    /// Returns `Err` with a placeholder when no stream is selected or it has no samples yet.
    fn latest(&self, data_store: &DataStore) -> Result<(f64, DataValue), &'static str> {
        let stream = self.stream.ok_or("No stream")?;
        data_store.latest(stream).ok_or("No data")
    }
}
