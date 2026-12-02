//! Independent microphone and model activity; delayed events cannot own a newer turn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Activity {
    #[default]
    Paused,
    Connecting,
    Listening,
    Thinking,
    Responding,
    Question,
    Error,
}
impl Activity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Paused => "Paused",
            Self::Connecting => "Connecting microphone",
            Self::Listening => "Listening",
            Self::Thinking => "Thinking",
            Self::Responding => "Responding",
            Self::Question => "A question is waiting in the brief",
            Self::Error => "Connection needs attention",
        }
    }
}
#[derive(Default)]
pub struct Partner {
    pub request_id: u64,
    pub running: bool,
    pub speech_ready: bool,
    pub speech_error: Option<String>,
    pub model_error: Option<String>,
    pub preview: String,
    pub partial: String,
    pub input_revision: u64,
    pub request_revision: u64,
}
impl Partner {
    pub fn begin(&mut self) -> u64 {
        self.request_id += 1;
        self.request_revision = self.input_revision;
        self.running = true;
        self.model_error = None;
        self.preview.clear();
        self.request_id
    }
    pub fn preview(&mut self, id: u64, text: &str) {
        if self.running && id == self.request_id {
            self.preview = text.chars().take(4000).collect();
        }
    }
    pub fn activity(&self, paused: bool, question: bool) -> Activity {
        if self.running {
            return if self.preview.is_empty() {
                Activity::Thinking
            } else {
                Activity::Responding
            };
        }
        if self.model_error.is_some() || self.speech_error.is_some() {
            return Activity::Error;
        }
        if paused {
            return Activity::Paused;
        }
        if !self.speech_ready {
            return Activity::Connecting;
        }
        if question {
            Activity::Question
        } else {
            Activity::Listening
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thinking_and_responding_do_not_turn_off_the_microphone() {
        let mut p = Partner {
            speech_ready: true,
            ..Default::default()
        };
        let id = p.begin();
        assert_eq!(p.activity(false, false), Activity::Thinking);
        assert!(p.speech_ready);
        p.preview(id, "A short answer");
        assert_eq!(p.activity(false, false), Activity::Responding);
        p.running = false;
        assert_eq!(p.activity(false, true), Activity::Question);
        assert_eq!(p.activity(true, true), Activity::Paused);
    }
    #[test]
    fn late_stream_events_cannot_replace_a_newer_reply() {
        let mut p = Partner::default();
        let old = p.begin();
        let current = p.begin();
        p.preview(old, "stale");
        assert!(p.preview.is_empty());
        p.preview(current, "current");
        assert_eq!(p.preview, "current");
        p.running = false;
        p.preview(current, "after completion");
        assert_eq!(p.preview, "current");
    }
}
