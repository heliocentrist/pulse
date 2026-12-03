use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Element {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_index: Option<usize>,
    pub name: String,
    pub role: String,
    pub automation_id: String,
    pub rect: [f32; 4],
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Capture {
    #[serde(default)]
    pub buffered: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_until_ms: Option<u64>,
    #[serde(default)]
    pub capture_mode: crate::capture_settings::CaptureMode,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessibility_completed_at_ms: Option<u64>,
    pub id: String,
    pub at_ms: u64,
    pub image: String,
    pub origin: [i32; 2],
    pub size: [u32; 2],
    pub cursor: [i32; 2],
    pub window: String,
    pub elements: Vec<Element>,
    pub accessibility_status: String,
    pub browser: Option<serde_json::Value>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stroke {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub started_at_ms: u64,
    #[serde(default)]
    pub completed_at_ms: u64,
    pub frame_id: String,
    pub points: Vec<[f32; 2]>,
    pub tool: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceQuote {
    pub note_id: String,
    pub quote: String,
    pub start: usize,
    pub end: usize,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Note {
    #[serde(default)]
    pub evidence_curated: bool,
    #[serde(default)]
    pub evidence: Vec<EvidenceQuote>,
    #[serde(default)]
    pub subject: String,
    #[serde(default)]
    pub question_type: String,
    #[serde(default)]
    pub decision_item_id: Option<String>,
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub merged_into: Option<String>,
    #[serde(default)]
    pub history: Vec<serde_json::Value>,
    #[serde(default)]
    pub updated_at_ms: u64,
    #[serde(default)]
    pub source_note_ids: Vec<String>,
    #[serde(default)]
    pub frame_ids: Vec<String>,
    #[serde(default)]
    pub answer_note_ids: Vec<String>,
    #[serde(default)]
    pub answer: String,
    pub id: String,
    pub at_ms: u64,
    pub frame_id: Option<String>,
    pub point: Option<[f32; 2]>,
    pub text: String,
    pub kind: String,
    pub author: String,
    pub resolved: bool,
    #[serde(default)]
    pub intent_confirmed: bool,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    pub element: Option<Element>,
    pub source: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Transcript {
    #[serde(default)]
    pub words: Vec<SpeechWord>,
    #[serde(default)]
    pub visual_frames: Vec<String>,
    #[serde(default)]
    pub started_at_ms: u64,
    #[serde(default)]
    pub ended_at_ms: u64,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    #[serde(default)]
    pub note_id: Option<String>,
    pub at_ms: u64,
    pub text: String,
    pub confidence: f32,
    pub frame_id: Option<String>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SpeechWord {
    pub text: String,
    pub started_at_ms: u64,
    pub ended_at_ms: u64,
    pub confidence: f32,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AgentUpdate {
    #[serde(default)]
    pub item_id: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub in_reply_to: Option<String>,
    pub id: String,
    pub at_ms: u64,
    pub text: String,
    pub frame_id: Option<String>,
    pub confirmed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractionContext {
    pub pane: String,
    pub note_id: Option<String>,
    pub frame_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InteractionAction {
    pub at_ms: u64,
    pub action: String,
    pub context: Option<InteractionContext>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Artifact {
    pub kind: String,
    pub at_ms: u64,
    pub text: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VisualMoment {
    pub frame_id: String,
    pub at_ms: u64,
    pub speech_started_at_ms: u64,
    pub reason: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LiveTopic {
    pub id: String,
    pub at_ms: u64,
    pub title: String,
    pub summary: String,
    pub frame_ids: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReviewEvent {
    pub at_ms: u64,
    pub kind: String,
    pub text: String,
    pub related_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    #[serde(default)]
    pub review_plan: serde_json::Value,
    #[serde(default)]
    pub review_context_events: Vec<serde_json::Value>,
    #[serde(default)]
    pub review_navigation_events: Vec<serde_json::Value>,
    #[serde(default)]
    pub recording_started: bool,
    #[serde(default)]
    pub review_events: Vec<ReviewEvent>,
    #[serde(default)]
    pub live_topics: Vec<LiveTopic>,
    #[serde(default)]
    pub companion_anchor: Option<[f32; 2]>,
    #[serde(default)]
    pub active_duration_ms: u64,
    pub version: u32,
    pub started_at_ms: u64,
    pub captures: Vec<Capture>,
    pub strokes: Vec<Stroke>,
    pub notes: Vec<Note>,
    pub transcript: Vec<Transcript>,
    pub summary: String,
    #[serde(default)]
    pub final_report: serde_json::Value,
    #[serde(default)]
    pub cleanup_warning: String,
    #[serde(default)]
    pub agent_updates: Vec<AgentUpdate>,
    #[serde(default)]
    pub current_context: Option<InteractionContext>,
    #[serde(default)]
    pub interactions: Vec<InteractionAction>,
    #[serde(default)]
    pub visual_moments: Vec<VisualMoment>,
    #[serde(default)]
    pub quick_summary: String,
    #[serde(default)]
    pub ended_at_ms: Option<u64>,
    #[serde(default)]
    pub artifacts: Vec<Artifact>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            review_plan: serde_json::Value::Null,
            review_context_events: vec![],
            review_navigation_events: vec![],
            recording_started: false,
            review_events: vec![],
            live_topics: vec![],
            companion_anchor: None,
            active_duration_ms: 0,
            version: 1,
            started_at_ms: now(),
            captures: vec![],
            strokes: vec![],
            notes: vec![],
            transcript: vec![],
            summary: String::new(),
            final_report: serde_json::Value::Null,
            cleanup_warning: String::new(),
            agent_updates: vec![],
            current_context: None,
            interactions: vec![],
            visual_moments: vec![],
            quick_summary: String::new(),
            ended_at_ms: None,
            artifacts: vec![],
        }
    }
}
impl Session {
    pub fn correlate_visuals(&mut self, started_at_ms: u64) {
        if started_at_ms == 0 {
            return;
        }
        let mut moments: Vec<_> = self
            .visual_moments
            .iter()
            .filter(|m| m.speech_started_at_ms == started_at_ms)
            .collect();
        moments.sort_by_key(|m| m.at_ms);
        let ids: Vec<String> = moments.iter().map(|m| m.frame_id.clone()).collect();
        for t in self
            .transcript
            .iter_mut()
            .filter(|t| t.started_at_ms == started_at_ms)
        {
            t.visual_frames = ids.clone();
            if let Some(first) = ids.first() {
                t.frame_id = Some(first.clone());
                if let Some(note) = self
                    .notes
                    .iter_mut()
                    .find(|n| Some(&n.id) == t.note_id.as_ref())
                {
                    let needs_point = note.frame_id.as_ref() != Some(first) || note.point.is_none();
                    note.frame_id = Some(first.clone());
                    if needs_point {
                        if let Some(c) = self.captures.iter().find(|c| &c.id == first) {
                            note.point = Some([
                                ((c.cursor[0] - c.origin[0]) as f32 / c.size[0].max(1) as f32)
                                    .clamp(0., 1.),
                                ((c.cursor[1] - c.origin[1]) as f32 / c.size[1].max(1) as f32)
                                    .clamp(0., 1.),
                            ]);
                        }
                    }
                }
            }
        }
    }

    pub fn set_context(&mut self, context: Option<InteractionContext>, at_ms: u64) -> bool {
        if self.current_context == context {
            return false;
        }
        self.interactions.push(InteractionAction {
            at_ms,
            action: if context.is_some() {
                "opened_or_focused"
            } else {
                "closed"
            }
            .into(),
            context: context.clone(),
        });
        self.current_context = context;
        true
    }
    pub fn context_at(&self, at_ms: u64) -> Option<InteractionContext> {
        self.interactions
            .iter()
            .rev()
            .find(|a| a.at_ms <= at_ms)
            .and_then(|a| a.context.clone())
    }
    pub fn question_id(context: Option<&InteractionContext>) -> Option<String> {
        context
            .filter(|c| c.pane == "Questions")
            .and_then(|c| c.note_id.clone())
    }

    pub fn save(&self, folder: &PathBuf) -> Result<(), String> {
        fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let temporary = folder.join("session.tmp");
        fs::write(&temporary, bytes).map_err(|e| e.to_string())?;
        fs::rename(temporary, folder.join("session.json")).map_err(|e| e.to_string())
    }
    pub fn add_note(
        &mut self,
        text: String,
        kind: String,
        author: &str,
        frame: Option<&str>,
        point: Option<[f32; 2]>,
        source: &str,
    ) {
        if text.trim().is_empty() {
            return;
        }
        let element = frame
            .and_then(|id| self.captures.iter().find(|c| c.id == id))
            .and_then(|c| {
                let p = point?;
                let x = c.origin[0] as f32 + p[0] * c.size[0] as f32;
                let y = c.origin[1] as f32 + p[1] * c.size[1] as f32;
                c.elements
                    .iter()
                    .filter(|e| {
                        e.rect[0] <= x && e.rect[1] <= y && e.rect[2] >= x && e.rect[3] >= y
                    })
                    .min_by(|a, b| {
                        ((a.rect[2] - a.rect[0]) * (a.rect[3] - a.rect[1]))
                            .total_cmp(&((b.rect[2] - b.rect[0]) * (b.rect[3] - b.rect[1])))
                    })
                    .cloned()
            });
        self.notes.push(Note {
            updated_at_ms: now(),
            source_note_ids: vec![],
            frame_ids: vec![],
            answer_note_ids: vec![],
            answer: String::new(),
            id: format!("note-{}-{}", now(), self.notes.len()),
            at_ms: now(),
            frame_id: frame.map(str::to_owned),
            point,
            text: text.trim().into(),
            kind,
            author: author.into(),
            resolved: false,
            intent_confirmed: false,
            in_reply_to: None,
            element,
            source: source.into(),
            ..Default::default()
        });
    }
    #[allow(dead_code)] // Used in report contract tests.
    pub fn export_report(&self) -> String {
        let mut out = format!(
            "# Review report\n\n## Quick summary\n\n{}\n\n{}\n\n## Speech and screen evidence\n",
            self.quick_summary,
            if self.cleanup_warning.is_empty() || self.summary.contains(&self.cleanup_warning) {
                self.summary.clone()
            } else {
                format!("> {}\n\n{}", self.cleanup_warning, self.summary)
            }
        );
        for t in &self.transcript {
            out.push_str(&format!(
                "\n- {}–{} ms: {} [{}]\n",
                t.started_at_ms.saturating_sub(self.started_at_ms),
                t.ended_at_ms.saturating_sub(self.started_at_ms),
                t.text,
                t.note_id.as_deref().unwrap_or("legacy transcript")
            ));
            for id in &t.visual_frames {
                if let Some(c) = self.captures.iter().find(|c| &c.id == id) {
                    out.push_str(&format!(
                        "  - [{}]({}) · captured {} ms from session start\n",
                        c.id,
                        c.image,
                        c.at_ms.saturating_sub(self.started_at_ms)
                    ));
                }
            }
        }
        out
    }
    pub fn local_summary(&self) -> String {
        if self
            .notes
            .iter()
            .any(|n| n.author == "Agent" && !n.archived)
        {
            return crate::brief::export(self);
        }
        let mut out =
            String::from("# Review notes\n\nSaved observations; no AI synthesis has run.\n");
        for kind in ["Change", "Question", "Idea", "Decision"] {
            let notes: Vec<_> = self
                .notes
                .iter()
                .filter(|n| !n.archived && n.kind == kind && !n.resolved)
                .collect();
            if notes.is_empty() {
                continue;
            }
            out.push_str(&format!("\n## {kind}\n\n"));
            for n in notes {
                out.push_str(&format!(
                    "- {} [{}; {}]\n",
                    n.text,
                    n.author,
                    n.frame_id.as_deref().unwrap_or("unanchored")
                ));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notes_bind_to_smallest_element_and_keep_tentative_kind() {
        let mut s = Session::default();
        s.captures.push(Capture {
            id: "frame".into(),
            size: [1000, 800],
            elements: vec![
                Element {
                    name: "Panel".into(),
                    rect: [0., 0., 1000., 800.],
                    ..Default::default()
                },
                Element {
                    name: "Invite".into(),
                    rect: [100., 100., 200., 160.],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s.add_note(
            "Maybe change this".into(),
            "Idea".into(),
            "You",
            Some("frame"),
            Some([0.15, 0.15]),
            "typed",
        );
        assert_eq!(s.notes[0].element.as_ref().unwrap().name, "Invite");
        assert_eq!(s.notes[0].kind, "Idea");
        s.add_note(
            "Unrelated thought".into(),
            "Question".into(),
            "You",
            None,
            None,
            "voice",
        );
        assert!(s.notes[1].frame_id.is_none());
        let restored: Session = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
        assert_eq!(restored.notes.len(), 2);
    }
}
