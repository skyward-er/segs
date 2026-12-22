use egui::{Align, Align2, Color32, CornerRadius, FontId, Rect, Sense, Ui, vec2};

use crate::ui::components::centered_value;

const TAG_MARGIN: f32 = 4.;
const TAG_PADDING: f32 = 3.;
const TAG_HEIGHT_RATIO: f32 = 0.18;
const MIN_TAG_FONT_SIZE: f32 = 9.;
const MAX_TAG_FONT_SIZE: f32 = 13.;

/// Paints a warning pill reading `text` in the `align` top corner of `rect`.
///
/// `beside` is a tag already painted in the same corner of `rect`, which this one is placed
/// next to on the same line, toward the widget's center, so stacked tags never cover more
/// than one line of content. The text size follows the height of `rect`, and hovering the
/// pill shows `tooltip`. Tags in one widget must use distinct fills, which also tell their
/// hover areas apart.
///
/// Returns the pill's screen rect, or `None` when the remaining space is too small to hold
/// it and nothing was painted.
pub fn paint(
    ui: &Ui,
    rect: Rect,
    align: Align2,
    beside: Option<Rect>,
    text: String,
    colors: TagColors,
    tooltip: String,
) -> Option<Rect> {
    // Size the tag text to the widget and skip it when it cannot fit
    let fill = colors.fill.to_opaque();
    let font_size = (rect.height() * TAG_HEIGHT_RATIO).clamp(MIN_TAG_FONT_SIZE, MAX_TAG_FONT_SIZE);
    let text_color = colors.text.unwrap_or_else(|| centered_value::contrasting_text(fill));
    let galley = ui
        .painter()
        .layout_no_wrap(text, FontId::proportional(font_size), text_color);
    let tag_size = galley.size() + vec2(2. * TAG_PADDING, TAG_PADDING);
    let mut inner = rect.shrink(TAG_MARGIN);
    if let Some(beside) = beside {
        match align.x() {
            Align::Max => inner.max.x = inner.max.x.min(beside.min.x - TAG_MARGIN),
            Align::Min | Align::Center => inner.min.x = inner.min.x.max(beside.max.x + TAG_MARGIN),
        }
    }
    if tag_size.x > inner.width() || tag_size.y > inner.height() {
        return None;
    }

    // Paint the pill above the widget contents
    let tag_rect = align.align_size_within_rect(tag_size, inner);
    let painter = ui.painter().with_clip_rect(rect);
    painter.rect_filled(tag_rect, CornerRadius::same(3), fill);
    painter.galley(tag_rect.min + vec2(TAG_PADDING, TAG_PADDING * 0.5), galley, text_color);

    // Explain the tag on hover
    ui.interact(tag_rect, ui.id().with(("tag", fill)), Sense::hover())
        .on_hover_text(tooltip);

    Some(tag_rect)
}

/// Colors of one tag.
#[derive(Clone, Copy, Debug)]
pub struct TagColors {
    /// Background of the pill, painted opaque.
    pub fill: Color32,
    /// Text color, or `None` for black or white, whichever contrasts more with `fill`.
    pub text: Option<Color32>,
}
