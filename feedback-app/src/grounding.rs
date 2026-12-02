//! Explain spatial and temporal evidence without resolving the user's intent.
use crate::model::{Capture, InteractionContext, Session};
use eframe::egui::{Pos2, Rect};
use serde_json::{json, Value};

fn point(p: [f32; 2]) -> Option<Pos2> {
    (p.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v))).then(|| Pos2::new(p[0], p[1]))
}

fn element_rect(c: &Capture, bounds: [f32; 4]) -> Option<Rect> {
    if c.size.contains(&0) || !bounds.iter().all(|v| v.is_finite()) {
        return None;
    }
    let r = Rect::from_min_max(
        Pos2::new(
            (bounds[0] - c.origin[0] as f32) / c.size[0] as f32,
            (bounds[1] - c.origin[1] as f32) / c.size[1] as f32,
        ),
        Pos2::new(
            (bounds[2] - c.origin[0] as f32) / c.size[0] as f32,
            (bounds[3] - c.origin[1] as f32) / c.size[1] as f32,
        ),
    )
    .intersect(Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)));
    (r.is_positive() && r.area() <= 0.6).then_some(r)
}

fn bounds(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.right(), r.bottom()]
}

fn candidates(c: &Capture, at: Option<Pos2>, region: Option<Rect>) -> Vec<Value> {
    let mut matches: Vec<_> = c
        .elements
        .iter()
        .enumerate()
        .filter_map(|(index, e)| {
            if e.name.trim().is_empty() && e.automation_id.is_empty() {
                return None;
            }
            let r = element_rect(c, e.rect)?;
            let fit = if let Some(p) = at {
                if !r.contains(p) {
                    return None;
                }
                1.
            } else {
                let drawn = region?;
                let overlap = r.intersect(drawn);
                if !overlap.is_positive() {
                    return None;
                }
                // Prefer controls enclosed by a mark, rather than large ancestors.
                let coverage = overlap.area() / r.area();
                if coverage < 0.5 {
                    return None;
                }
                coverage * (r.area() / drawn.area().max(0.000001)).min(1.)
            };
            Some((fit, r.area(), index, r, e))
        })
        .collect();
    matches.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.total_cmp(&b.1)));
    matches
        .into_iter()
        .take(4)
        .map(|(_, _, index, r, e)| {
            json!({
                "element_index":index, "name":e.name, "role":e.role,
                "automation_id":e.automation_id, "rect_normalized":bounds(r)
            })
        })
        .collect()
}

pub fn build(
    session: &Session,
    attached: &Value,
    note_ids: &[String],
    stroke_ids: &[String],
    context: Option<&InteractionContext>,
    requested_at_ms: u64,
) -> Value {
    let frames: Vec<_> = attached.as_array().into_iter().flatten().filter_map(|v| {
        let id = v["frame_id"].as_str()?;
        let c = session.captures.iter().find(|c| c.id == id)?;
        let speech: Vec<_> = session.transcript.iter().filter(|t| {
            t.note_id.as_ref().is_some_and(|id| note_ids.contains(id)) &&
                (t.frame_id.as_deref() == Some(id) || t.visual_frames.iter().any(|f| f == id))
        }).map(|t| json!({"note_id":t.note_id, "text":t.text,
            "started_at_ms":t.started_at_ms, "ended_at_ms":t.ended_at_ms,
            "frame_relative_to_speech_start_ms":c.at_ms as i64-t.started_at_ms as i64
        })).collect();
        let mut hints = Vec::new();
        for s in session.strokes.iter().filter(|s| s.frame_id == id &&
            s.completed_at_ms > 0 && stroke_ids.contains(&s.id)).take(12) {
            let points: Vec<_> = s.points.iter().filter_map(|p| point(*p)).collect();
            if points.is_empty() { continue; }
            let region = points.iter().fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, *p)));
            let tip = (s.tool == "Arrow" || !region.is_positive()).then(|| *points.last().unwrap());
            let words: Vec<_> = session.transcript.iter().filter(|t| {
                t.note_id.as_ref().is_some_and(|id| note_ids.contains(id)) &&
                    (t.frame_id.as_deref() == Some(id) || t.visual_frames.iter().any(|f| f == id)) &&
                    t.started_at_ms <= s.completed_at_ms && t.ended_at_ms >= s.started_at_ms
            }).map(|t| &t.note_id).collect();
            hints.push(json!({"source":if s.tool == "Arrow" {"arrow_tip"} else {"drawing_region"},
                "stroke_id":s.id, "started_at_ms":s.started_at_ms, "completed_at_ms":s.completed_at_ms,
                "rect_normalized":bounds(region), "point_normalized":tip.map(|p|[p.x,p.y]),
                "overlapping_speech_note_ids":words,
                "candidate_elements":candidates(c,tip,Some(region))}));
        }
        for n in session.notes.iter().filter(|n| n.author == "You" && note_ids.contains(&n.id) &&
            n.frame_id.as_deref() == Some(id)).take(8) {
            if let Some(p) = n.point.and_then(point) {
                hints.push(json!({"source":"note_anchor", "note_id":n.id,
                    "point_normalized":[p.x,p.y],
                    "meaning":"Stored note anchor; may derive from the sampled cursor, not an explicit selection.",
                    "candidate_elements":candidates(c,Some(p),None)}));
            }
        }
        if !c.size.contains(&0) {
            let cursor = [(c.cursor[0] as f32-c.origin[0] as f32)/c.size[0] as f32,
                (c.cursor[1] as f32-c.origin[1] as f32)/c.size[1] as f32];
            if let Some(p) = point(cursor) {
                hints.push(json!({"source":"sampled_cursor", "at_ms":c.at_ms,
                    "point_normalized":cursor, "meaning":"Cursor position at capture time; weak evidence of intent.",
                    "candidate_elements":candidates(c,Some(p),None)}));
            }
        }
        Some(json!({"frame_id":c.id,"at_ms":c.at_ms,
            "age_at_request_ms":requested_at_ms.saturating_sub(c.at_ms),"window":c.window,
            "accessibility_status":c.accessibility_status,"speech":speech,"spatial_hints":hints}))
    }).collect();
    let opened = context.and_then(|ctx| ctx.note_id.as_ref()).and_then(|id|
        session.notes.iter().find(|n| &n.id == id)).map(|n|json!({
            "note_id":n.id,"text":n.text,"author":n.author,"frame_id":n.frame_id,
            "meaning":"Opened discussion item; not confirmation or proof this is the current live screen."}));
    json!({"coordinate_space":"Normalized 0..1 in each full original screenshot; rectangles are left, top, right, bottom.",
        "meaning":"Evidence candidates, not resolved targets. Combine with screenshot and words; preserve competing referents.",
        "opened_item":opened,"frames":frames})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Element, Note, Stroke, Transcript};
    fn example() -> Session {
        let mut s = Session::default();
        s.captures.push(Capture {
            id: "frame".into(),
            at_ms: 1200,
            origin: [-1000, 100],
            size: [1000, 1000],
            cursor: [-750, 350],
            elements: vec![
                Element {
                    name: "Window".into(),
                    rect: [-1000., 100., 0., 1100.],
                    ..Default::default()
                },
                Element {
                    name: "Save".into(),
                    rect: [-800., 300., -700., 400.],
                    ..Default::default()
                },
                Element {
                    name: "Cancel".into(),
                    rect: [-600., 300., -500., 400.],
                    ..Default::default()
                },
            ],
            ..Default::default()
        });
        s
    }
    #[test]
    fn cursor_is_weak_evidence_and_coordinates_handle_monitor_origin() {
        let s = example();
        let v = build(&s, &json!([{"frame_id":"frame"}]), &[], &[], None, 2000);
        let h = &v["frames"][0]["spatial_hints"][0];
        assert_eq!(h["source"], "sampled_cursor");
        assert_eq!(h["point_normalized"], json!([0.25, 0.25]));
        assert_eq!(h["candidate_elements"].as_array().unwrap().len(), 1);
        assert_eq!(h["candidate_elements"][0]["name"], "Save");
        assert_eq!(v["frames"][0]["age_at_request_ms"], 800);
    }
    #[test]
    fn current_drawing_keeps_competing_controls_and_only_overlapping_words() {
        let mut s = example();
        s.strokes.push(Stroke {
            id: "circle".into(),
            frame_id: "frame".into(),
            started_at_ms: 1400,
            completed_at_ms: 1800,
            points: vec![[0.18, 0.18], [0.52, 0.32]],
            tool: "Pen".into(),
        });
        for (id, start, end) in [("words", 1300, 1700), ("later", 1900, 2100)] {
            s.transcript.push(Transcript {
                words: vec![],
                note_id: Some(id.into()),
                frame_id: Some("frame".into()),
                started_at_ms: start,
                ended_at_ms: end,
                visual_frames: vec![],
                in_reply_to: None,
                at_ms: end,
                text: id.into(),
                confidence: 1.,
            });
        }
        let v = build(
            &s,
            &json!([{"frame_id":"frame"}]),
            &["words".into(), "later".into()],
            &["circle".into()],
            None,
            2200,
        );
        let h = &v["frames"][0]["spatial_hints"][0];
        assert_eq!(h["candidate_elements"].as_array().unwrap().len(), 2);
        assert_eq!(h["overlapping_speech_note_ids"], json!(["words"]));
        assert_eq!(
            v["frames"][0]["speech"][0]["frame_relative_to_speech_start_ms"],
            -100
        );
    }
    #[test]
    fn arrows_use_tip_and_other_turns_or_frames_do_not_leak_into_hints() {
        let mut s = example();
        s.strokes.push(Stroke {
            id: "arrow".into(),
            frame_id: "frame".into(),
            started_at_ms: 1400,
            completed_at_ms: 1800,
            points: vec![[0.25, 0.25], [0.45, 0.25]],
            tool: "Arrow".into(),
        });
        s.strokes.push(Stroke {
            id: "old".into(),
            frame_id: "other".into(),
            completed_at_ms: 1500,
            points: vec![[0.25, 0.25]],
            ..Default::default()
        });
        let v = build(
            &s,
            &json!([{"frame_id":"frame"}]),
            &[],
            &["arrow".into(), "old".into()],
            None,
            2200,
        );
        let hints = v["frames"][0]["spatial_hints"].as_array().unwrap();
        assert_eq!(hints.len(), 2);
        assert_eq!(hints[0]["candidate_elements"][0]["name"], "Cancel");
        assert!(build(&s, &json!([]), &[], &[], None, 2200)["frames"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    #[test]
    fn agent_notes_are_not_user_pointing_and_missing_accessibility_is_allowed() {
        let mut s = example();
        s.captures[0].elements.clear();
        s.notes.push(Note {
            updated_at_ms: 0,
            source_note_ids: vec![],
            frame_ids: vec![],
            answer_note_ids: vec![],
            answer: String::new(),
            id: "proposal".into(),
            at_ms: 1400,
            frame_id: Some("frame".into()),
            point: Some([0.25, 0.25]),
            text: "Try Save".into(),
            kind: "Idea".into(),
            author: "Agent".into(),
            resolved: false,
            intent_confirmed: false,
            in_reply_to: None,
            element: None,
            source: "model".into(),
            ..Default::default()
        });
        let v = build(
            &s,
            &json!([{"frame_id":"frame"}]),
            &["proposal".into()],
            &[],
            None,
            2200,
        );
        let hints = v["frames"][0]["spatial_hints"].as_array().unwrap();
        assert_eq!(hints.len(), 1);
        assert!(hints[0]["candidate_elements"]
            .as_array()
            .unwrap()
            .is_empty());
    }
}
