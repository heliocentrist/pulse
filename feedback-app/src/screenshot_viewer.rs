//! A separate, modeless read-only viewer. Never hides the brief or companion,
//! never records strokes, and never shares the prewarmed F8/editor surface.
use super::*;
use crate::{object_ui as o, panel_motion::PanelMotion};

#[derive(Default)]
pub(super) struct Viewer {
    allocated: bool,
    frame_id: Option<String>,
    ready: u8,
    motion: PanelMotion,
    position: Option<Pos2>,
    dragging: Option<crate::companion_position::Drag>,
}

fn viewer_layout(work: Vec2, image: [u32; 2]) -> (Vec2, Rect) {
    let maximum = Vec2::new(
        (work.x * 0.64).clamp(320., 990.).min(work.x - 32.),
        (work.y * 0.74).clamp(240., 760.).min(work.y - 32.),
    );
    let available = maximum - Vec2::new(40., 78.);
    let original = Vec2::new(image[0].max(1) as f32, image[1].max(1) as f32);
    let image_size = original
        * (available.x / original.x)
            .min(available.y / original.y)
            .min(1.);
    let window = image_size + Vec2::new(40., 78.);
    let image_rect = Rect::from_min_size(Pos2::new(20., 56.), image_size);
    (window, image_rect)
}

impl Review {
    pub(super) fn screenshot_viewer(&mut self, ctx: &egui::Context) {
        if self.drawing {
            // Do no viewer layout, image work or animation during F8 drawing.
            self.viewer = Viewer::default();
            return;
        }
        let active = self.viewing.is_some() && !self.drawing && !self.capturing;
        if !self.viewer.allocated && !active {
            return;
        }
        if let Some(id) = self.viewing.as_ref() {
            if self.viewer.frame_id.as_ref() != Some(id) {
                self.viewer.frame_id = Some(id.clone());
            }
        }
        let Some(capture) = self
            .viewer
            .frame_id
            .as_ref()
            .and_then(|id| self.session.captures.iter().find(|c| &c.id == id))
            .cloned()
        else {
            return;
        };
        let Some(texture) = self.texture(ctx, &capture.id) else {
            return;
        };
        self.viewer.allocated = true;
        let [left, top, right, bottom] = platform::desktop_work_area();
        let (size, target_image) =
            viewer_layout(Vec2::new(right - left, bottom - top), capture.size);
        let target_frame = target_image.expand(7.);
        let root_time = ctx.input(|i| i.time);
        let reduced = self.dock.reduce_motion || self.drawing;
        let frame = self.viewer.motion.sample(
            root_time,
            (active && self.viewer.ready >= 2).then_some(target_frame),
            reduced,
        );
        let show = frame.is_some();
        let origin = self.viewer.position.unwrap_or_else(|| {
            Pos2::new(
                left + (right - left - size.x) * 0.35,
                top + (bottom - top - size.y) * 0.4,
            )
        });
        let builder = egui::ViewportBuilder::default()
            .with_title("Pulse — screenshot viewer")
            .with_position(origin)
            .with_inner_size(size)
            .with_visible(show)
            .with_active(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        let parent_ctx = ctx.clone();
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("saved-screenshot-viewer"),
            builder,
            |ctx, _| {
                if ctx.input(|i| i.viewport().close_requested() || i.key_pressed(egui::Key::Escape))
                {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                    self.viewing = None;
                    parent_ctx.request_repaint();
                    ctx.request_repaint();
                }
                // Warm up the GL surface while hidden before its first entrance.
                if self.viewer.ready < 2 {
                    self.viewer.ready += 1;
                    ctx.request_repaint_after(Duration::from_millis(16));
                    parent_ctx.request_repaint_after(Duration::from_millis(16));
                }
                let Some(frame) = frame else {
                    return;
                };
                if frame.moving {
                    ctx.request_repaint_after(Duration::from_millis(16));
                    parent_ctx.request_repaint_after(Duration::from_millis(16));
                }
                let offset = Vec2::new(0., 8. * (1. - frame.opacity));
                let panel = frame.rect.translate(offset);
                let image_rect = panel.shrink(7.);
                let header = Rect::from_min_max(
                    panel.left_top() - Vec2::new(0., 42.),
                    panel.right_top() - Vec2::new(0., 7.),
                );
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        ui.set_opacity(frame.opacity);
                        if !active {
                            ui.disable();
                        }
                        o::shadow(ui.painter(), panel, 10);
                        ui.painter().rect_filled(panel, 10., o::PANEL);
                        ui.painter().rect_stroke(
                            panel,
                            10.,
                            Pen::new(1_f32, o::LINE),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().image(
                            texture.id(),
                            image_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                            Color32::WHITE,
                        );
                        self.paint_marks(ui.painter(), image_rect, &capture.id);
                        ui.painter().rect_filled(header, 6., o::PANEL);
                        o::metal(ui.painter(), header, 6.);
                        ui.painter().text(
                            header.left_center() + Vec2::new(13., 0.),
                            egui::Align2::LEFT_CENTER,
                            "Captured screen",
                            o::body(12.),
                            o::INK,
                        );
                        let drag = Rect::from_min_max(header.min, header.max - Vec2::new(44., 0.));
                        let move_window = ui.interact(
                            drag,
                            ui.id().with("move-screenshot-viewer"),
                            egui::Sense::drag(),
                        );
                        if move_window.drag_started() {
                            if let Some(pointer) = ui.input(|i| i.pointer.press_origin()) {
                                self.viewer.dragging = Some(crate::companion_position::Drag {
                                    pointer: origin + pointer.to_vec2(),
                                    anchor: origin,
                                });
                            }
                        }
                        if let Some(drag) = self.viewer.dragging {
                            if let Some(pointer) =
                                platform::cursor_in_points(ctx.pixels_per_point())
                            {
                                let desired = drag.at(pointer);
                                let position = Pos2::new(
                                    desired.x.clamp(left, right - size.x),
                                    desired.y.clamp(top, bottom - size.y),
                                );
                                self.viewer.position = Some(position);
                                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(
                                    position,
                                ));
                            }
                            ctx.request_repaint();
                            if !ui.input(|i| i.pointer.primary_down()) {
                                self.viewer.dragging = None;
                            }
                        }
                        move_window.on_hover_cursor(egui::CursorIcon::Grab);
                        let close = Rect::from_min_size(
                            header.right_top() - Vec2::new(35., 0.),
                            Vec2::new(35., 35.),
                        );
                        let hit = o::icon_segment(
                            ui,
                            close,
                            "close-floating-screenshot",
                            "Close screenshot",
                            o::Icon::Close,
                            false,
                            true,
                        );
                        if hit.clicked() {
                            self.viewing = None;
                            parent_ctx.request_repaint();
                            ctx.request_repaint();
                        }
                    });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn viewer_is_bounded_and_preserves_portrait_and_landscape_aspect() {
        for work in [Vec2::new(1920., 1040.), Vec2::new(1280., 720.)] {
            for source in [[3840, 2160], [1200, 2000], [800, 600]] {
                let (window, image) = viewer_layout(work, source);
                assert!(window.x < work.x && window.y < work.y);
                assert!(Rect::from_min_size(Pos2::ZERO, window).contains_rect(image.expand(7.)));
                assert!((image.aspect_ratio() - source[0] as f32 / source[1] as f32).abs() < 0.001);
            }
        }
    }
}
