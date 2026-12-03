//! Collect local input into review turns. Pointer events never dispatch requests.
use crate::model::InteractionContext;
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};

// The speech service has already detected a completed turn; only coalesce final events.
const SPEECH_QUIET: Duration = Duration::from_millis(400);
const DRAWING_QUIET: Duration = Duration::from_millis(450);

#[derive(Clone, Debug)]
pub struct Turn {
    pub context: Option<InteractionContext>,
    pub frame_id: Option<String>,
    pub note_ids: Vec<String>,
    pub stroke_ids: Vec<String>,
    last_input: Instant,
    first_input: Instant,
}
impl Turn {
    pub fn new(context: Option<InteractionContext>, frame_id: Option<String>, at: Instant) -> Self {
        Self {
            context,
            frame_id,
            note_ids: vec![],
            stroke_ids: vec![],
            last_input: at,
            first_input: at,
        }
    }
}

#[derive(Default)]
pub struct Conversation {
    pending: VecDeque<Turn>,
    drawing_at: Option<Instant>,
    pub speech: Option<SpeechAnchor>,
}
#[derive(Clone)]
pub struct SpeechAnchor {
    pub context: Option<InteractionContext>,
    pub frame_id: Option<String>,
    pub point: Option<[f32; 2]>,
    pub started_at_ms: u64,
    pub received_at: Instant,
}
impl Conversation {
    pub fn drawing_changed(&mut self, at: Instant) {
        self.drawing_at = Some(at);
    }
    pub fn enqueue(&mut self, mut turn: Turn) {
        if let Some(last) = self.pending.back_mut() {
            if last.context == turn.context {
                // One thought can span live frames and a hotkey drawing surface.
                // Individual transcripts/strokes retain their exact frame bindings.
                if turn.frame_id.is_some() {
                    last.frame_id = turn.frame_id.clone();
                }
                last.note_ids.append(&mut turn.note_ids);
                last.stroke_ids.append(&mut turn.stroke_ids);
                last.last_input = turn.last_input;
                return;
            }
        }
        self.pending.push_back(turn);
    }
    pub fn ready(&self, at: Instant, active_stroke: bool) -> bool {
        !active_stroke
            && !self
                .speech
                .as_ref()
                .map(|s| at.saturating_duration_since(s.received_at) < Duration::from_secs(25))
                .unwrap_or(false)
            && self
                .drawing_at
                .map(|d| at.saturating_duration_since(d) >= DRAWING_QUIET)
                .unwrap_or(true)
            && self
                .pending
                .front()
                .map(|t| at.saturating_duration_since(t.last_input) >= SPEECH_QUIET)
                .unwrap_or(false)
    }
    pub fn forget_stroke(&mut self, id: &str) {
        for turn in &mut self.pending {
            turn.stroke_ids.retain(|s| s != id);
        }
        self.pending
            .retain(|t| !t.note_ids.is_empty() || !t.stroke_ids.is_empty());
    }
    #[allow(dead_code)] // Used in unit and contract tests.
    pub fn pop(&mut self) -> Option<Turn> {
        self.pending.pop_front()
    }
    pub fn batch_due(&self, at: Instant) -> bool {
        self.pending
            .front()
            .is_some_and(|t| at.saturating_duration_since(t.first_input) >= Duration::from_secs(30))
    }
    pub fn pop_batch(&mut self) -> Option<Turn> {
        let mut batch = self.pending.pop_front()?;
        while let Some(t) = self.pending.pop_front() {
            if batch.context != t.context {
                batch.context = None;
            }
            batch.note_ids.extend(t.note_ids);
            batch.stroke_ids.extend(t.stroke_ids);
            if t.frame_id.is_some() {
                batch.frame_id = t.frame_id;
            }
            batch.last_input = t.last_input;
        }
        Some(batch)
    }
    pub fn retry(&mut self, turn: Turn) {
        self.pending.push_front(turn);
    }
    pub fn has_pending(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn clear(&mut self) {
        self.pending.clear();
        self.speech = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn batch_waits_thirty_seconds_without_losing_question_context_sources() {
        let at = Instant::now();
        let mut c = Conversation::default();
        let mut a = Turn::new(None, None, at);
        a.note_ids.push("a".into());
        c.enqueue(a);
        let mut b = Turn::new(
            Some(InteractionContext {
                pane: "Question".into(),
                note_id: Some("q".into()),
                frame_id: None,
            }),
            None,
            at + Duration::from_secs(20),
        );
        b.note_ids.push("b".into());
        c.enqueue(b);
        assert!(!c.batch_due(at + Duration::from_secs(29)));
        assert!(c.batch_due(at + Duration::from_secs(30)));
        let batch = c.pop_batch().unwrap();
        assert_eq!(batch.note_ids, ["a", "b"]);
        assert!(batch.context.is_none());
        assert!(!c.has_pending());
    }
    #[test]
    fn a_thousand_pointer_updates_wait_for_release_and_quiet() {
        let at = Instant::now();
        let mut c = Conversation::default();
        let mut turn = Turn::new(None, Some("frame".into()), at);
        turn.note_ids.push("spoken-feedback".into());
        c.enqueue(turn);
        for i in 0..1000 {
            c.drawing_changed(at + Duration::from_millis(i));
        }
        assert!(!c.ready(at + Duration::from_secs(4), true));
        assert!(!c.ready(at + Duration::from_millis(1200), false));
        assert!(c.ready(at + Duration::from_millis(1600), false));
        assert_eq!(c.pop().unwrap().note_ids, ["spoken-feedback"]);
        assert!(c.pop().is_none());
    }
    #[test]
    fn a_live_utterance_and_frozen_drawing_form_one_turn() {
        let at = Instant::now();
        let mut c = Conversation::default();
        let mut spoken = Turn::new(None, Some("live".into()), at);
        spoken.note_ids.push("words".into());
        c.enqueue(spoken);
        let mut drawn = Turn::new(None, Some("frozen".into()), at);
        drawn.stroke_ids.push("circle".into());
        c.enqueue(drawn);
        let turn = c.pop().unwrap();
        assert_eq!(turn.note_ids, ["words"]);
        assert_eq!(turn.stroke_ids, ["circle"]);
        assert_eq!(turn.frame_id.as_deref(), Some("frozen"));
        assert!(c.pop().is_none());
    }
    #[test]
    fn phrases_and_strokes_coalesce_but_distinct_question_targets_do_not() {
        let at = Instant::now();
        let context = |id: &str| {
            Some(InteractionContext {
                pane: "Questions".into(),
                note_id: Some(id.into()),
                frame_id: None,
            })
        };
        let mut c = Conversation::default();
        for (question, note) in [("A", "one"), ("A", "two"), ("B", "three")] {
            let mut t = Turn::new(context(question), None, at);
            t.note_ids.push(note.into());
            c.enqueue(t);
        }
        assert_eq!(c.pop().unwrap().note_ids, ["one", "two"]);
        assert_eq!(
            c.pop().unwrap().context.unwrap().note_id.as_deref(),
            Some("B")
        );
    }
}
