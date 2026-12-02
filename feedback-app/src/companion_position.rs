//! Keep the instrument's screen anchor independent of its popup and animation.
use eframe::egui::{Pos2, Rect, Vec2};
#[derive(Clone, Copy, Debug)]
pub struct Placement {
    pub window: Rect,
    pub strip: Rect,
    pub panel: Option<Rect>,
    pub anchor: Pos2,
    pub receipt_left: bool,
}
#[derive(Clone, Copy)]
pub struct Drag {
    pub pointer: Pos2,
    pub anchor: Pos2,
}
impl Drag {
    pub fn at(self, pointer: Pos2) -> Pos2 {
        self.anchor + (pointer - self.pointer)
    }
}
/// Reserve both pane sizes once. Animation and the receipt move inside this
/// stable backing surface; neither opening nor closing resizes its HWND.
pub fn stable_layout(
    work: Rect,
    saved: Option<[f32; 2]>,
    expanded: bool,
    panel_height: f32,
) -> Placement {
    let compact = layout(work, saved, true, false, panel_height);
    let large = layout(work, saved, true, true, panel_height);
    let mut target = if expanded { large } else { compact };
    let envelope = compact.window.union(large.window);
    let shift = target.window.min - envelope.min;
    target.strip = target.strip.translate(shift);
    target.panel = target.panel.map(|p| p.translate(shift));
    target.window = envelope;
    target
}
pub fn layout(
    work: Rect,
    saved: Option<[f32; 2]>,
    open: bool,
    expanded: bool,
    panel_height: f32,
) -> Placement {
    let desired = saved
        .filter(|p| p.iter().all(|n| n.is_finite()))
        .map(|p| Pos2::new(p[0], p[1]))
        .unwrap_or(Pos2::new(work.right() - 30., work.bottom() - 24.));
    let anchor = Pos2::new(
        desired.x.clamp(
            work.left() + crate::object_ui::STRIP.x + 30.,
            work.right() - 30.,
        ),
        desired.y.clamp(work.top() + 72., work.bottom() - 24.),
    );
    let strip = Rect::from_min_size(anchor - crate::object_ui::STRIP, crate::object_ui::STRIP);
    let receipt_left = strip.left() - work.left() >= 76.;
    let mut window = Rect::from_min_size(
        strip.min - Vec2::new(if receipt_left { 64. } else { 18. }, 28.),
        Vec2::new(crate::object_ui::STRIP.x + 82., 84.),
    );
    let panel = if open {
        let width = if expanded {
            (work.width() - 90.).min(964.)
        } else {
            330_f32.min(work.width() - 36.)
        };
        let wanted = if expanded {
            (work.height() - 54.).min(740.) - 98.
        } else {
            panel_height
        };
        let above = (strip.top() - work.top() - 31.).max(0.);
        let below = (work.bottom() - strip.bottom() - 31.).max(0.);
        let goes_above = above >= wanted || above >= below;
        let height = wanted.min(if goes_above { above } else { below }).max(60.);
        let left = (anchor.x - width).clamp(work.left() + 18., work.right() - width - 18.);
        let top = if goes_above {
            strip.top() - 13. - height
        } else {
            strip.bottom() + 13.
        };
        let panel = Rect::from_min_size(Pos2::new(left, top), Vec2::new(width, height));
        window = window.union(panel.expand2(Vec2::new(18., 14.)));
        Some(panel)
    } else {
        None
    };
    Placement {
        window,
        strip: strip.translate(-window.min.to_vec2()),
        panel: panel.map(|r| r.translate(-window.min.to_vec2())),
        anchor,
        receipt_left,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn panel_resize_never_moves_the_backing_surface_or_receipt_corridor() {
        let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1040.));
        for anchor in [[240., 120.], [800., 480.], [1850., 990.]] {
            let a = stable_layout(work, Some(anchor), false, 560.);
            let b = stable_layout(work, Some(anchor), true, 560.);
            assert_eq!(a.window, b.window);
            assert_eq!(a.strip, b.strip);
            assert_eq!(a.receipt_left, b.receipt_left);
            assert!(a
                .window
                .contains_rect(a.panel.unwrap().translate(a.window.min.to_vec2())));
            assert!(b
                .window
                .contains_rect(b.panel.unwrap().translate(b.window.min.to_vec2())));
        }
    }
    #[test]
    fn opening_briefs_preserves_the_dragged_strip_anchor() {
        let work = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920., 1040.));
        for anchor in [[240., 120.], [800., 480.], [1850., 990.]] {
            let closed = layout(work, Some(anchor), false, false, 271.);
            for expanded in [false, true] {
                let open = layout(work, Some(anchor), true, expanded, 271.);
                assert_eq!(
                    open.strip.translate(open.window.min.to_vec2()),
                    closed.strip.translate(closed.window.min.to_vec2())
                );
                let panel = open.panel.unwrap().translate(open.window.min.to_vec2());
                assert!(work.contains_rect(panel));
                assert!(!panel.intersects(open.strip.translate(open.window.min.to_vec2())));
            }
        }
    }
    #[test]
    fn offscreen_saved_positions_are_recovered() {
        let work = Rect::from_min_size(Pos2::new(-1920., 0.), Vec2::new(1920., 1040.));
        let p = layout(work, Some([9999., -9999.]), true, false, 343.);
        assert!(work.contains_rect(p.strip.translate(p.window.min.to_vec2())));
        assert!(work.contains_rect(p.panel.unwrap().translate(p.window.min.to_vec2())));
    }
    #[test]
    fn drag_uses_screen_coordinates_without_window_move_feedback() {
        let drag = Drag {
            pointer: Pos2::new(500., 600.),
            anchor: Pos2::new(550., 625.),
        };
        assert_eq!(drag.at(Pos2::new(620., 640.)), Pos2::new(670., 665.));
        assert_eq!(
            drag.at(Pos2::new(620., 640.)),
            drag.at(Pos2::new(620., 640.))
        );
    }
}
