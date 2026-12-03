//! Object's measured visual vocabulary, shared by the strip and screenshot editor.
use eframe::egui::{self, Color32 as C, FontFamily, FontId, Pos2, Rect, Response, Stroke, Vec2};
pub const INK: C = C::from_rgb(35, 36, 38);
pub const MUTED: C = C::from_rgb(111, 113, 117);
pub const LINE: C = C::from_rgb(205, 206, 209);
pub const PANEL: C = C::from_rgb(237, 238, 240);
pub const PAPER: C = C::from_rgb(250, 250, 249);
pub const ORANGE: C = C::from_rgb(247, 117, 24);
pub const RED: C = C::from_rgb(213, 65, 57);
pub const STRIP: Vec2 = Vec2::new(226., 44.);
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("Archivo".into()))
}
pub fn body(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "IBM Plex Sans".into(),
        egui::FontData::from_static(include_bytes!("../assets/IBMPlexSans-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "Archivo".into(),
        egui::FontData::from_static(include_bytes!("../assets/Archivo.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "IBM Plex Sans".into());
    fonts.families.insert(
        FontFamily::Name("Archivo".into()),
        vec!["Archivo".into(), "IBM Plex Sans".into()],
    );
    ctx.set_fonts(fonts);
}
pub fn mix(a: C, b: C, t: f32) -> C {
    let t = t.clamp(0., 1.);
    C::from_rgba_unmultiplied(
        (a.r() as f32 * (1. - t) + b.r() as f32 * t) as u8,
        (a.g() as f32 * (1. - t) + b.g() as f32 * t) as u8,
        (a.b() as f32 * (1. - t) + b.b() as f32 * t) as u8,
        (a.a() as f32 * (1. - t) + b.a() as f32 * t) as u8,
    )
}
pub fn shadow(p: &egui::Painter, r: Rect, radius: u8) {
    p.add(
        egui::epaint::Shadow {
            offset: [0, 6],
            blur: 18,
            spread: 0,
            color: C::from_black_alpha(36),
        }
        .as_shape(r, radius),
    );
}
pub fn surface(p: &egui::Painter, r: Rect, radius: f32, top: C, bottom: C) {
    // Rounded scanlines keep the material inside the real silhouette, including alpha corners.
    let rows = (r.height() * 2.).ceil() as usize;
    for i in 0..rows {
        let y = r.top() + i as f32 / rows as f32 * r.height();
        let y2 = r.top() + (i + 1) as f32 / rows as f32 * r.height();
        let edge = (y - r.top()).min(r.bottom() - y2);
        let inset = if edge < radius {
            radius - (radius * radius - (radius - edge).powi(2)).max(0.).sqrt()
        } else {
            0.
        };
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(r.left() + inset, y),
                Pos2::new(r.right() - inset, y2),
            ),
            0.,
            mix(top, bottom, i as f32 / rows as f32),
        );
    }
}
pub fn metal(p: &egui::Painter, r: Rect, radius: f32) {
    shadow(p, r, radius as u8);
    surface(
        p,
        r,
        radius,
        C::from_rgb(251, 251, 252),
        C::from_rgb(226, 227, 230),
    );
    p.rect_stroke(
        r,
        radius,
        Stroke::new(1_f32, C::from_rgb(184, 186, 191)),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [
            r.left_top() + Vec2::new(radius, 1.5),
            r.right_top() + Vec2::new(-radius, 1.5),
        ],
        Stroke::new(1_f32, C::from_white_alpha(225)),
    );
}
#[derive(Clone, Copy)]
#[allow(dead_code)] // Complete shared UI icon set.
pub enum Icon {
    Mic,
    MicOff,
    Folder,
    FolderOpen,
    Stop,
    Plus,
    Expand,
    Collapse,
    Close,
    Check,
    Question,
    Chevron,
    Arrow,
    Marker,
}
pub fn icon(p: &egui::Painter, rect: Rect, kind: Icon, color: C) {
    let s = rect.width().min(rect.height()) / 24.;
    let o = rect.center() - Vec2::splat(12. * s);
    let pt = |x: f32, y: f32| o + Vec2::new(x * s, y * s);
    let pen = Stroke::new(1.5 * s, color);
    let line = |pts: &[[f32; 2]]| {
        p.add(egui::Shape::line(
            pts.iter().map(|a| pt(a[0], a[1])).collect(),
            pen,
        ));
    };
    match kind {
        Icon::Mic | Icon::MicOff => {
            p.rect_stroke(
                Rect::from_min_max(pt(9., 2.), pt(15., 14.)),
                3. * s,
                pen,
                egui::StrokeKind::Middle,
            );
            line(&[
                [5., 10.],
                [5., 12.],
                [5.5, 15.],
                [7.3, 17.],
                [9.8, 18.],
                [14.2, 18.],
                [16.7, 17.],
                [18.5, 15.],
                [19., 12.],
                [19., 10.],
            ]);
            line(&[[12., 18.], [12., 22.]]);
            line(&[[8., 22.], [16., 22.]]);
            if matches!(kind, Icon::MicOff) {
                p.line_segment(
                    [pt(2., 2.), pt(22., 22.)],
                    Stroke::new(3.5 * s, C::from_rgb(67, 68, 71)),
                );
                p.line_segment([pt(2., 2.), pt(22., 22.)], pen);
            }
        }
        Icon::Folder | Icon::FolderOpen => {
            line(&[
                [20., 20.],
                [4., 20.],
                [2., 18.],
                [2., 5.],
                [4., 3.],
                [9., 3.],
                [11., 6.],
                [20., 6.],
                [22., 8.],
                [22., 18.],
                [20., 20.],
            ]);
            if matches!(kind, Icon::FolderOpen) {
                p.rect_filled(Rect::from_min_max(pt(4., 11.), pt(22., 18.)), 0., PANEL);
                line(&[[3., 20.], [6., 11.], [23., 11.], [20., 20.], [3., 20.]]);
            }
        }
        Icon::Stop => {
            p.rect_filled(Rect::from_min_max(pt(5., 5.), pt(19., 19.)), 2. * s, color);
        }
        Icon::Plus => {
            line(&[[4., 12.], [20., 12.]]);
            line(&[[12., 4.], [12., 20.]]);
        }
        Icon::Expand => {
            line(&[[8., 3.], [3., 3.], [3., 8.]]);
            line(&[[16., 3.], [21., 3.], [21., 8.]]);
            line(&[[3., 16.], [3., 21.], [8., 21.]]);
            line(&[[21., 16.], [21., 21.], [16., 21.]]);
            line(&[[3., 3.], [9., 9.]]);
            line(&[[21., 21.], [15., 15.]]);
        }
        Icon::Collapse => {
            line(&[[3., 9.], [9., 9.], [9., 3.]]);
            line(&[[21., 15.], [15., 15.], [15., 21.]]);
            line(&[[9., 9.], [3., 3.]]);
            line(&[[15., 15.], [21., 21.]]);
        }
        Icon::Close => {
            line(&[[6., 6.], [18., 18.]]);
            line(&[[18., 6.], [6., 18.]]);
        }
        Icon::Check => line(&[[5., 12.], [9., 16.], [19., 6.]]),
        Icon::Question => {
            p.circle_stroke(pt(12., 11.), 9. * s, pen);
            line(&[
                [8.8, 8.],
                [9.5, 6.5],
                [11.5, 6.],
                [13.8, 7.],
                [14.4, 9.],
                [13., 11.],
                [12., 11.8],
                [12., 13.],
            ]);
            p.circle_filled(pt(12., 16.), 0.8 * s, color);
        }
        Icon::Chevron => line(&[[9., 6.], [15., 12.], [9., 18.]]),
        Icon::Arrow => {
            line(&[[7., 17.], [17., 7.]]);
            line(&[[7., 7.], [17., 7.], [17., 17.]]);
        }
        Icon::Marker => {
            p.add(egui::Shape::convex_polygon(
                vec![pt(4., 17.), pt(7., 20.), pt(19., 8.), pt(16., 5.)],
                C::from_rgb(255, 235, 227),
                pen,
            ));
            line(&[[4., 17.], [3., 22.], [7., 20.]]);
            line(&[[14., 7.], [17., 10.]]);
            line(&[[3., 22.], [1., 23.]]);
        }
    }
}
pub fn control(ui: &mut egui::Ui, rect: Rect, id: &str, label: &str) -> Response {
    let response = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let h = ui.ctx().animate_bool_with_time(
        response.id.with("control-hover"),
        response.hovered(),
        0.10,
    );
    let d = ui.ctx().animate_bool_with_time(
        response.id.with("control-press"),
        response.is_pointer_button_down_on(),
        0.06,
    );
    if h > 0.001 || d > 0.001 {
        ui.painter().rect_filled(
            rect.shrink(1.),
            4.,
            C::from_black_alpha((h * 9. + d * 11.) as u8),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.),
            4.,
            Stroke::new(1.5_f32, C::from_rgb(191, 73, 45)),
            egui::StrokeKind::Outside,
        );
    }
    response.on_hover_ui(|ui| {
        ui.label(label);
        ui.ctx().data_mut(|data| {
            let id = egui::Id::new("object-tooltip-regions");
            let mut rects = data.get_temp::<Vec<Rect>>(id).unwrap_or_default();
            rects.push(ui.min_rect().expand(8.));
            data.insert_temp(id, rects);
        });
    })
}
fn microphone_visual(paused: bool) -> (Icon, C) {
    if paused {
        (Icon::MicOff, C::from_rgb(220, 65, 55))
    } else {
        (Icon::Mic, C::from_rgb(64, 174, 87))
    }
}
pub fn microphone_named(ui: &mut egui::Ui, r: Rect, paused: bool, label: &str) -> Response {
    let (mic_icon, led) = microphone_visual(paused);
    let response = control(ui, r, "object-mic", label);
    let pressed = response.is_pointer_button_down_on()
        || response.has_focus()
            && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter));
    let hover = response.hovered();
    let h = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), hover, 0.10);
    let d = ui
        .ctx()
        .animate_bool_with_time(response.id.with("press"), pressed, 0.06);
    let center = r.center() + Vec2::new(0., d * 0.8 - h * 0.3);
    let radius = 16. - d * 0.5;
    let rim = if hover {
        C::from_rgb(222, 223, 226)
    } else {
        C::from_rgb(163, 165, 171)
    };
    ui.painter().circle_filled(
        center + Vec2::new(0., 1.5),
        radius,
        C::from_black_alpha(if pressed { 25 } else { 60 }),
    );
    ui.painter().circle_filled(center, radius, rim);
    ui.painter()
        .circle_filled(center, radius - 2.2, C::from_rgb(37, 38, 41));
    let top = if paused {
        C::from_rgb(72, 73, 77)
    } else {
        C::from_rgb(80, 82, 86)
    };
    let top = if pressed {
        mix(top, C::BLACK, 0.26)
    } else if hover {
        mix(top, C::from_rgb(199, 201, 207), 0.22)
    } else {
        top
    };
    for i in (0..24).rev() {
        let t = i as f32 / 24.;
        ui.painter().circle_filled(
            center + Vec2::new(-0.4, -0.5),
            (radius - 4.) * t,
            mix(top, C::from_rgb(40, 41, 45), t * 0.36),
        );
    }
    icon(
        ui.painter(),
        Rect::from_center_size(center, Vec2::splat(15.)),
        mic_icon,
        if paused {
            C::from_rgb(247, 247, 248)
        } else {
            C::from_rgb(247, 247, 248)
        },
    );
    ui.painter().line_segment(
        [center + Vec2::new(0., -12.), center + Vec2::new(0., -9.)],
        Stroke::new(2_f32, led),
    );
    response
}
pub fn folder(ui: &mut egui::Ui, r: Rect, open: bool, filing: bool) -> Response {
    icon_segment(
        ui,
        r,
        "object-folder",
        "Open collected feedback",
        if open || filing {
            Icon::FolderOpen
        } else {
            Icon::Folder
        },
        open,
        true,
    )
}

/// Folder and session controls are equal hardware segments of the same strip.
pub fn icon_segment(
    ui: &mut egui::Ui,
    r: Rect,
    id: &str,
    label: &str,
    glyph: Icon,
    selected: bool,
    enabled: bool,
) -> Response {
    let response = control(ui, r, id, label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label));
    let press = enabled
        && (response.is_pointer_button_down_on()
            || response.has_focus()
                && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter)));
    let h = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        0.10,
    );
    let d = ui
        .ctx()
        .animate_bool_with_time(response.id.with("press"), press, 0.06);
    let (a, b) = if press {
        (C::from_rgb(204, 206, 210), C::from_rgb(227, 228, 231))
    } else if selected {
        (C::from_rgb(219, 221, 225), C::from_rgb(236, 237, 239))
    } else if enabled && response.hovered() {
        (C::from_rgb(255, 255, 255), C::from_rgb(232, 233, 236))
    } else {
        (C::TRANSPARENT, C::TRANSPARENT)
    };
    if a != C::TRANSPARENT || h > 0.001 {
        let a = if a == C::TRANSPARENT { PANEL } else { a };
        let b = if b == C::TRANSPARENT { PANEL } else { b };
        surface(
            ui.painter(),
            r,
            4.,
            mix(PANEL, a, h.max(d).max(if selected { 1. } else { 0. })),
            mix(PANEL, b, h.max(d).max(if selected { 1. } else { 0. })),
        );
    }
    ui.painter().line_segment(
        [r.left_top(), r.left_bottom()],
        Stroke::new(1_f32, C::from_rgb(198, 200, 204)),
    );
    if press || selected {
        ui.painter().line_segment(
            [
                r.left_top() + Vec2::new(1., 2.),
                r.right_top() + Vec2::new(-4., 2.),
            ],
            Stroke::new(1_f32, C::from_black_alpha(30)),
        );
    }
    let delta = if press {
        1.
    } else if enabled && response.hovered() {
        -1.
    } else {
        0.
    };
    icon(
        ui.painter(),
        Rect::from_center_size(r.center() + Vec2::new(0., delta), Vec2::splat(19.)),
        glyph,
        if enabled {
            C::from_rgb(53, 55, 59)
        } else {
            mix(C::from_rgb(53, 55, 59), PANEL, 0.35)
        },
    );
    response
}
pub fn timestamp(at: u64, start: u64) -> String {
    let s = at.saturating_sub(start) / 1000;
    format!("{:02}:{:02}", s / 60, s % 60)
}
#[allow(dead_code)]
pub fn wrap(p: &egui::Painter, pos: Pos2, text: &str, font: FontId, color: C, width: f32) -> f32 {
    let galley = p.layout(text.to_owned(), font, color, width);
    let height = galley.size().y;
    p.galley(pos, galley, color);
    height
}

#[cfg(test)]
mod state_tests {
    use super::*;
    #[test]
    fn mic_on_is_uncrossed_green_and_off_is_crossed_red() {
        let (icon, led) = microphone_visual(false);
        assert!(matches!(icon, Icon::Mic));
        assert_eq!(led, C::from_rgb(64, 174, 87));
        let (icon, led) = microphone_visual(true);
        assert!(matches!(icon, Icon::MicOff));
        assert_eq!(led, C::from_rgb(220, 65, 55));
    }
}

/// Shared quiet, tactile controls. Repaints stop when the interaction settles.
pub fn button(ui: &mut egui::Ui, text: &str, enabled: bool, primary: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), body(13.), INK);
    let (r, response) = ui.allocate_exact_size(
        Vec2::new(galley.size().x + 28., 32.),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, text));
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && response.hovered(),
        0.10,
    );
    let down = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        enabled
            && (response.is_pointer_button_down_on()
                || response.has_focus()
                    && ui.input(|i| i.key_down(egui::Key::Space) || i.key_down(egui::Key::Enter))),
        0.06,
    );
    let (top, bottom) = if primary {
        (
            mix(INK, C::from_gray(76), hover),
            mix(C::from_gray(45), C::from_gray(65), hover),
        )
    } else {
        (
            mix(C::from_gray(249), C::WHITE, hover),
            mix(C::from_gray(235), C::from_gray(245), hover),
        )
    };
    surface(
        ui.painter(),
        r,
        6.,
        mix(
            top,
            C::from_gray(if primary { 28 } else { 214 }),
            down * 0.55,
        ),
        bottom,
    );
    ui.painter().rect_stroke(
        r,
        6.,
        Stroke::new(1_f32, if primary { INK } else { LINE }),
        egui::StrokeKind::Inside,
    );
    if down < 0.5 {
        ui.painter().line_segment(
            [
                r.left_top() + Vec2::new(6., 1.),
                r.right_top() + Vec2::new(-6., 1.),
            ],
            Stroke::new(1_f32, C::from_white_alpha(if primary { 22 } else { 220 })),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            r.expand(2.),
            8.,
            Stroke::new(1.5_f32, ORANGE),
            egui::StrokeKind::Outside,
        );
    }
    let color = if primary { C::WHITE } else { INK };
    ui.painter().text(
        r.center() + Vec2::new(0., down * 0.8),
        egui::Align2::CENTER_CENTER,
        text,
        body(13.),
        if enabled {
            color
        } else {
            mix(color, bottom, 0.55)
        },
    );
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}
pub fn tab(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let galley = ui.painter().layout_no_wrap(text.into(), body(13.), INK);
    let (r, response) =
        ui.allocate_exact_size(Vec2::new(galley.size().x + 22., 32.), egui::Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, text)
    });
    let h = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.10);
    ui.painter().rect_filled(
        r.shrink2(Vec2::new(1., 3.)),
        4.,
        mix(C::TRANSPARENT, C::from_black_alpha(10), h),
    );
    ui.painter().text(
        r.center(),
        egui::Align2::CENTER_CENTER,
        text,
        body(13.),
        if selected { INK } else { MUTED },
    );
    if selected {
        ui.painter().line_segment(
            [
                r.left_bottom() + Vec2::new(9., -1.),
                r.right_bottom() + Vec2::new(-9., -1.),
            ],
            Stroke::new(2_f32, INK),
        );
    }
    if response.has_focus() {
        ui.painter()
            .rect_stroke(r, 4., Stroke::new(1_f32, ORANGE), egui::StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub fn nav(ui: &mut egui::Ui, text: &str, selected: bool) -> Response {
    let g = ui.painter().layout(
        text.into(),
        body(13.),
        INK,
        (ui.available_width() - 30.).max(60.),
    );
    let (r, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), (g.size().y + 16.).max(36.)),
        egui::Sense::click(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, text)
    });
    let h = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), 0.10);
    if selected || h > 0.001 {
        ui.painter().rect_filled(
            r,
            5.,
            mix(
                C::from_gray(239),
                C::from_gray(226),
                if selected { 1. } else { h * 0.7 },
            ),
        );
    }
    if selected {
        ui.painter().rect_filled(
            Rect::from_center_size(Pos2::new(r.left() + 8., r.center().y), Vec2::new(2., 13.)),
            1.,
            ORANGE,
        );
    }
    ui.painter().galley(
        Pos2::new(r.left() + 19., r.center().y - g.size().y / 2.),
        g,
        INK,
    );
    if response.has_focus() {
        ui.painter()
            .rect_stroke(r, 5., Stroke::new(1_f32, ORANGE), egui::StrokeKind::Inside);
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub fn brand(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(88., 28.), egui::Sense::hover());
    for (i, h) in [9., 19., 25., 13.].iter().enumerate() {
        ui.painter().rect_filled(
            Rect::from_center_size(
                Pos2::new(r.left() + 3. + i as f32 * 4., r.center().y),
                Vec2::new(2., *h),
            ),
            1.,
            ORANGE,
        );
    }
    ui.painter().text(
        Pos2::new(r.left() + 24., r.center().y),
        egui::Align2::LEFT_CENTER,
        "Pulse",
        display(18.),
        INK,
    );
}
pub fn enter(ui: &mut egui::Ui, key: impl std::hash::Hash, reduced: bool) {
    let a = if reduced {
        1.
    } else {
        ui.ctx()
            .animate_bool_with_time(egui::Id::new(key), true, 0.16)
    };
    ui.set_opacity(a);
}
