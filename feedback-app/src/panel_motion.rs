//! Small critically damped springs. No timer or repaint while settled.
use eframe::egui::{Pos2, Rect, Vec2};

#[derive(Clone, Copy, Default)]
struct Spring {
    value: f32,
    velocity: f32,
}
impl Spring {
    fn step(&mut self, target: f32, dt: f32, immediate: bool, tolerance: f32) -> bool {
        if immediate || dt > 0.4 {
            self.value = target;
            self.velocity = 0.;
            return false;
        }
        let offset = self.value - target;
        let j = self.velocity + 30. * offset;
        let decay = (-30. * dt).exp();
        self.value = target + (offset + j * dt) * decay;
        self.velocity = (self.velocity - 30. * j * dt) * decay;
        let moving =
            (self.value - target).abs() > tolerance || self.velocity.abs() > tolerance * 30.;
        if !moving {
            self.value = target;
            self.velocity = 0.;
        }
        moving
    }
}

#[derive(Default)]
pub struct PanelMotion {
    rect: Option<[Spring; 4]>,
    opacity: Spring,
    last: Option<f64>,
    reserve: Option<Rect>,
    target: Option<Rect>,
    open: bool,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub rect: Rect,
    pub reserve: Rect,
    pub opacity: f32,
    pub moving: bool,
}

impl PanelMotion {
    pub fn sample(&mut self, time: f64, target: Option<Rect>, reduced: bool) -> Option<Frame> {
        let mut dt = self
            .last
            .map_or(1. / 60., |last| (time - last).max(0.) as f32);
        self.last = Some(time);
        let opening = target.is_some();
        if opening != self.open || (opening && target != self.target) {
            dt = dt.min(1. / 60.);
        }
        self.open = opening;
        if let Some(r) = target {
            if self.rect.is_none() {
                self.rect = Some(
                    [r.left(), r.top(), r.width(), r.height()].map(|value| Spring {
                        value,
                        velocity: 0.,
                    }),
                );
                // A newly opened panel always enters, even after a long idle period.
                self.last = Some(time);
            }
            if self.target != target {
                self.reserve = Some(self.reserve.map_or(r, |old| old.union(r)));
            }
            self.target = target;
        }
        let rect = self.rect.as_mut()?;
        let desired = self.target?;
        let mut moving = false;
        for (spring, goal) in rect.iter_mut().zip([
            desired.left(),
            desired.top(),
            desired.width(),
            desired.height(),
        ]) {
            moving |= spring.step(goal, dt, reduced, 0.03);
        }
        // Long idle intervals should not skip a fresh entrance animation.
        let alpha_dt = if opening && self.opacity.value == 0. {
            dt.min(1. / 60.)
        } else {
            dt
        };
        moving |= self
            .opacity
            .step(if opening { 1. } else { 0. }, alpha_dt, reduced, 0.002);
        let r = Rect::from_min_size(
            Pos2::new(rect[0].value, rect[1].value),
            Vec2::new(rect[2].value, rect[3].value),
        );
        if !moving {
            self.reserve = Some(r);
        }
        if !opening && !moving {
            self.rect = None;
            self.target = None;
            self.reserve = None;
            return None;
        }
        Some(Frame {
            rect: r,
            reserve: self.reserve.unwrap_or(r),
            opacity: self.opacity.value.clamp(0., 1.),
            moving,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversal_is_continuous_and_settles_without_a_perpetual_frame_loop() {
        let r = Rect::from_min_size(Pos2::new(200., 100.), Vec2::new(700., 500.));
        let mut m = PanelMotion::default();
        let first = m.sample(10., Some(r), false).unwrap();
        assert!(first.opacity > 0. && first.opacity < 0.2);
        let halfway = m.sample(10.08, Some(r), false).unwrap();
        let close = m.sample(10.08, None, false).unwrap();
        assert!((close.opacity - halfway.opacity).abs() < 0.001);
        let reopen = m.sample(10.1, Some(r), false).unwrap();
        assert!(reopen.opacity > 0. && reopen.opacity < 1.);
        assert!(!m.sample(11., Some(r), false).unwrap().moving);
        m.sample(11.01, None, false);
        assert!(m.sample(12., None, false).is_none());
    }
    #[test]
    fn resize_reserves_both_ends_and_reduced_motion_is_immediate() {
        let small = Rect::from_min_size(Pos2::new(500., 200.), Vec2::new(330., 400.));
        let big = Rect::from_min_size(Pos2::new(100., 100.), Vec2::new(730., 500.));
        let mut m = PanelMotion::default();
        m.sample(0., Some(small), true);
        let resized = m.sample(0.016, Some(big), false).unwrap();
        assert!(resized.rect.width() > small.width() && resized.rect.width() < big.width());
        assert!(resized.reserve.contains_rect(big) && resized.reserve.contains_rect(small));
        let reduced = m.sample(0.032, Some(big), true).unwrap();
        assert_eq!(reduced.rect, big);
        assert_eq!(reduced.opacity, 1.);
        assert!(!reduced.moving);
        assert!(m.sample(0.04, None, true).is_none());
    }
}
