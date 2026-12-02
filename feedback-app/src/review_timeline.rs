//! Local chronological view; no inference, summarization or transcript rewriting.
use crate::model::Session;
use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct Entry {
    pub at: u64,
    pub end: u64,
    pub kind: String,
    pub text: String,
    pub frame: Option<String>,
    pub related: Option<String>,
}

pub fn visible_captures(session: &Session, all: bool) -> HashSet<String> {
    if all {
        return session.captures.iter().map(|c| c.id.clone()).collect();
    }
    let mut ids: HashSet<String> = session
        .captures
        .iter()
        .filter(|c| !c.buffered)
        .map(|c| c.id.clone())
        .collect();
    if let Some(first) = session.captures.first() {
        ids.insert(first.id.clone());
    }
    ids.extend(
        session
            .strokes
            .iter()
            .filter(|s| s.completed_at_ms > 0)
            .map(|s| s.frame_id.clone()),
    );
    for topic in &session.live_topics {
        ids.extend(topic.frame_ids.clone());
    }
    for n in session
        .notes
        .iter()
        .filter(|n| n.author == "Agent" && !n.archived && n.evidence_curated)
    {
        ids.extend(n.frame_ids.clone());
        if let Some(id) = &n.frame_id {
            ids.insert(id.clone());
        }
    }
    if let Some(items) = session.final_report["items"].as_array() {
        for item in items {
            ids.extend(
                item["frame_ids"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| id.as_str().map(str::to_owned)),
            );
        }
    }
    ids.retain(|id| session.captures.iter().any(|c| &c.id == id));
    ids
}

pub fn entries(session: &Session) -> Vec<Entry> {
    entries_with_screens(session, false)
}

pub fn entries_with_screens(session: &Session, all: bool) -> Vec<Entry> {
    let visible = visible_captures(session, all);

    let mut rows = vec![];
    let mut spoken = HashSet::new();
    for t in &session.transcript {
        if let Some(id) = &t.note_id {
            spoken.insert(id.clone());
        }
        // Interleave captures/markers inside long utterances using exact word
        // positions. If formatted words don't match, keep the original passage intact.
        let mut positions = vec![];
        let mut cursor = 0;
        for word in &t.words {
            if let Some(offset) = t.text[cursor..].find(&word.text) {
                let at = cursor + offset;
                positions.push((at, word.started_at_ms));
                cursor = at + word.text.len();
            } else {
                positions.clear();
                break;
            }
        }
        let mut boundaries: Vec<_> = session
            .captures
            .iter()
            .filter(|c| visible.contains(&c.id))
            .map(|c| c.at_ms)
            .chain(session.review_events.iter().map(|e| e.at_ms))
            .filter(|at| *at > t.started_at_ms && *at < t.ended_at_ms)
            .collect();
        boundaries.sort();
        boundaries.dedup();
        let mut cuts = vec![(0, t.started_at_ms)];
        for at in boundaries {
            if let Some((offset, word_at)) = positions
                .iter()
                .find(|(offset, word_at)| *offset > 0 && *word_at >= at)
            {
                if *offset > cuts.last().unwrap().0 {
                    cuts.push((*offset, *word_at));
                }
            }
        }
        for (index, (start, at)) in cuts.iter().enumerate() {
            let end = cuts.get(index + 1).map(|c| c.0).unwrap_or(t.text.len());
            let text = t.text[*start..end].trim();
            if !text.is_empty() {
                rows.push(Entry {
                    at: *at,
                    end: cuts.get(index + 1).map(|c| c.1).unwrap_or(t.ended_at_ms),
                    kind: "speech".into(),
                    text: text.into(),
                    frame: None,
                    related: t.note_id.clone(),
                });
            }
        }
    }
    for n in &session.notes {
        if n.author == "You" && !spoken.contains(&n.id) {
            rows.push(Entry {
                at: n.at_ms,
                end: n.at_ms,
                kind: "speech".into(),
                text: n.text.clone(),
                frame: None,
                related: Some(n.id.clone()),
            });
        }
    }
    for c in session.captures.iter().filter(|c| visible.contains(&c.id)) {
        rows.push(Entry {
            at: c.at_ms,
            end: c.at_ms,
            kind: "capture".into(),
            text: c.window.clone(),
            frame: Some(c.id.clone()),
            related: None,
        });
    }
    for event in &session.review_events {
        rows.push(Entry {
            at: event.at_ms,
            end: event.at_ms,
            kind: event.kind.clone(),
            text: event.text.clone(),
            frame: None,
            related: event.related_id.clone(),
        });
    }
    rows.sort_by_key(|r| r.at);
    let mut paragraphs: Vec<Entry> = vec![];
    for row in rows {
        if let Some(previous) = paragraphs.last_mut() {
            if row.kind == "speech"
                && previous.kind == "speech"
                && row.at.saturating_sub(previous.end) <= 2000
                && row.end.saturating_sub(previous.at) <= 30000
                && previous.text.chars().count() + row.text.chars().count() < 650
            {
                previous.text.push(' ');
                previous.text.push_str(&row.text);
                previous.end = row.end;
                continue;
            }
        }
        paragraphs.push(row);
    }
    paragraphs
}

pub fn text(session: &Session) -> String {
    entries(session)
        .iter()
        .map(|r| {
            format!(
                "[{}] {}: {}{}",
                crate::object_ui::timestamp(r.at, session.started_at_ms),
                r.kind,
                r.text,
                r.frame
                    .as_ref()
                    .map(|id| format!(" ({id})"))
                    .unwrap_or_default()
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_phrases_combine_but_clarifications_break_the_paragraph() {
        let mut s = Session::default();
        for (id, start, end, text) in [
            ("a", 1000, 2000, "The footer is busy."),
            ("b", 2500, 3000, "Keep one button."),
            ("c", 5000, 6000, "The bottom one."),
        ] {
            s.transcript.push(crate::model::Transcript {
                note_id: Some(id.into()),
                text: text.into(),
                started_at_ms: start,
                ended_at_ms: end,
                at_ms: end + 500,
                frame_id: None,
                visual_frames: vec![],
                words: vec![],
                confidence: 1.,
                in_reply_to: None,
            });
        }
        s.review_events.push(crate::model::ReviewEvent {
            at_ms: 4000,
            kind: "question".into(),
            text: "Which footer button?".into(),
            related_id: None,
        });
        let rows = entries(&s);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].text, "The footer is busy. Keep one button.");
        assert_eq!(rows[1].kind, "question");
        assert_eq!(rows[2].text, "The bottom one.");
    }

    #[test]
    fn spoken_time_precedes_asr_arrival_and_each_capture_appears_once() {
        let mut s = Session::default();
        s.transcript.push(crate::model::Transcript {
            note_id: Some("u".into()),
            text: "Keep this.".into(),
            started_at_ms: 1000,
            ended_at_ms: 2000,
            at_ms: 5000,
            frame_id: None,
            visual_frames: vec![],
            words: vec![],
            confidence: 1.,
            in_reply_to: None,
        });
        s.captures.push(crate::model::Capture {
            id: "frame".into(),
            at_ms: 1500,
            ..Default::default()
        });
        s.review_events.push(crate::model::ReviewEvent {
            at_ms: 2200,
            kind: "answer".into(),
            text: "Keep this".into(),
            related_id: Some("q".into()),
        });
        let rows = entries(&s);
        assert_eq!(
            rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
            vec!["speech", "capture", "answer"]
        );
        assert_eq!(rows[0].text, "Keep this.");
        assert_eq!(rows.iter().filter(|r| r.frame.is_some()).count(), 1);
    }
    #[test]
    fn screenshots_interleave_long_speech_without_rewriting_words() {
        let mut s = Session::default();
        s.transcript.push(crate::model::Transcript {
            note_id: Some("u".into()),
            text: "Make this smaller. Keep that.".into(),
            at_ms: 9000,
            started_at_ms: 1000,
            ended_at_ms: 6000,
            frame_id: None,
            visual_frames: vec![],
            confidence: 1.,
            in_reply_to: None,
            words: vec![
                crate::model::SpeechWord {
                    text: "Make".into(),
                    started_at_ms: 1000,
                    ended_at_ms: 1500,
                    confidence: 1.,
                },
                crate::model::SpeechWord {
                    text: "this".into(),
                    started_at_ms: 1500,
                    ended_at_ms: 2000,
                    confidence: 1.,
                },
                crate::model::SpeechWord {
                    text: "smaller.".into(),
                    started_at_ms: 2000,
                    ended_at_ms: 3000,
                    confidence: 1.,
                },
                crate::model::SpeechWord {
                    text: "Keep".into(),
                    started_at_ms: 4000,
                    ended_at_ms: 5000,
                    confidence: 1.,
                },
                crate::model::SpeechWord {
                    text: "that.".into(),
                    started_at_ms: 5000,
                    ended_at_ms: 6000,
                    confidence: 1.,
                },
            ],
        });
        s.captures.push(crate::model::Capture {
            id: "frame".into(),
            at_ms: 3500,
            ..Default::default()
        });
        let rows = entries(&s);
        assert_eq!(
            rows.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(),
            vec!["speech", "capture", "speech"]
        );
        assert_eq!(rows[0].text, "Make this smaller.");
        assert_eq!(rows[2].text, "Keep that.");
    }
    #[test]
    fn key_screens_preserve_manual_and_selected_evidence_without_deleting_background_frames() {
        let mut s = Session::default();
        for (id, buffered) in [
            ("first", true),
            ("background", true),
            ("manual", false),
            ("selected", true),
        ] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                buffered,
                ..Default::default()
            });
        }
        s.live_topics.push(crate::model::LiveTopic {
            id: "t".into(),
            title: "Topic".into(),
            summary: "Feedback".into(),
            at_ms: 1,
            frame_ids: vec!["selected".into()],
        });
        assert_eq!(visible_captures(&s, false).len(), 3);
        assert!(!visible_captures(&s, false).contains("background"));
        assert_eq!(
            entries_with_screens(&s, true)
                .iter()
                .filter(|r| r.kind == "capture")
                .count(),
            4
        );
        assert_eq!(s.captures.len(), 4);
    }
}
