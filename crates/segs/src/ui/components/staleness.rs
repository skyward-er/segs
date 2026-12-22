use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Ui, vec2};
use segs_ui::style::CtxStyleExt;

use crate::{
    dataflow::store::DataStore,
    ui::{components::centered_value, widget_settings::WidgetSetting},
};

/// Default milliseconds without a new sample after which a value counts as stale.
pub const DEFAULT_STALE_AFTER_MS: i64 = 1000;
const STALE_AFTER_STEP_MS: i64 = 100;
const MAX_STALE_AFTER_MS: i64 = 3_600_000;
const STALE_AFTER_SETTING_WIDTH: f32 = 96.;
const TAG_MARGIN: f32 = 4.;
const TAG_PADDING: f32 = 3.;
const TAG_HEIGHT_RATIO: f32 = 0.18;
const MIN_TAG_FONT_SIZE: f32 = 9.;
const MAX_TAG_FONT_SIZE: f32 = 13.;

/// How recent a displayed sample is relative to a widget's stale threshold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Freshness {
    /// The sample arrived within the threshold.
    Fresh,
    /// The sample is older than the threshold while other frames keep arriving.
    Stale {
        /// Seconds since the sample was received.
        age: f64,
    },
    /// The sample is older than the threshold and no frame from any source arrived within it.
    NoLink {
        /// Seconds since the sample was received.
        age: f64,
    },
}

impl Freshness {
    /// Returns whether the value should be dimmed and tagged.
    pub fn is_stale(self) -> bool {
        self != Self::Fresh
    }

    /// Returns the sample age in seconds, or `None` while the sample is fresh.
    pub fn age(self) -> Option<f64> {
        match self {
            Self::Fresh => None,
            Self::Stale { age } | Self::NoLink { age } => Some(age),
        }
    }

    /// Returns the short tag text, such as `STALE 4s`, or `None` while the sample is fresh.
    pub fn tag(self) -> Option<String> {
        match self {
            Self::Fresh => None,
            Self::Stale { age } => Some(format!("STALE {}", short_age(age))),
            Self::NoLink { age } => Some(format!("NO LINK {}", short_age(age))),
        }
    }

    /// Returns the tag tooltip explaining the state, or `None` while the sample is fresh.
    pub fn description(self) -> Option<String> {
        match self {
            Self::Fresh => None,
            Self::Stale { age } => Some(format!("No new sample for {age:.1} s")),
            Self::NoLink { age } => Some(format!("No new sample for {age:.1} s and no frames are being received")),
        }
    }
}

/// Classifies a sample recorded at `timestamp` on the store clock against `stale_after_ms`.
///
/// Returns [`Freshness::Fresh`] while the sample is younger than the threshold. Older
/// samples are [`Freshness::NoLink`] when no frame from any source arrived within the
/// threshold either, otherwise [`Freshness::Stale`]. Schedules a repaint for the moment
/// a fresh sample turns stale, or for the next whole second of a stale sample's age so
/// its tag keeps counting.
pub fn freshness(ui: &Ui, data_store: &DataStore, timestamp: f64, stale_after_ms: i64) -> Freshness {
    let stale_after = stale_after_ms.max(1) as f64 / 1000.;
    let now = data_store.now();
    let age = (now - timestamp).max(0.);

    // Repaint when the fresh value turns stale
    if age < stale_after {
        if let Ok(delay) = Duration::try_from_secs_f64(stale_after - age) {
            ui.ctx().request_repaint_after(delay);
        }
        return Freshness::Fresh;
    }

    // Repaint on the next whole second so the tag age keeps counting
    if let Ok(delay) = Duration::try_from_secs_f64(1. - age.fract()) {
        ui.ctx().request_repaint_after(delay);
    }

    // Blame the link when nothing at all arrived within the threshold
    let link_silent = data_store
        .last_received()
        .is_none_or(|received| now - received >= stale_after);
    if link_silent {
        Freshness::NoLink { age }
    } else {
        Freshness::Stale { age }
    }
}

/// Returns the "Stale after (ms)" setting shared by every telemetry widget.
pub fn stale_after_setting(stale_after_ms: &mut i64) -> WidgetSetting<'_> {
    WidgetSetting::integer(
        "stale_after_ms",
        "Stale after (ms)",
        stale_after_ms,
        1..=MAX_STALE_AFTER_MS,
        Some(STALE_AFTER_STEP_MS),
        Some(STALE_AFTER_SETTING_WIDTH),
    )
}

/// Paints the warning tag of a stale `freshness` in the `align` corner of `rect`.
///
/// Does nothing while the sample is fresh or when `rect` is too small to hold the
/// tag. `tooltip` overrides the default hover explanation.
pub fn paint_tag(ui: &Ui, rect: Rect, align: Align2, freshness: Freshness, tooltip: Option<String>) {
    let Some(text) = freshness.tag() else {
        return;
    };

    // Size the tag text to the widget and skip it when it cannot fit
    let fill = ui.app_style().timeout_fill.to_opaque();
    let font_size = (rect.height() * TAG_HEIGHT_RATIO).clamp(MIN_TAG_FONT_SIZE, MAX_TAG_FONT_SIZE);
    let galley = ui.painter().layout_no_wrap(
        text,
        FontId::proportional(font_size),
        centered_value::contrasting_text(fill),
    );
    let tag_size = galley.size() + vec2(2. * TAG_PADDING, TAG_PADDING);
    let inner = rect.shrink(TAG_MARGIN);
    if tag_size.x > inner.width() || tag_size.y > inner.height() {
        return;
    }

    // Paint the pill above the widget contents
    let tag_rect = align.align_size_within_rect(tag_size, inner);
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(tag_rect, CornerRadius::same(3), fill);
    painter.galley(tag_rect.min + vec2(TAG_PADDING, TAG_PADDING * 0.5), galley, fill);

    // Explain the tag on hover
    if let Some(description) = tooltip.or_else(|| freshness.description()) {
        ui.interact(tag_rect, ui.id().with("stale_tag"), Sense::hover())
            .on_hover_text(description);
    }
}

/// Returns `color` faded the same way as egui's weak text.
pub fn dim(ui: &Ui, color: Color32) -> Color32 {
    color.gamma_multiply(ui.visuals().weak_text_alpha)
}

/// Returns `fill` blended halfway into the panel background.
pub fn dim_fill(ui: &Ui, fill: Color32) -> Color32 {
    fill.to_opaque().lerp_to_gamma(ui.visuals().panel_fill, 0.5)
}

/// Formats an age in its largest whole unit, such as `4s`, `2m` or `1h`.
fn short_age(age: f64) -> String {
    let seconds = age.floor() as u64;
    match seconds {
        0..60 => format!("{seconds}s"),
        60..3_600 => format!("{}m", seconds / 60),
        _ => format!("{}h", seconds / 3_600),
    }
}
