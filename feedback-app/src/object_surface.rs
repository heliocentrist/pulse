use super::*;
use crate::object_ui as o;
#[derive(Default)]
pub(super) struct HoldSurface {
    image: Option<String>,
    ready: u8,
    visible: bool,
}
impl Review {
    pub(super) fn saved_texture(
        &mut self,
        ctx: &egui::Context,
        id: &str,
    ) -> Option<egui::TextureHandle> {
        let capture = self.session.captures.iter().find(|c| c.id == id)?;
        let mut image = image::open(self.folder.join(&capture.image))
            .ok()?
            .to_rgba8();
        for stroke in self.session.strokes.iter().filter(|s| s.frame_id == id) {
            evidence::paint(&mut image, stroke);
        }
        let filename = format!(
            "annotated-{}.png",
            id.chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .collect::<String>()
        );
        if let Err(error) = image.save(self.folder.join(filename)) {
            self.status = format!("Could not save annotated image: {error}");
        }
        Some(ctx.load_texture(
            format!("marked-{id}-{}", now()),
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        ))
    }
    pub(super) fn screen_view(&mut self, ctx: &egui::Context) {
        self.screenshot_viewer(ctx);
        // Keep this viewport alive (hidden when idle). Creating and destroying
        // a monitor-sized GL surface at every keypress causes desktop flashes.
        self.hold_view(ctx);
        let tab_hold = self.hold_mode
            && self
                .selected_capture()
                .is_some_and(|c| c.capture_mode == CaptureMode::BrowserTab);
        if self.hold_mode && !tab_hold {
            return;
        }
        // Read-only viewing has its own modeless surface. This viewport remains
        // exclusively the screenshot editor; F8's prewarmed path is unchanged.
        let read_only = false;
        let active = self.drawing;
        let Some(capture) = self.selected_capture().cloned() else {
            return;
        };
        let Some(texture) = self.texture(ctx, &capture.id) else {
            return;
        };
        if self.surface_image.as_deref() != Some(&capture.id) {
            self.surface_ready = 0;
            self.surface_image = Some(capture.id.clone());
        }
        let [left, top, right, bottom] = platform::desktop_work_area();
        let (size, image_size) =
            surface_layout(Vec2::new(right - left, bottom - top), capture.size);
        let origin = Pos2::new(
            left + (right - left - size.x) / 2.,
            top + (bottom - top - size.y) / 2.,
        );
        let show = active && self.surface_ready >= 2;
        let builder = egui::ViewportBuilder::default()
            .with_title(if read_only {
                "Pulse — screenshot"
            } else {
                "Pulse — frozen review surface"
            })
            .with_position(origin)
            .with_visible(show)
            .with_active(false)
            .with_inner_size(size)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("review-surface"),
            builder,
            |ctx, _| {
                if active
                    && ctx.input(|i| {
                        i.viewport().close_requested() || i.key_pressed(egui::Key::Escape)
                    })
                {
                    if ctx.input(|i| i.viewport().close_requested()) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    }
                    if read_only {
                        self.viewing = None;
                    } else {
                        self.finish_stroke();
                        self.save();
                        self.drawing = false;
                    }
                    self.surface_was_visible = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    return;
                }
                if show && !self.surface_was_visible {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                self.surface_was_visible = show;
                if !active && self.surface_ready >= 2 {
                    return;
                }
                let image_rect = Rect::from_min_size(Pos2::new(28., 65.), image_size);
                let frame = image_rect.expand(7.);
                let mut save_clicked = false;
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let p = ui.painter();
                        o::shadow(p, frame, 10);
                        p.rect_filled(frame, 10., o::PANEL);
                        p.rect_stroke(frame, 10., Pen::new(1_f32, o::LINE), egui::StrokeKind::Outside);
                        p.image(
                            texture.id(),
                            image_rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                            Color32::WHITE,
                        );
                        let response = ui.interact(
                            image_rect,
                            ui.id().with("red-marker-surface"),
                            if read_only {
                                egui::Sense::hover()
                            } else {
                                egui::Sense::click_and_drag()
                            },
                        );
                        if show && !read_only {
                            self.handle_marks(ctx, image_rect, &capture.id);
                        }
                        self.paint_marks(ui.painter(), image_rect, &capture.id);
                        let save = Rect::from_min_size(
                            Pos2::new(
                                frame.right() - if read_only { 26. } else { 77. },
                                frame.top() - 49.,
                            ),
                            Vec2::new(if read_only { 38. } else { 89. }, 38.),
                        );
                        let hit = o::control(
                            ui,
                            save,
                            if read_only {
                                "close-screenshot"
                            } else {
                                "save-screenshot"
                            },
                            if read_only {
                                "Close screenshot"
                            } else {
                                "Save screenshot"
                            },
                        );
                        let press = hit.is_pointer_button_down_on();
                        o::metal(ui.painter(), save, 5.);
                        if hit.hovered() {
                            ui.painter().rect_filled(
                                save.shrink(1.),
                                4.,
                                Color32::from_white_alpha(if press { 10 } else { 45 }),
                            );
                        }
                        if press {
                            ui.painter().line_segment(
                                [
                                    save.left_top() + Vec2::new(4., 2.),
                                    save.right_top() - Vec2::new(4., -2.),
                                ],
                                Pen::new(2_f32, Color32::from_black_alpha(30)),
                            );
                        }
                        if tab_hold {
                            ui.painter().text(
                                save.center(),
                                egui::Align2::CENTER_CENTER,
                                format!("Release {}", platform::draw_key_label()),
                                o::body(11.),
                                o::INK,
                            );
                        } else if !read_only {
                            ui.painter().text(
                                save.left_center() + Vec2::new(14., 0.),
                                egui::Align2::LEFT_CENTER,
                                "Save",
                                o::display(14.),
                                o::INK,
                            );
                        }
                        if !tab_hold {
                            o::icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    save.right_center() - Vec2::new(19., 0.),
                                    Vec2::splat(17.),
                                ),
                                if read_only {
                                    o::Icon::Close
                                } else {
                                    o::Icon::Check
                                },
                                o::INK,
                            );
                        }
                        save_clicked = show
                            && !tab_hold
                            && (hit.clicked()
                                || ctx.input(|i| {
                                    !read_only
                                        && i.modifiers.command
                                        && i.key_pressed(egui::Key::Enter)
                                }));
                        if show && !read_only && (response.hovered() || response.dragged()) {
                            ctx.set_cursor_icon(egui::CursorIcon::None);
                            if let Some(pos) = ctx.pointer_latest_pos() {
                                o::icon(
                                    &ctx.layer_painter(egui::LayerId::new(
                                        egui::Order::Tooltip,
                                        egui::Id::new("red-marker-cursor"),
                                    )),
                                    Rect::from_min_size(
                                        pos - Vec2::new(1.25, 28.75),
                                        Vec2::splat(30.),
                                    ),
                                    o::Icon::Marker,
                                    o::RED,
                                );
                            }
                        }
                    });
                if self.surface_ready < 2 {
                    self.surface_ready += 1;
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
                if save_clicked && read_only {
                    self.viewing = None;
                    self.surface_was_visible = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    ctx.request_repaint();
                } else if save_clicked {
                    self.finish_stroke();
                    self.save();
                    if let Some(marked) = self.saved_texture(ctx, &capture.id) {
                        self.dock.evidence = Some(marked.clone());
                        self.dock.received(capture.id.clone(), marked, true, None);
                    }
                    self.drawing = false;
                    self.surface_was_visible = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                    ctx.request_repaint();
                }
            },
        );
    }
    pub(super) fn finish_hold(&mut self, ctx: &egui::Context, cancel: bool) {
        self.finish_stroke();
        if let Some(id) = self.selected.clone() {
            if cancel {
                let ids: Vec<_> = self
                    .session
                    .strokes
                    .iter()
                    .filter(|s| s.frame_id == id)
                    .map(|s| s.id.clone())
                    .collect();
                for stroke in ids {
                    self.conversation.forget_stroke(&stroke);
                }
                self.session.strokes.retain(|s| s.frame_id != id);
                self.hold_anchor = None;
            } else if let Some(marked) = self.saved_texture(ctx, &id) {
                self.dock.evidence = Some(marked.clone());
                self.dock.received(id, marked, true, None);
            }
        }
        self.drawing = false;
        self.hold_mode = false;
        self.hold_pressed = false;
        self.hold_surface.visible = false;
        #[cfg(target_os = "macos")]
        platform::restore_review_focus();
        self.dirty = true;
        self.save();
        ctx.send_viewport_cmd_to(
            egui::ViewportId::from_hash_of("hold-draw-surface"),
            egui::ViewportCommand::Visible(false),
        );
        ctx.request_repaint();
    }
    fn hold_view(&mut self, ctx: &egui::Context) {
        profiling::scope!("pulse.hold.viewport");
        let active = self.hold_mode
            && self.drawing
            && self
                .selected_capture()
                .is_some_and(|c| c.capture_mode != CaptureMode::BrowserTab);
        if active && self.hold_surface.image != self.selected {
            self.hold_surface.image = self.selected.clone();
            self.hold_surface.ready = 0;
            self.hold_surface.visible = false;
        }
        let Some((id, capture_origin, capture_size)) = self
            .session
            .captures
            .iter()
            .find(|c| Some(&c.id) == self.hold_surface.image.as_ref())
            .map(|c| (c.id.clone(), c.origin, c.size))
        else {
            return;
        };
        let Some(texture) = self.texture(ctx, &id) else {
            return;
        };
        let scale = platform::display_scale(capture_origin);
        let (origin, size, image_rect) = hold_layout(capture_origin, capture_size, scale);
        let show = active && self.hold_surface.ready >= 2;
        let builder = egui::ViewportBuilder::default()
            .with_title("Pulse — hold to draw")
            .with_position(origin)
            .with_inner_size(size)
            .with_visible(show)
            .with_active(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("hold-draw-surface"),
            builder,
            |ctx, _| {
                profiling::scope!("pulse.hold.ui");
                if show {
                    draw_profile::benchmark(ctx);
                }
                if active
                    && ctx.input(|i| {
                        i.key_pressed(egui::Key::Escape) || i.viewport().close_requested()
                    })
                {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.finish_hold(ctx, true);
                    return;
                }
                // Configure the window once while warming its first image,
                // never in the pointer-motion rendering loop.
                if self.hold_surface.ready == 0 {
                    platform::exclude_review_windows(true);
                }
                if show && !self.hold_surface.visible {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                self.hold_surface.visible = show;
                if !active {
                    return;
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        // Crop one physical pixel at the monitor edge instead
                        // of resizing the screenshot or entering fullscreen.
                        let rect = image_rect;
                        ui.painter().image(
                            texture.id(),
                            rect,
                            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                            Color32::WHITE,
                        );
                        if show {
                            profiling::scope!("pulse.hold.input");
                            self.handle_marks(ctx, rect, &id);
                        }
                        {
                            profiling::scope!("pulse.hold.ink");
                            self.paint_marks(ui.painter(), rect, &id);
                        }
                        let frame = ui.max_rect();
                        ui.painter().rect_stroke(
                            frame,
                            0.,
                            Pen::new(3_f32, o::RED),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().rect_stroke(
                            frame.shrink(3.),
                            0.,
                            Pen::new(1_f32, Color32::from_white_alpha(170)),
                            egui::StrokeKind::Inside,
                        );
                        let label = format!("Release {} to save", platform::draw_key_label());
                        let tag_w = (label.chars().count() as f32 * 7.5 + 34.).max(150.);
                        let tag = Rect::from_center_size(
                            Pos2::new(frame.center().x, frame.top() + 26.),
                            Vec2::new(tag_w, 28.),
                        );
                        o::metal(ui.painter(), tag, 5.);
                        ui.painter().text(
                            tag.center(),
                            egui::Align2::CENTER_CENTER,
                            label,
                            o::display(12.),
                            o::INK,
                        );
                        if show {
                            ctx.set_cursor_icon(egui::CursorIcon::None);
                            if let Some(pos) = ctx.pointer_latest_pos() {
                                o::icon(
                                    &ctx.layer_painter(egui::LayerId::new(
                                        egui::Order::Tooltip,
                                        egui::Id::new("hold-marker"),
                                    )),
                                    Rect::from_min_size(
                                        pos - Vec2::new(1.25, 28.75),
                                        Vec2::splat(30.),
                                    ),
                                    o::Icon::Marker,
                                    o::RED,
                                );
                            }
                        }
                    });
                if self.hold_surface.ready < 2 {
                    self.hold_surface.ready += 1;
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
                // egui-winit repaints on mouse movement/button events. There
                // is no need to poll and repaint a static desktop continuously.
            },
        );
    }
    fn handle_marks(&mut self, ctx: &egui::Context, image_rect: Rect, frame_id: &str) {
        let normalize = |p: Pos2| {
            [
                (p.x - image_rect.left()) / image_rect.width(),
                (p.y - image_rect.top()) / image_rect.height(),
            ]
        };
        for event in ctx.input(|i| i.raw.events.clone()) {
            match event {
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    ..
                } if image_rect.contains(pos) => {
                    let pt = normalize(pos);
                    self.anchor = Some(pt);
                    self.redo_strokes.clear();
                    self.session.strokes.push(Stroke {
                        id: format!("stroke-{}-{}", now(), self.session.strokes.len()),
                        started_at_ms: now(),
                        completed_at_ms: 0,
                        frame_id: frame_id.to_owned(),
                        points: vec![pt],
                        tool: "Pen".into(),
                    });
                    self.active_stroke = Some(self.session.strokes.len() - 1);
                    self.conversation.drawing_changed(Instant::now());
                }
                egui::Event::PointerMoved(pos) if self.active_stroke.is_some() => {
                    let pt = normalize(image_rect.clamp(pos));
                    let index = self.active_stroke.unwrap();
                    if let Some(stroke) = self.session.strokes.get_mut(index) {
                        let last = stroke.points.last().copied().unwrap_or(pt);
                        if (pt[0] - last[0]).hypot(pt[1] - last[1]) > 0.001 {
                            stroke.points.push(pt);
                            self.conversation.drawing_changed(Instant::now());
                            self.anchor = Some(pt);
                            self.dirty = true;
                        }
                    }
                }
                egui::Event::PointerButton {
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    ..
                } => {
                    if self.active_stroke.is_some() {
                        self.finish_stroke();
                        if !self.hold_mode {
                            self.save();
                        }
                    }
                }
                _ => {}
            }
        }
        if ctx.input(|i| i.modifiers.command && i.key_pressed(egui::Key::Z)) {
            self.finish_stroke();
            if ctx.input(|i| i.modifiers.shift) {
                if let Some(stroke) = self.redo_strokes.pop() {
                    let mut turn = Turn::new(
                        self.session.current_context.clone(),
                        Some(stroke.frame_id.clone()),
                        Instant::now(),
                    );
                    turn.stroke_ids.push(stroke.id.clone());
                    self.conversation.enqueue(turn);
                    self.session.strokes.push(stroke);
                }
            } else if let Some(index) = self
                .session
                .strokes
                .iter()
                .rposition(|s| s.frame_id == frame_id)
            {
                let removed = self.session.strokes.remove(index);
                self.conversation.forget_stroke(&removed.id);
                self.redo_strokes.push(removed);
            }
            self.conversation.drawing_changed(Instant::now());
            self.dirty = true;
            if !self.hold_mode {
                self.save();
            }
        }
    }
    pub(super) fn paint_marks(&self, p: &egui::Painter, rect: Rect, id: &str) {
        let point = |p: [f32; 2]| {
            Pos2::new(
                rect.left() + p[0] * rect.width(),
                rect.top() + p[1] * rect.height(),
            )
        };
        for stroke in self.session.strokes.iter().filter(|s| s.frame_id == id) {
            let points: Vec<_> = stroke.points.iter().copied().map(point).collect();
            if points.len() > 1 {
                p.add(egui::Shape::line(points, Pen::new(3_f32, o::RED)));
            } else if let Some(first) = points.first() {
                p.circle_filled(*first, 1.5, o::RED);
            }
        }
    }
}

// An exact monitor-sized borderless GL window can engage Windows fullscreen
// presentation. Leave a physical pixel around it, keeping original pixel scale
// and normalized drawing coordinates for the full captured image.
fn hold_layout(origin: [i32; 2], pixels: [u32; 2], scale: f32) -> (Pos2, Vec2, Rect) {
    let edge = 1. / scale;
    let full = Vec2::new(pixels[0] as f32 / scale, pixels[1] as f32 / scale);
    (
        Pos2::new(
            origin[0] as f32 / scale + edge,
            origin[1] as f32 / scale + edge,
        ),
        full - Vec2::splat(2. * edge),
        Rect::from_min_size(Pos2::new(-edge, -edge), full),
    )
}
fn surface_layout(work: Vec2, image: [u32; 2]) -> (Vec2, Vec2) {
    let available = Vec2::new(
        (work.x - 160.).clamp(100., 1000.),
        (work.y - 180.).max(100.),
    );
    let ratio = (available.x / image[0].max(1) as f32).min(available.y / image[1].max(1) as f32);
    let image_size = Vec2::new(image[0] as f32 * ratio, image[1] as f32 * ratio);
    (image_size + Vec2::new(56., 100.), image_size)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_window_stays_inside_monitor_without_rescaling_the_capture() {
        for scale in [1., 1.25, 1.5, 2.] {
            let (origin, size, image) = hold_layout([-1920, 80], [1920, 1080], scale);
            assert!((size.x * scale - 1918.).abs() < 0.001);
            assert!((size.y * scale - 1078.).abs() < 0.001);
            assert!((origin.x * scale + 1919.).abs() < 0.001);
            assert!((origin.y * scale - 81.).abs() < 0.001);
            assert_eq!(image.size(), Vec2::new(1920. / scale, 1080. / scale));
            assert!(((origin.x + image.left()) * scale + 1920.).abs() < 0.001);
        }
    }
    #[test]
    fn consecutive_holds_keep_separate_images_and_marks() {
        let mut r = crate::feedback_checks::review();
        std::fs::create_dir_all(&r.folder).unwrap();
        let ctx = egui::Context::default();
        for (id, color) in [
            ("first", [255, 255, 255, 255]),
            ("second", [0, 100, 150, 255]),
        ] {
            image::RgbaImage::from_pixel(100, 100, image::Rgba(color))
                .save(r.folder.join(format!("{id}.png")))
                .unwrap();
            r.hold_mode = true;
            r.hold_pressed = true;
            r.capturing = true;
            r.tx.send(Message::Capture(Ok(Capture {
                id: id.into(),
                image: format!("{id}.png"),
                size: [100, 100],
                ..Default::default()
            })))
            .unwrap();
            r.receive(&ctx);
            assert_eq!(r.selected.as_deref(), Some(id));
            assert!(r.active_stroke.is_none());
            assert!(r.session.strokes.iter().all(|s| s.frame_id != id));
            r.session.strokes.push(Stroke {
                id: format!("stroke-{id}"),
                frame_id: id.into(),
                points: vec![[0.2, 0.5], [0.8, 0.5]],
                started_at_ms: 100,
                completed_at_ms: 0,
                tool: "Pen".into(),
            });
            r.active_stroke = Some(r.session.strokes.len() - 1);
            r.tx.send(Message::HoldEnd).unwrap();
            r.receive(&ctx);
            assert!(!r.hold_mode && !r.drawing);
            assert_eq!(
                image::open(r.folder.join(format!("{id}.png")))
                    .unwrap()
                    .to_rgba8()
                    .get_pixel(50, 50)
                    .0,
                color
            );
            assert_ne!(
                image::open(r.folder.join(format!("annotated-{id}.png")))
                    .unwrap()
                    .to_rgba8()
                    .get_pixel(50, 50)
                    .0,
                color
            );
        }
        assert_eq!(r.session.captures.len(), 2);
        assert_eq!(r.session.strokes.len(), 2);
        std::fs::remove_dir_all(&r.folder).unwrap();
    }
    #[test]
    fn release_before_capture_finishes_saves_without_opening_an_overlay() {
        let mut r = crate::feedback_checks::review();
        std::fs::create_dir_all(&r.folder).unwrap();
        image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 255, 255, 255]))
            .save(r.folder.join("hold.png"))
            .unwrap();
        r.hold_mode = true;
        r.hold_pressed = true;
        r.capturing = true;
        r.tx.send(Message::HoldEnd).unwrap();
        r.tx.send(Message::Capture(Ok(Capture {
            id: "hold".into(),
            image: "hold.png".into(),
            size: [100, 100],
            ..Default::default()
        })))
        .unwrap();
        r.receive(&egui::Context::default());
        assert!(!r.drawing && !r.hold_mode && !r.capturing);
        assert_eq!(r.hold_anchor.as_deref(), Some("hold"));
        assert!(r.folder.join("annotated-hold.png").exists());
        std::fs::remove_dir_all(&r.folder).unwrap();
    }
    #[test]
    fn releasing_a_drawing_commits_the_stroke_and_preserves_continuing_speech() {
        let mut r = crate::feedback_checks::review();
        std::fs::create_dir_all(&r.folder).unwrap();
        image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 255, 255, 255]))
            .save(r.folder.join("hold.png"))
            .unwrap();
        r.session.captures.push(Capture {
            id: "hold".into(),
            image: "hold.png".into(),
            size: [100, 100],
            ..Default::default()
        });
        r.selected = Some("hold".into());
        r.hold_anchor = r.selected.clone();
        r.hold_mode = true;
        r.hold_pressed = true;
        r.drawing = true;
        r.live.start(100);
        r.session.strokes.push(Stroke {
            id: "red".into(),
            frame_id: "hold".into(),
            points: vec![[0.2, 0.2], [0.8, 0.8]],
            started_at_ms: 100,
            completed_at_ms: 0,
            tool: "Pen".into(),
        });
        r.active_stroke = Some(0);
        r.tx.send(Message::HoldEnd).unwrap();
        r.receive(&egui::Context::default());
        assert!(!r.drawing && r.active_stroke.is_none());
        assert!(r.session.strokes[0].completed_at_ms >= 100);
        assert_eq!(r.live.speaking, Some(100));
        assert_eq!(r.speech_anchor(200).frame_id.as_deref(), Some("hold"));
        assert!(r.folder.join("annotated-hold.png").exists());
        std::fs::remove_dir_all(&r.folder).unwrap();
    }
    #[test]
    fn editor_is_a_bounded_window_for_wide_and_portrait_screens() {
        for work in [
            Vec2::new(1920., 1040.),
            Vec2::new(1280., 720.),
            Vec2::new(800., 600.),
        ] {
            for image in [[1920, 1080], [1200, 1800]] {
                let (window, content) = surface_layout(work, image);
                assert!(window.x < work.x && window.y < work.y);
                assert!((content.x / content.y - image[0] as f32 / image[1] as f32).abs() < 0.001);
            }
        }
    }
    #[test]
    fn native_marker_undo_redo_and_save_keep_the_original() {
        let mut review = crate::feedback_checks::review();
        std::fs::create_dir_all(&review.folder).unwrap();
        let original = image::RgbaImage::from_pixel(100, 100, image::Rgba([255, 255, 255, 255]));
        original.save(review.folder.join("sample.png")).unwrap();
        review.session.captures.push(Capture {
            id: "sample".into(),
            image: "sample.png".into(),
            size: [100, 100],
            ..Default::default()
        });
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(Pos2::new(50., 50.), Vec2::splat(200.));
        let raw = egui::RawInput {
            events: vec![
                egui::Event::PointerButton {
                    pos: Pos2::new(90., 150.),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
                egui::Event::PointerMoved(Pos2::new(210., 150.)),
                egui::Event::PointerButton {
                    pos: Pos2::new(210., 150.),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: Default::default(),
                },
            ],
            ..Default::default()
        };
        let _ = ctx.run(raw, |ctx| review.handle_marks(ctx, rect, "sample"));
        assert_eq!(review.session.strokes.len(), 1);
        assert!(review.session.strokes[0].completed_at_ms > 0);
        assert_eq!(review.session.strokes[0].frame_id, "sample");
        for shift in [false, true] {
            let modifiers = egui::Modifiers {
                ctrl: true,
                command: true,
                shift,
                ..Default::default()
            };
            let raw = egui::RawInput {
                modifiers,
                events: vec![egui::Event::Key {
                    key: egui::Key::Z,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                }],
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| review.handle_marks(ctx, rect, "sample"));
            assert_eq!(review.session.strokes.len(), if shift { 1 } else { 0 });
        }
        let _ = review.saved_texture(&ctx, "sample").unwrap();
        review.save();
        assert_eq!(
            image::open(review.folder.join("sample.png"))
                .unwrap()
                .to_rgba8()
                .get_pixel(50, 50)
                .0,
            [255, 255, 255, 255]
        );
        assert_ne!(
            image::open(review.folder.join("annotated-sample.png"))
                .unwrap()
                .to_rgba8()
                .get_pixel(50, 50)
                .0,
            [255, 255, 255, 255]
        );
        let stored: Session =
            serde_json::from_slice(&std::fs::read(review.folder.join("session.json")).unwrap())
                .unwrap();
        assert_eq!(stored.strokes.len(), 1);
    }
}
