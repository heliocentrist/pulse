//! Sparse keyframes: probes are temporary memory, only selected frames reach disk.
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
const SPEECH_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Probe {
    pub at_ms: u64,
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub window_id: i64,
    pub colors: Vec<[u8; 3]>,
    #[serde(default)]
    pub grid: [u32; 2],
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Hint {
    pub at_ms: u64,
    pub window_id: i64,
    pub kind: String,
    #[serde(default)]
    pub rect: Option<[i32; 4]>,
}
impl Hint {
    pub fn urgent(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "menu_open" | "window_open" | "dom_overlay"
        )
    }
    fn applies(&self, probe: &Probe) -> bool {
        probe.at_ms >= self.at_ms
            && probe.at_ms - self.at_ms < 1500
            && (self.window_id == 0 || self.window_id == probe.window_id)
    }
}
#[derive(Default, Debug)]
pub struct Change {
    pub fraction: f32,
    pub regional: bool,
    pub changed_cells: usize,
}
pub fn changes(a: &Probe, b: &Probe) -> Change {
    if a.origin != b.origin
        || a.size != b.size
        || a.colors.len() != b.colors.len()
        || a.grid != b.grid
    {
        return Change {
            fraction: 1.,
            regional: true,
            changed_cells: b.colors.len(),
        };
    }
    let changed: Vec<bool> = a
        .colors
        .iter()
        .zip(&b.colors)
        .map(|(x, y)| {
            x.iter()
                .zip(y)
                .map(|(x, y)| (*x as i32 - *y as i32).unsigned_abs())
                .sum::<u32>()
                > 60
        })
        .collect();
    let count = changed.iter().filter(|v| **v).count();
    let [w, h] = b.grid;
    let mut regional = false;
    if w > 0 && h > 0 && (w * h) as usize == changed.len() {
        // Overlapping tiles catch small menus even across tile boundaries. A single
        // blinking caret or a few scattered text pixels cannot qualify on its own.
        for y in (0..h.saturating_sub(5)).step_by(3) {
            for x in (0..w.saturating_sub(7)).step_by(4) {
                let n = (y..y + 6)
                    .flat_map(|yy| (x..x + 8).map(move |xx| (yy * w + xx) as usize))
                    .filter(|i| changed[*i])
                    .count();
                if n >= 6 {
                    regional = true;
                    break;
                }
            }
            if regional {
                break;
            }
        }
    }
    Change {
        fraction: count as f32 / changed.len().max(1) as f32,
        regional,
        changed_cells: count,
    }
}
pub fn difference(a: &Probe, b: &Probe) -> f32 {
    changes(a, b).fraction
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Policy {
    pub baseline: Option<Probe>,
    pub candidate: Option<Probe>,
    pub saved_at: Vec<u64>,
    pub frame_id: Option<String>,
}
impl Policy {
    // Ordinary captures are bounded; meaningful transient overlays have a separate budget.
    #[cfg(test)]
    pub fn consider(&mut self, probe: &Probe, trigger: &str) -> Option<&'static str> {
        self.consider_with_hint(probe, trigger, None)
    }
    pub fn consider_with_hint(
        &mut self,
        probe: &Probe,
        trigger: &str,
        hint: Option<&Hint>,
    ) -> Option<&'static str> {
        if !matches!(trigger, "speech_start" | "resume" | "during" | "speech_end") {
            self.candidate = None;
            return None;
        }
        self.saved_at
            .retain(|t| probe.at_ms.saturating_sub(*t) < 60_000);
        let hint = hint.filter(|h| h.applies(probe));
        let urgent = hint.is_some_and(Hint::urgent)
            || self
                .baseline
                .as_ref()
                .is_some_and(|b| b.window_id != probe.window_id);
        if self.saved_at.len() >= if urgent { 24 } else { 12 }
            || self
                .saved_at
                .last()
                .map(|t| probe.at_ms.saturating_sub(*t) < if urgent { 350 } else { 1_500 })
                .unwrap_or(false)
        {
            return None;
        }
        let reason = if let Some(base) = &self.baseline {
            let change = changes(base, probe);
            let delta = change.fraction;
            let switched = base.window_id != probe.window_id
                || base.origin != probe.origin
                || base.size != probe.size;
            if urgent && (switched || change.changed_cells >= 2) {
                // Events are hints, not proof: unchanged pixels never save twice.
                Some(if urgent {
                    "accessibility_overlay"
                } else {
                    "accessibility_change"
                })
            } else if trigger == "speech_start"
                && (switched
                    || change.regional
                    || delta >= 0.04
                    || probe.at_ms.saturating_sub(base.at_ms) >= 20_000)
            {
                Some("speech_start")
            } else if switched
                || delta >= 0.18
                || change.regional
                || (hint.is_some_and(|h| h.kind == "value") && change.changed_cells >= 2)
            {
                let settled = self
                    .candidate
                    .as_ref()
                    .map(|c| {
                        c.window_id == probe.window_id
                            && probe.at_ms.saturating_sub(c.at_ms) >= 250
                            && difference(c, probe) < 0.05
                            && !changes(c, probe).regional
                    })
                    .unwrap_or(false);
                if settled {
                    Some(if switched {
                        "window_change"
                    } else {
                        if hint.is_some() {
                            "accessibility_change"
                        } else if change.regional && delta < 0.18 {
                            "regional_change"
                        } else {
                            "visual_change"
                        }
                    })
                } else {
                    self.candidate = Some(probe.clone());
                    None
                }
            } else {
                self.candidate = None;
                None
            }
        } else {
            Some("speech_start")
        };
        reason
    }
    pub fn retained(&mut self, probe: Probe, frame_id: String) {
        self.saved_at.push(probe.at_ms);
        self.baseline = Some(probe);
        self.frame_id = Some(frame_id);
        self.candidate = None;
    }
}

pub struct Live {
    pub policy: Policy,
    pub speaking: Option<u64>,
    pub tail: Option<u64>,
    pub trigger: Option<String>,
    pub in_flight: Option<u64>,
    pub next: Instant,
    pub hint: Option<Hint>,
    last_end_ms: u64,
    grace: Option<(u64, Instant)>,
}
impl Default for Live {
    fn default() -> Self {
        Self {
            policy: Policy::default(),
            speaking: None,
            tail: None,
            trigger: None,
            in_flight: None,
            next: Instant::now(),
            hint: None,
            last_end_ms: 0,
            grace: None,
        }
    }
}
impl Live {
    pub fn start(&mut self, at_ms: u64) {
        let was_active = self.context().is_some();
        self.speaking = Some(at_ms);
        self.tail = None;
        self.grace = None;
        self.trigger = Some(
            if !was_active
                || self.last_end_ms == 0
                || at_ms.saturating_sub(self.last_end_ms) >= 2_500
            {
                "speech_start"
            } else {
                "resume"
            }
            .into(),
        );
        self.next = Instant::now();
    }
    pub fn end(&mut self, at_ms: u64) {
        if let Some(start) = self.speaking.take() {
            self.tail = Some(start);
            self.grace = Some((start, Instant::now() + SPEECH_GRACE));
            self.trigger = Some("speech_end".into());
            self.next = Instant::now();
        }
        self.last_end_ms = at_ms;
    }
    pub fn ready(&self) -> bool {
        self.ready_at(Instant::now())
    }
    fn ready_at(&self, at: Instant) -> bool {
        self.context_at(at).is_some() && self.in_flight.is_none() && self.next <= at
    }
    pub fn context(&self) -> Option<u64> {
        self.context_at(Instant::now())
    }
    fn context_at(&self, at: Instant) -> Option<u64> {
        self.speaking.or_else(|| {
            self.grace
                .filter(|(_, until)| at < *until)
                .map(|(start, _)| start)
        })
    }
    pub fn suspend(&mut self) {
        self.speaking = None;
        self.tail = None;
        self.grace = None;
        self.trigger = None;
        self.policy.candidate = None;
        self.hint = None;
    }
    pub fn signal(&mut self, hint: Hint) {
        // An accessibility/DOM event during silence is never a capture trigger.
        if self.context().is_none() {
            return;
        }
        if self
            .hint
            .as_ref()
            .is_none_or(|old| !old.urgent() || hint.urgent())
        {
            self.hint = Some(hint);
        }
        self.next = Instant::now();
    }
    pub fn capture_until_ms(&self) -> Option<u64> {
        let now = Instant::now();
        if self.speaking.is_some() {
            return Some(crate::model::now() + 1000);
        }
        self.grace
            .filter(|(_, until)| now < *until)
            .map(|(_, until)| crate::model::now() + (until - now).as_millis() as u64)
    }
    pub fn blocks_dispatch(&self) -> bool {
        self.in_flight.is_some() || (self.tail.is_some() && self.context().is_some())
    }
    pub fn scheduled(&mut self, id: u64) {
        self.in_flight = Some(id);
        self.next = Instant::now() + Duration::from_millis(750);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(at_ms: u64) -> Probe {
        Probe {
            at_ms,
            origin: [0, 0],
            size: [1920, 1080],
            window_id: 7,
            grid: [96, 54],
            colors: vec![[100; 3]; 96 * 54],
        }
    }
    fn dropdown(mut p: Probe) -> Probe {
        for y in 12..20 {
            for x in 32..42 {
                p.colors[y * 96 + x] = [220; 3];
            }
        }
        p
    }
    #[test]
    fn a_small_web_dropdown_is_retained_without_a_whole_screen_change() {
        let mut p = Policy::default();
        p.retained(page(100), "page".into());
        assert!(changes(&page(100), &dropdown(page(2000))).fraction < 0.02);
        assert!(p.consider(&dropdown(page(2000)), "during").is_none());
        assert_eq!(
            p.consider(&dropdown(page(2400)), "during"),
            Some("regional_change")
        );
    }
    #[test]
    fn a_menu_event_can_preserve_a_short_lived_menu_after_speech_start() {
        let mut p = Policy::default();
        p.retained(page(100), "page".into());
        let hint = Hint {
            at_ms: 600,
            window_id: 7,
            kind: "menu_open".into(),
            rect: None,
        };
        assert_eq!(
            p.consider_with_hint(&dropdown(page(650)), "during", Some(&hint)),
            Some("accessibility_overlay")
        );
        p.retained(dropdown(page(650)), "menu".into());
        assert!(p
            .consider_with_hint(&dropdown(page(1100)), "during", Some(&hint))
            .is_none());
    }
    #[test]
    fn events_do_not_bypass_silence_grace_or_window_boundaries() {
        let hint = Hint {
            at_ms: 600,
            window_id: 7,
            kind: "menu_open".into(),
            rect: None,
        };
        let mut live = Live::default();
        live.signal(hint.clone());
        assert!(live.hint.is_none() && !live.ready() && live.capture_until_ms().is_none());
        live.start(100);
        live.signal(hint.clone());
        assert!(live.hint.is_some());
        live.end(500);
        live.grace = Some((100, Instant::now() - Duration::from_millis(1)));
        assert!(!live.ready() && live.capture_until_ms().is_none());
        let mut policy = Policy::default();
        policy.retained(page(100), "page".into());
        assert!(policy
            .consider_with_hint(&dropdown(page(700)), "idle", Some(&hint))
            .is_none());
        let wrong = Hint {
            window_id: 8,
            ..hint
        };
        assert!(policy
            .consider_with_hint(&dropdown(page(700)), "during", Some(&wrong))
            .is_none());
    }
    #[test]
    fn speech_restarts_reuse_an_unchanged_view_and_a_caret_does_not_capture() {
        let mut p = Policy::default();
        p.retained(page(100), "page".into());
        assert!(p.consider(&page(3000), "speech_start").is_none());
        let mut caret = page(4000);
        caret.colors[1200] = [250; 3];
        assert!(p.consider(&caret, "during").is_none());
        caret.at_ms = 4500;
        assert!(p.consider(&caret, "during").is_none());
        assert_eq!(
            p.consider(&page(21_000), "speech_start"),
            Some("speech_start")
        );
    }
    #[test]
    fn silence_never_schedules_and_grace_does_not_keep_the_agent_waiting() {
        let mut live = Live::default();
        assert!(!live.ready());
        assert_eq!(live.context(), None);
        live.start(100);
        assert!(live.ready());
        assert_eq!(live.context(), Some(100));
        live.end(500);
        let until = live.grace.unwrap().1;
        // Completing the initial tail check must not leave model dispatch blocked.
        live.tail = None;
        assert!(!live.blocks_dispatch());
        assert!(live.ready_at(until - Duration::from_millis(1)));
        assert!(!live.ready_at(until));
        assert_eq!(live.context_at(until), None);
        live.tail = Some(100);
        live.grace = Some((100, Instant::now() - Duration::from_millis(1)));
        assert!(!live.ready());
        assert!(!live.blocks_dispatch());
    }
    #[test]
    fn pause_clears_grace_and_new_speech_starts_a_fresh_window() {
        let mut live = Live::default();
        live.start(100);
        live.end(400);
        live.suspend();
        assert!(!live.ready());
        assert_eq!(live.context(), None);
        live.start(600);
        assert!(live.ready());
        assert_eq!(live.context(), Some(600));
        assert_eq!(live.trigger.as_deref(), Some("speech_start"));
    }
    #[test]
    fn idle_changes_cannot_retain_a_screenshot() {
        let mut p = Policy::default();
        assert!(p.consider(&probe(100, 0), "idle").is_none());
        p.retained(probe(200, 0), "one".into());
        assert!(p.consider(&probe(4000, 90), "idle").is_none());
        assert!(p.consider(&probe(5000, 90), "idle").is_none());
        assert_eq!(p.frame_id.as_deref(), Some("one"));
    }
    fn probe(at_ms: u64, changed: usize) -> Probe {
        let mut colors = vec![[100, 100, 100]; 100];
        for c in colors.iter_mut().take(changed) {
            *c = [200, 200, 200];
        }
        Probe {
            at_ms,
            origin: [0, 0],
            size: [1000, 800],
            window_id: 1,
            colors,
            grid: [10, 10],
        }
    }
    #[test]
    fn small_changes_are_ignored_and_large_changes_must_settle() {
        let mut p = Policy::default();
        p.retained(probe(1, 0), "one".into());
        assert!(p.consider(&probe(3000, 2), "during").is_none());
        assert!(p.consider(&probe(4000, 30), "during").is_none());
        assert_eq!(
            p.consider(&probe(4800, 30), "during"),
            Some("visual_change")
        );
    }
    #[test]
    fn animated_content_is_bounded_and_never_treated_as_a_video() {
        let mut p = Policy::default();
        p.retained(probe(1, 0), "one".into());
        for i in 0..15 {
            assert!(p
                .consider(
                    &probe(3000 + i * 750, if i % 2 == 0 { 30 } else { 65 }),
                    "during"
                )
                .is_none());
        }
        for i in 1..12 {
            p.retained(probe(i * 2200, 30), format!("{i}"));
        }
        assert!(p.consider(&probe(30_000, 90), "speech_start").is_none());
        assert_eq!(
            p.consider(&probe(90_000, 90), "speech_start"),
            Some("speech_start")
        );
    }
    #[test]
    fn speech_end_keeps_a_settled_regional_change_without_saving_every_pause() {
        let mut p = Policy::default();
        p.retained(probe(1, 0), "one".into());
        assert!(p.consider(&probe(3000, 8), "speech_end").is_none());
        assert_eq!(
            p.consider(&probe(3400, 8), "speech_end"),
            Some("regional_change")
        );
        p.retained(probe(3000, 8), "two".into());
        assert!(p.consider(&probe(3500, 80), "speech_start").is_none());
    }
}
