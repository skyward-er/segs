use std::collections::VecDeque;
use std::time::{Duration, Instant};

use egui::{Align2, Area, Color32, Context, CornerRadius, Frame, Margin, Order, RichText, Stroke};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Ack,
    Nack,
}

pub struct Toast {
    pub title: String,
    pub detail: Option<String>,
    pub kind: ToastKind,
    pub expires_at: Instant,
}

#[derive(Default)]
pub struct ToastManager {
    toasts: VecDeque<Toast>,
}

impl ToastManager {
    pub fn push(&mut self, kind: ToastKind, title: impl Into<String>, detail: Option<String>) {
        let ttl = match kind {
            ToastKind::Ack => Duration::from_secs(4),
            ToastKind::Nack => Duration::from_secs(6),
        };
        if self.toasts.len() >= 3 {
            self.toasts.pop_front();
        }
        self.toasts.push_back(Toast {
            title: title.into(),
            detail,
            kind,
            expires_at: Instant::now() + ttl,
        });
    }

    pub fn render(&mut self, ctx: &Context) {
        let now = Instant::now();
        self.toasts.retain(|t| t.expires_at > now);

        if self.toasts.is_empty() {
            return;
        }

        ctx.request_repaint_after(Duration::from_millis(50));

        Area::new(egui::Id::new("segs_toast_overlay"))
            .order(Order::Foreground)
            .interactable(false)
            .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -44.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    for toast in &self.toasts {
                        let remaining = toast.expires_at.saturating_duration_since(now).as_secs_f32();
                        let alpha = (remaining / 0.4).clamp(0.0, 1.0);

                        let (bg, border, badge) = match toast.kind {
                            ToastKind::Ack => (
                                Color32::from_rgba_unmultiplied(20, 65, 35, (235.0 * alpha) as u8),
                                Color32::from_rgba_unmultiplied(60, 200, 110, (255.0 * alpha) as u8),
                                "OK",
                            ),
                            ToastKind::Nack => (
                                Color32::from_rgba_unmultiplied(80, 22, 22, (235.0 * alpha) as u8),
                                Color32::from_rgba_unmultiplied(235, 75, 75, (255.0 * alpha) as u8),
                                "ERR",
                            ),
                        };

                        let text_color =
                            Color32::from_rgba_unmultiplied(245, 245, 245, (255.0 * alpha) as u8);

                        Frame::NONE
                            .fill(bg)
                            .stroke(Stroke::new(1.5_f32, border))         
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(16, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(badge).strong().size(16.0).color(border));
                                    ui.label(
                                        RichText::new(&toast.title)
                                            .strong()
                                            .size(14.0)
                                            .color(text_color),
                                    );
                                    if let Some(detail) = &toast.detail {
                                        ui.label(
                                            RichText::new(format!("— {detail}"))
                                                .size(13.0)
                                                .color(text_color),
                                        );
                                    }
                                });
                            });

                        ui.add_space(6.0);
                    }
                });
            });
    }
}