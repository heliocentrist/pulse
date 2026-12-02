//! Durable structured feedback, independent of the partner's conversational replies.
use crate::model::{now, EvidenceQuote, Note, Session};
use serde_json::Value;

pub fn frames(session: &Session, note: &Note) -> Vec<String> {
    let mut ids = note.frame_ids.clone();
    if let Some(id) = &note.frame_id {
        ids.push(id.clone());
    }
    let sources: Vec<_> = note
        .source_note_ids
        .iter()
        .chain(&note.answer_note_ids)
        .collect();
    for source in session
        .notes
        .iter()
        .filter(|n| !note.evidence_curated && sources.contains(&&n.id))
    {
        if let Some(id) = &source.frame_id {
            ids.push(id.clone());
        }
        ids.extend(source.frame_ids.clone());
    }
    for t in session.transcript.iter().filter(|_| !note.evidence_curated) {
        if t.note_id.as_ref().is_some_and(|id| sources.contains(&id)) {
            ids.extend(t.visual_frames.clone());
            if let Some(id) = &t.frame_id {
                ids.push(id.clone());
            }
        }
    }
    let mut unique = std::collections::HashSet::new();
    ids.retain(|id| unique.insert(id.clone()) && session.captures.iter().any(|c| &c.id == id));
    ids.sort_by_key(|id| {
        session
            .captures
            .iter()
            .find(|c| &c.id == id)
            .map(|c| c.at_ms)
            .unwrap_or(0)
    });
    ids.dedup();
    ids
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect()
}
fn merge(into: &mut Vec<String>, values: impl IntoIterator<Item = String>) {
    for v in values {
        if !into.contains(&v) {
            into.push(v);
        }
    }
}

fn proof(
    session: &Session,
    value: &Value,
    current: Option<&[String]>,
) -> Option<Vec<EvidenceQuote>> {
    let entries: Vec<EvidenceQuote> = serde_json::from_value(value.clone()).ok()?;
    if entries.is_empty() {
        return None;
    }
    for e in &entries {
        let source = session
            .notes
            .iter()
            .find(|n| n.id == e.note_id && n.author == "You")?;
        if current.is_some_and(|ids| !ids.contains(&e.note_id))
            || e.quote.is_empty()
            || e.end < e.start
            || e.end > source.text.chars().count()
            || source
                .text
                .chars()
                .skip(e.start)
                .take(e.end - e.start)
                .collect::<String>()
                != e.quote
        {
            return None;
        }
    }
    Some(entries)
}
fn merge_proof(into: &mut Vec<EvidenceQuote>, entries: Vec<EvidenceQuote>) {
    for e in entries {
        if !into.contains(&e) {
            into.push(e);
        }
    }
}
pub fn record_change(before: &Note, after: &mut Note, reason: &str) {
    fn content(n: &Note) -> Value {
        let mut v = serde_json::to_value(n).unwrap();
        v.as_object_mut().unwrap().remove("history");
        v.as_object_mut().unwrap().remove("updated_at_ms");
        v
    }
    if content(before) != content(after) {
        after
            .history
            .push(serde_json::json!({"at_ms":now(),"reason":reason,"before":content(before)}));
        after.updated_at_ms = now().max(before.updated_at_ms.saturating_add(1));
    }
}
fn version_matches(note: &Note, expected: &Value) -> bool {
    expected
        .as_u64()
        .map(|v| v == note.updated_at_ms)
        .unwrap_or(true)
}

pub fn reconcile(session: &mut Session, patch: &Value) -> bool {
    let groups: Vec<_> = patch["groups"].as_array().into_iter().flatten().collect();
    let retire: Vec<_> = patch["retire"].as_array().into_iter().flatten().collect();
    // Python runs a separate semantic audit before granting this local commit receipt.
    // Compare ALL sources/active items, including untouched items used as replacements.
    if !groups.is_empty() || !retire.is_empty() || patch.get("verification").is_some() {
        let v = &patch["verification"];
        let ledger: serde_json::Map<String, Value> = session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && !n.archived)
            .map(|n| (n.id.clone(), serde_json::json!(n.updated_at_ms)))
            .collect();
        let sources: serde_json::Map<String, Value> = session
            .notes
            .iter()
            .filter(|n| n.author == "You")
            .map(|n| (n.id.clone(), serde_json::json!(n.text)))
            .collect();
        if v["version"] != 1
            || v["approved"] != true
            || v["ledger"] != Value::Object(ledger)
            || v["sources"] != Value::Object(sources)
        {
            return false;
        }
    }
    // Validate the entire cleanup against the original snapshot before changing anything.
    let mut seen = std::collections::HashSet::new();
    for g in &groups {
        if proof(session, &g["evidence"], None).is_none() {
            return false;
        }
        if g["text"].as_str().is_none_or(|s| s.trim().is_empty())
            || !["Change", "Idea", "Observation", "Decision"]
                .contains(&g["kind"].as_str().unwrap_or(""))
        {
            return false;
        }
        let mut ids = strings(&g["merge_ids"]);
        if let Some(id) = g["keep_id"].as_str() {
            ids.push(id.into());
        }
        for id in ids {
            let Some(n) = session
                .notes
                .iter()
                .find(|n| n.id == id && n.author == "Agent" && !n.archived && n.kind != "Question")
            else {
                return false;
            };
            if !seen.insert(id.clone()) || !version_matches(n, &g["expected_versions"][&id]) {
                return false;
            }
            if n.intent_confirmed
                && (g["keep_id"].as_str() != Some(&id)
                    || g["text"].as_str() != Some(&n.text)
                    || g["kind"].as_str() != Some(&n.kind))
            {
                return false;
            }
            if session.notes.iter().any(|q| {
                q.kind == "Question" && q.resolved && q.decision_item_id.as_ref() == Some(&id)
            }) && (g["keep_id"].as_str() != Some(&id)
                || g["kind"].as_str() != Some("Decision")
                || g["text"].as_str() != Some(&n.text))
            {
                return false;
            }
        }
    }
    for r in &retire {
        let Some(id) = r["item_id"].as_str() else {
            return false;
        };
        let Some(n) = session
            .notes
            .iter()
            .find(|n| n.id == id && n.author == "Agent" && !n.archived && n.kind != "Question")
        else {
            return false;
        };
        if !seen.insert(id.into())
            || n.intent_confirmed
            || !version_matches(n, &r["expected_updated_at_ms"])
            || session.notes.iter().any(|q| {
                q.kind == "Question" && q.resolved && q.decision_item_id.as_deref() == Some(id)
            })
        {
            return false;
        }
    }
    let mut next = session.clone();
    for g in groups {
        let p = proof(session, &g["evidence"], None).unwrap();
        let index = if let Some(id) = g["keep_id"].as_str() {
            next.notes.iter().position(|n| n.id == id).unwrap()
        } else {
            next.add_note(
                g["text"].as_str().unwrap_or("").into(),
                g["kind"].as_str().unwrap_or("Idea").into(),
                "Agent",
                None,
                None,
                "Reconciled feedback",
            );
            next.notes.len() - 1
        };
        let before = next.notes[index].clone();
        let keep = next.notes[index].id.clone();
        {
            let n = &mut next.notes[index];
            n.text = g["text"].as_str().unwrap_or(&n.text).into();
            n.kind = g["kind"].as_str().unwrap_or(&n.kind).into();
            n.subject = g["subject"].as_str().unwrap_or("").into();
            n.evidence = p.clone();
            n.evidence_curated |= patch["evidence_curated"].as_bool().unwrap_or(false);
            merge(&mut n.source_note_ids, p.iter().map(|e| e.note_id.clone()));
            if patch["evidence_curated"].as_bool() == Some(true) {
                n.frame_ids = strings(&g["frame_ids"]);
                if !n
                    .frame_id
                    .as_ref()
                    .is_some_and(|id| n.frame_ids.contains(id))
                {
                    n.frame_id = n.frame_ids.first().cloned();
                    n.point = None;
                }
            } else {
                merge(&mut n.frame_ids, strings(&g["frame_ids"]));
            }
        }
        for id in strings(&g["merge_ids"]) {
            let other = next.notes.iter().position(|n| n.id == id).unwrap();
            let old = next.notes[other].clone();
            merge(
                &mut next.notes[index].source_note_ids,
                old.source_note_ids.clone(),
            );
            if patch["evidence_curated"].as_bool() != Some(true) {
                merge(&mut next.notes[index].frame_ids, frames(session, &old));
            }
            merge_proof(&mut next.notes[index].evidence, old.evidence.clone());
            next.notes[other].archived = true;
            next.notes[other].merged_into = Some(keep.clone());
            record_change(&old, &mut next.notes[other], "Merged duplicate feedback");
        }
        let linked = frames(&next, &next.notes[index]);
        next.notes[index].frame_ids = linked;
        record_change(&before, &mut next.notes[index], "Reconciled feedback");
    }
    for r in retire {
        let index = next
            .notes
            .iter()
            .position(|n| Some(n.id.as_str()) == r["item_id"].as_str())
            .unwrap();
        let old = next.notes[index].clone();
        next.notes[index].archived = true;
        record_change(
            &old,
            &mut next.notes[index],
            r["reason"].as_str().unwrap_or("Context only"),
        );
    }
    *session = next;
    true
}

pub fn apply(session: &mut Session, value: &Value, current: &[String]) -> Vec<String> {
    if value.get("reconciliation").is_some() {
        reconcile(session, &value["reconciliation"]);
        return vec![];
    }
    let strict = value["organizer_version"].as_u64() == Some(1);
    let mut questions = vec![];
    for item in value["observations"].as_array().into_iter().flatten() {
        let evidence = if strict {
            let Some(p) = proof(session, &item["evidence"], Some(current)) else {
                continue;
            };
            p
        } else {
            vec![]
        };
        let text = item["text"].as_str().unwrap_or("").trim();
        let kind = item["kind"].as_str().unwrap_or("Idea");
        if text.is_empty()
            || ![
                "Change",
                "Idea",
                "Decision",
                "Question",
                "Observation",
                "Theme",
            ]
            .contains(&kind)
        {
            continue;
        }
        let mut sources = strings(&item["source_note_ids"]);
        if sources.is_empty() {
            sources = current.to_vec();
        }
        sources.retain(|id| {
            session
                .notes
                .iter()
                .any(|n| &n.id == id && n.author == "You")
        });
        let mut ids = strings(&item["frame_ids"]);
        let primary = item["frame_id"]
            .as_str()
            .filter(|id| session.captures.iter().any(|c| c.id == *id))
            .map(str::to_owned);
        if let Some(id) = &primary {
            ids.push(id.clone());
        }
        let point = item["point"]
            .as_array()
            .filter(|p| p.len() == 2)
            .and_then(|p| Some([p[0].as_f64()? as f32, p[1].as_f64()? as f32]))
            .filter(|p| p.iter().all(|v| v.is_finite() && (0. ..=1.).contains(v)));
        let existing = item["item_id"]
            .as_str()
            .and_then(|id| {
                session
                    .notes
                    .iter()
                    .position(|n| n.id == id && n.author == "Agent" && !n.archived)
            })
            .or_else(|| {
                if value["live_collection"].as_bool() == Some(true) {
                    return None;
                }
                session.notes.iter().position(|n| {
                    n.author == "Agent"
                        && !n.archived
                        && n.kind == kind
                        && n.text.eq_ignore_ascii_case(text)
                })
            });
        if strict && item["action"].as_str() != Some("create") && existing.is_none() {
            continue;
        }
        let index = if let Some(index) = existing {
            if !version_matches(&session.notes[index], &item["expected_updated_at_ms"]) {
                continue;
            }
            // Answering a question must never replace it with a decision.
            if session.notes[index].kind == "Question" && kind != "Question" {
                continue;
            }
            index
        } else {
            session.add_note(
                text.into(),
                kind.into(),
                "Agent",
                primary.as_deref(),
                point,
                "Structured review feedback",
            );
            session.notes.len() - 1
        };
        let before = session.notes[index].clone();
        {
            let note = &mut session.notes[index];
            if item["action"].as_str() != Some("attach") {
                if note.kind != "Question" || existing.is_none() {
                    note.text = text.into();
                }
                note.kind = kind.into();
                note.subject = item["subject"].as_str().unwrap_or(&note.subject).into();
                note.question_type = item["question_type"]
                    .as_str()
                    .unwrap_or(&note.question_type)
                    .into();
            }
            merge_proof(&mut note.evidence, evidence);
            merge(&mut note.source_note_ids, sources);
            if kind == "Theme" {
                note.source = "Live theme".into();
                note.evidence_curated = true;
                let mut chosen = ids.clone();
                chosen.dedup();
                chosen.truncate(2);
                note.frame_ids = chosen;
                note.frame_id = primary
                    .clone()
                    .filter(|p| note.frame_ids.contains(p))
                    .or_else(|| note.frame_ids.first().cloned());
                note.point = None;
            } else if value["evidence_curated"].as_bool() == Some(true) {
                note.evidence_curated = true;
                if !ids.is_empty() || existing.is_none() {
                    if value["live_collection"].as_bool() == Some(true) {
                        merge(&mut note.frame_ids, ids);
                        if note.frame_id.is_none() {
                            note.frame_id =
                                primary.clone().or_else(|| note.frame_ids.first().cloned());
                            note.point = point;
                        }
                    } else {
                        note.frame_ids = ids;
                        note.frame_id = primary.clone().or_else(|| note.frame_ids.first().cloned());
                    }
                }
            } else {
                merge(&mut note.frame_ids, ids);
            }
            if note.frame_id.is_none() {
                note.frame_id = primary;
                note.point = point;
            }
        }
        let related = frames(session, &session.notes[index]);
        session.notes[index].frame_ids = related;
        record_change(
            &before,
            &mut session.notes[index],
            if item["action"].as_str() == Some("attach") {
                "Attached review context"
            } else {
                "Updated feedback"
            },
        );
        if kind == "Theme" {
            let note = &session.notes[index];
            let topic = crate::model::LiveTopic {
                id: note.id.clone(),
                at_ms: source_time(session, note),
                title: note.subject.clone(),
                summary: note.text.clone(),
                frame_ids: note.frame_ids.clone(),
            };
            if let Some(existing) = session.live_topics.iter_mut().find(|t| t.id == topic.id) {
                *existing = topic;
            } else {
                session.live_topics.push(topic);
            }
        }
        if kind == "Question" && item["action"].as_str() != Some("attach") {
            questions.push(session.notes[index].id.clone());
        }
    }
    for answer in value["question_answers"].as_array().into_iter().flatten() {
        let evidence = if strict {
            let Some(p) = proof(session, &answer["evidence"], Some(current)) else {
                continue;
            };
            p
        } else {
            vec![]
        };
        let Some(id) = answer["question_id"].as_str() else {
            continue;
        };
        let Some(index) = session
            .notes
            .iter()
            .position(|n| n.id == id && n.author == "Agent" && n.kind == "Question")
        else {
            continue;
        };
        if !version_matches(&session.notes[index], &answer["expected_updated_at_ms"]) {
            continue;
        }
        let sources: Vec<_> = strings(&answer["source_note_ids"])
            .into_iter()
            .filter(|id| {
                current.contains(id)
                    && session
                        .notes
                        .iter()
                        .any(|n| &n.id == id && n.author == "You")
            })
            .collect();
        if sources.is_empty() {
            continue;
        }
        let text = answer["answer"].as_str().unwrap_or("").trim();
        if text.is_empty() {
            continue;
        }
        if let Some(choice) = answer.get("decision").filter(|v| v.is_object()) {
            let decision_id = session.notes[index]
                .decision_item_id
                .as_deref()
                .or_else(|| choice["item_id"].as_str());
            if decision_id
                .and_then(|id| session.notes.iter().find(|n| n.id == id))
                .is_some_and(|n| !version_matches(n, &choice["expected_updated_at_ms"]))
            {
                continue;
            }
            if decision_id.is_some_and(|id| {
                !session
                    .notes
                    .iter()
                    .any(|n| n.id == id && n.author == "Agent" && n.kind == "Decision")
            }) {
                continue;
            }
        }
        for source in &sources {
            if let Some(note) = session.notes.iter_mut().find(|n| &n.id == source) {
                note.in_reply_to = Some(id.into());
            }
            for t in session
                .transcript
                .iter_mut()
                .filter(|t| t.note_id.as_ref() == Some(source))
            {
                t.in_reply_to = Some(id.into());
            }
        }
        // A settled choice and its question answer are one operation.
        let before = session.notes[index].clone();
        let question_frames = frames(session, &before);
        if let Some(choice) = answer.get("decision").filter(|v| v.is_object()) {
            let decision_id = session.notes[index]
                .decision_item_id
                .clone()
                .or_else(|| choice["item_id"].as_str().map(str::to_owned));
            let found = decision_id.as_ref().and_then(|id| {
                session
                    .notes
                    .iter()
                    .position(|n| &n.id == id && n.author == "Agent" && n.kind == "Decision")
            });
            let di = if let Some(di) = found {
                Some(di)
            } else if choice["reopen"].as_bool() != Some(true) {
                let frame = session.notes[index].frame_id.clone();
                session.add_note(
                    choice["text"].as_str().unwrap_or(text).into(),
                    "Decision".into(),
                    "Agent",
                    frame.as_deref(),
                    None,
                    "Settled review choice",
                );
                Some(session.notes.len() - 1)
            } else {
                None
            };
            if let Some(di) = di {
                let old = session.notes[di].clone();
                let d = &mut session.notes[di];
                d.archived = choice["reopen"].as_bool() == Some(true);
                if before.evidence_curated {
                    d.evidence_curated = true;
                    d.frame_ids = question_frames.clone();
                    d.frame_id = question_frames.first().cloned();
                }
                d.text = choice["text"].as_str().unwrap_or(text).into();
                d.subject = choice["subject"].as_str().unwrap_or("").into();
                merge(&mut d.source_note_ids, sources.clone());
                merge_proof(&mut d.evidence, evidence.clone());
                record_change(&old, d, "Updated settled choice");
                session.notes[index].decision_item_id = Some(session.notes[di].id.clone());
            }
        }
        let note = &mut session.notes[index];
        if answer.get("decision").is_some_and(|v| v.is_object()) {
            note.question_type = "choice".into();
        }
        note.answer = text.into();
        note.resolved = answer["resolved"].as_bool().unwrap_or(false);
        merge(&mut note.answer_note_ids, sources);
        merge_proof(&mut note.evidence, evidence);
        record_change(&before, note, "Updated question answer");
        if !questions.contains(&note.id) {
            questions.push(note.id.clone());
        }
    }
    questions
}

pub fn source_time(session: &Session, note: &Note) -> u64 {
    session
        .transcript
        .iter()
        .filter(|t| {
            t.note_id
                .as_ref()
                .is_some_and(|id| note.source_note_ids.contains(id))
        })
        .map(|t| t.started_at_ms)
        .min()
        .unwrap_or(note.at_ms)
}
pub fn export(session: &Session) -> String {
    let mut out = String::from("# Review brief\n");
    if !session.cleanup_warning.is_empty() {
        out.push_str(&format!("\n> {}\n", session.cleanup_warning));
    }
    for kind in [
        "Theme",
        "Change",
        "Idea",
        "Decision",
        "Question",
        "Observation",
    ] {
        let notes: Vec<_> = session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && !n.archived && n.kind == kind)
            .collect();
        if notes.is_empty() {
            continue;
        }
        out.push_str(&format!("\n## {kind}\n"));
        for note in notes {
            out.push_str(&format!(
                "\n- {}{} [{}]\n",
                note.text,
                if kind == "Question" {
                    if note.resolved {
                        " (answered)"
                    } else {
                        " (open)"
                    }
                } else {
                    ""
                },
                note.id
            ));
            let answer = if note.answer.is_empty() && note.resolved {
                session
                    .transcript
                    .iter()
                    .filter(|t| t.in_reply_to.as_ref() == Some(&note.id))
                    .map(|t| t.text.clone())
                    .collect::<Vec<_>>()
                    .join(" ")
            } else {
                note.answer.clone()
            };
            if !answer.is_empty() {
                out.push_str(&format!("  Answer: {answer}\n"));
            }
            for quote in &note.evidence {
                out.push_str(&format!("  You: “{}” [{}]\n", quote.quote, quote.note_id));
            }
            for id in frames(session, note) {
                if let Some(c) = session.captures.iter().find(|c| c.id == id) {
                    out.push_str(&format!("  Screenshot: {} ({})\n", c.id, c.image));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn evidence(s: &Session, id: &str) -> Value {
        let n = s.notes.iter().find(|n| n.id == id).unwrap();
        json!([{"note_id":id,"quote":n.text,"start":0,"end":n.text.chars().count()}])
    }
    #[test]
    fn live_themes_keep_two_views_and_a_compact_snapshot_without_losing_raw_sources() {
        let mut s = Session::default();
        for id in ["a", "b", "c"] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                ..Default::default()
            });
        }
        s.add_note(
            "The team view is busy.".into(),
            "Idea".into(),
            "You",
            Some("a"),
            None,
            "speech",
        );
        let source = s.notes[0].id.clone();
        apply(
            &mut s,
            &json!({"live_collection":true,"observations":[{"kind":"Theme","subject":"Team view","text":"Simplify the team view.","frame_ids":["a","b"],"source_note_ids":[source]}]}),
            &[source.clone()],
        );
        let item = s.notes.last().unwrap().id.clone();
        apply(
            &mut s,
            &json!({"live_collection":true,"observations":[{"item_id":item,"kind":"Theme","subject":"Team view","text":"Simplify the team view and focus on processes.","frame_ids":["b","c"],"source_note_ids":[source]}]}),
            &[source.clone()],
        );
        assert_eq!(s.live_topics.len(), 1);
        assert_eq!(s.live_topics[0].frame_ids, vec!["b", "c"]);
        assert_eq!(frames(&s, s.notes.last().unwrap()), vec!["b", "c"]);
        assert_eq!(s.captures.len(), 3);
        assert_eq!(s.notes[0].text, "The team view is busy.");
        s.notes.last_mut().unwrap().text = "Detailed final report item".into();
        assert_eq!(
            s.live_topics[0].summary,
            "Simplify the team view and focus on processes."
        );
    }

    #[test]
    fn factual_answer_does_not_create_a_decision_and_stale_choice_does_not_partially_apply() {
        let mut s = Session::default();
        for (text, kind, author) in [
            ("Which version?", "Question", "Agent"),
            ("Version two", "Idea", "You"),
            ("Use orange", "Decision", "Agent"),
        ] {
            s.add_note(text.into(), kind.into(), author, None, None, "test");
        }
        let q = s.notes[0].id.clone();
        let u = s.notes[1].id.clone();
        let d = s.notes[2].id.clone();
        let p = evidence(&s, &u);
        let mut patch = json!({"organizer_version":1,"question_answers":[{"question_id":q,"answer":"Version two","resolved":true,"source_note_ids":[u],"evidence":p,"decision":null}]});
        apply(&mut s, &patch, &[u.clone()]);
        assert!(s.notes[0].resolved);
        assert_eq!(s.notes.len(), 3);
        s.notes[0].resolved = false;
        s.notes[0].answer.clear();
        s.notes[1].in_reply_to = None;
        patch["question_answers"][0]["decision"] =
            json!({"item_id":d,"text":"Use blue","reopen":false,"expected_updated_at_ms":0});
        apply(&mut s, &patch, &[u]);
        assert!(!s.notes[0].resolved);
        assert!(s.notes[0].answer.is_empty());
        assert!(s.notes[1].in_reply_to.is_none());
        assert_eq!(s.notes[2].text, "Use orange");
    }
    #[test]
    fn strict_choice_answer_revision_and_reopening_are_one_durable_operation() {
        let mut s = Session::default();
        s.add_note(
            "Blue or orange?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let q = s.notes[0].id.clone();
        let mut decision = None;
        for (words, reopen) in [
            ("Use blue", false),
            ("Actually, orange", false),
            ("Let me reconsider", true),
            ("Orange after all", false),
        ] {
            s.add_note(words.into(), "Idea".into(), "You", None, None, "test");
            let u = s.notes.last().unwrap().id.clone();
            let proof = evidence(&s, &u);
            apply(
                &mut s,
                &json!({"organizer_version":1,"question_answers":[{"question_id":q,"source_note_ids":[u],"evidence":proof,"answer":words,"resolved":!reopen,"decision":{"item_id":decision,"text":words,"reopen":reopen}}]}),
                &[u],
            );
            let d = s.notes.iter().find(|n| n.kind == "Decision").unwrap();
            if decision.is_none() {
                decision = Some(d.id.clone());
            }
            assert_eq!(decision.as_ref(), Some(&d.id));
            assert_eq!(d.archived, reopen);
            assert_eq!(s.notes[0].text, "Blue or orange?");
            assert_eq!(s.notes[0].answer, words);
            assert_eq!(s.notes[0].resolved, !reopen);
        }
        assert_eq!(s.notes.iter().filter(|n| n.kind == "Decision").count(), 1);
        assert!(s.notes[0].history.len() >= 4);
    }
    #[test]
    fn exact_quotes_are_required_and_attach_does_not_rewrite_an_item() {
        let mut s = Session::default();
        s.add_note(
            "Sharper image".into(),
            "Change".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let i = s.notes[0].id.clone();
        s.add_note(
            "These cards".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let u = s.notes[1].id.clone();
        let p = evidence(&s, &u);
        let mut patch = json!({"organizer_version":1,"observations":[{"item_id":i,"action":"attach","kind":"Change","text":"Invented edit","source_note_ids":[u],"evidence":p}]});
        patch["observations"][0]["evidence"][0]["quote"] = json!("Wrong quote");
        apply(&mut s, &patch, &[u.clone()]);
        assert!(s.notes[0].history.is_empty());
        patch["observations"][0]["evidence"] = p;
        apply(&mut s, &patch, &[u]);
        assert_eq!(s.notes[0].text, "Sharper image");
        assert_eq!(s.notes[0].evidence.len(), 1);
    }
    #[test]
    fn cleanup_is_atomic_reversible_and_rejects_a_stale_snapshot() {
        let mut s = Session::default();
        s.add_note(
            "Bigger video".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let u = s.notes[0].id.clone();
        for text in ["Enlarge video", "Fill video card", "Reading the heading"] {
            s.add_note(text.into(), "Change".into(), "Agent", None, None, "test");
        }
        for n in &mut s.notes {
            n.updated_at_ms = 0;
        }
        let a = s.notes[1].id.clone();
        let b = s.notes[2].id.clone();
        let c = s.notes[3].id.clone();
        let mut patch = json!({"reconciliation":{"groups":[{"keep_id":a,"merge_ids":[b],"kind":"Change","text":"Enlarge video to fill the card","subject":"video card","evidence":evidence(&s,&u),"frame_ids":[],"expected_versions":{a.clone():0,b.clone():0}}],"retire":[{"item_id":c,"reason":"Heading readout","expected_updated_at_ms":0}]}});
        // The historical unsafe cleanup has no audit receipt and cannot commit.
        assert!(!reconcile(&mut s, &patch["reconciliation"]));
        let ledger: serde_json::Map<String, Value> = s
            .notes
            .iter()
            .filter(|n| n.author == "Agent")
            .map(|n| (n.id.clone(), json!(n.updated_at_ms)))
            .collect();
        patch["reconciliation"]["verification"] = json!({"version":1,"approved":true,
            "ledger":ledger,"sources":{u.clone():s.notes[0].text}});
        let original_source = s.notes[0].text.clone();
        s.notes[0].text = "Changed source".into();
        assert!(!reconcile(&mut s, &patch["reconciliation"]));
        s.notes[0].text = original_source;
        s.notes[3].updated_at_ms = 1;
        apply(&mut s, &patch, &[]);
        assert!(!s.notes[2].archived);
        assert_eq!(s.notes[1].text, "Enlarge video");
        s.notes[3].updated_at_ms = 0;
        apply(&mut s, &patch, &[]);
        assert!(s.notes[2].archived && s.notes[3].archived);
        assert_eq!(s.notes[2].merged_into, Some(a));
        assert_eq!(s.notes[2].history[0]["before"]["text"], "Fill video card");
        assert!(!export(&s).contains("Reading the heading"));
        assert!(s.notes[0].text == "Bigger video");
    }
    #[test]
    fn updates_preserve_items_and_all_source_screenshots() {
        let mut s = Session::default();
        s.add_note(
            "Make the video bigger".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let source = s.notes[0].id.clone();
        for (id, at) in [("first", 100), ("second", 200)] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                at_ms: at,
                ..Default::default()
            });
        }
        s.notes[0].frame_id = Some("first".into());
        s.notes[0].frame_ids = vec!["second".into()];
        apply(
            &mut s,
            &json!({"observations":[{"text":"Enlarge videos","kind":"Change","source_note_ids":[source]}]}),
            &[source.clone()],
        );
        let item = s.notes[1].id.clone();
        apply(
            &mut s,
            &json!({"observations":[{"item_id":item,"text":"Fill the video cards","kind":"Change","source_note_ids":[source]}]}),
            &[source],
        );
        assert_eq!(s.notes.iter().filter(|n| n.author == "Agent").count(), 1);
        assert_eq!(s.notes[1].text, "Fill the video cards");
        assert_eq!(frames(&s, &s.notes[1]), ["first", "second"]);
    }
    #[test]
    fn curated_evidence_keeps_selected_views_without_expanding_source_history() {
        let mut s = Session::default();
        s.add_note(
            "Rename the hero CTA".into(),
            "Change".into(),
            "You",
            None,
            None,
            "test",
        );
        let source = s.notes[0].id.clone();
        for id in ["hero", "scroll", "footer"] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                ..Default::default()
            });
        }
        s.notes[0].frame_ids = vec!["hero".into(), "scroll".into(), "footer".into()];
        apply(
            &mut s,
            &json!({"evidence_curated":true,"observations":[{"text":"Rename the hero CTA","kind":"Change","source_note_ids":[source],"frame_id":"hero","frame_ids":["hero"]}]}),
            &[],
        );
        assert_eq!(frames(&s, &s.notes[1]), vec!["hero"]);
        assert_eq!(s.notes[0].frame_ids.len(), 3);
        let item = s.notes[1].id.clone();
        apply(
            &mut s,
            &json!({"evidence_curated":true,"observations":[{"item_id":item,"text":"Compare hero and footer CTA","kind":"Change","source_note_ids":[source],"frame_ids":["hero","footer"]}]}),
            &[],
        );
        assert_eq!(frames(&s, &s.notes[1]), vec!["hero", "footer"]);
    }
    #[test]
    fn a_settled_choice_inherits_the_questions_curated_views() {
        let mut s = Session::default();
        for id in ["hero", "footer"] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                ..Default::default()
            });
        }
        s.add_note(
            "Which CTA?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        s.notes[0].evidence_curated = true;
        s.notes[0].frame_ids = vec!["hero".into(), "footer".into()];
        let q = s.notes[0].id.clone();
        s.add_note(
            "Keep the free trial".into(),
            "Change".into(),
            "You",
            None,
            None,
            "test",
        );
        let u = s.notes[1].id.clone();
        let patch = json!({"organizer_version":1,"question_answers":[{"question_id":q,"answer":"Keep the free trial","resolved":true,"source_note_ids":[u],"evidence":evidence(&s,&u),"decision":{"item_id":null,"text":"Keep the free trial","reopen":false}}]});
        apply(&mut s, &patch, &[u]);
        let d = s.notes.iter().find(|n| n.kind == "Decision").unwrap();
        assert!(d.evidence_curated);
        assert_eq!(frames(&s, d), vec!["hero", "footer"]);
    }
    #[test]
    fn an_unfocused_later_answer_updates_the_same_question() {
        let mut s = Session::default();
        s.add_note(
            "Which button?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let q = s.notes[0].id.clone();
        s.add_note(
            "Keep the free account button".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let a = s.notes[1].id.clone();
        apply(
            &mut s,
            &json!({"question_answers":[{"question_id":q,"source_note_ids":[a],"answer":"Keep the free account button.","resolved":true}]}),
            &[a.clone()],
        );
        assert_eq!(s.notes[0].text, "Which button?");
        assert!(s.notes[0].resolved);
        assert_eq!(s.notes[0].answer_note_ids, [a]);
        assert_eq!(s.notes[1].in_reply_to, Some(q));
    }
    #[test]
    fn a_later_spoken_revision_updates_the_answer_and_decision_in_place() {
        use serde_json::json;
        let mut s = Session::default();
        s.add_note(
            "Blue or orange?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let q = s.notes[0].id.clone();
        s.add_note(
            "Blue, let's go with that.".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let first = s.notes[1].id.clone();
        apply(
            &mut s,
            &json!({
                "observations":[{"item_id":null,"text":"Use blue.","kind":"Decision","source_note_ids":[first]}],
                "question_answers":[{"question_id":q,"source_note_ids":[first],"answer":"Blue.","resolved":true}]
            }),
            &[first.clone()],
        );
        let decision = s.notes[2].id.clone();
        s.add_note(
            "Actually, use orange instead.".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let revision = s.notes[3].id.clone();
        // No selected question or reply context is needed to apply a semantically matched revision.
        apply(
            &mut s,
            &json!({
                "observations":[{"item_id":decision,"text":"Use orange.","kind":"Decision","source_note_ids":[revision]}],
                "question_answers":[{"question_id":q,"source_note_ids":[revision],"answer":"Orange.","resolved":true}]
            }),
            &[revision.clone()],
        );
        let restored: Session = serde_json::from_value(serde_json::to_value(&s).unwrap()).unwrap();
        assert_eq!(restored.notes[0].text, "Blue or orange?");
        assert_eq!(restored.notes[0].answer, "Orange.");
        assert!(restored.notes[0].resolved);
        assert_eq!(restored.notes[0].answer_note_ids, [first, revision]);
        assert_eq!(restored.notes[2].id, decision);
        assert_eq!(restored.notes[2].text, "Use orange.");
        assert_eq!(
            restored
                .notes
                .iter()
                .filter(|n| n.kind == "Decision")
                .count(),
            1
        );
        assert_eq!(restored.notes[1].text, "Blue, let's go with that.");
        assert!(!export(&restored).contains("Use blue."));
    }
    #[test]
    fn old_background_text_cannot_resolve_a_question() {
        let mut s = Session::default();
        s.add_note(
            "Which?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let q = s.notes[0].id.clone();
        s.add_note(
            "Old answer".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let old = s.notes[1].id.clone();
        apply(
            &mut s,
            &json!({"question_answers":[{"question_id":q,"source_note_ids":[old],"answer":"Old answer","resolved":true}]}),
            &[],
        );
        assert!(!s.notes[0].resolved);
    }
}

#[cfg(test)]
mod live_collection_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn live_collection_keeps_separate_targets_and_accumulates_selected_evidence() {
        let mut s = Session::default();
        s.add_note(
            "Rename both buttons".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let u = s.notes[0].id.clone();
        for id in ["a", "b"] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                ..Default::default()
            });
        }
        let e = json!([{"note_id":u,"quote":"Rename both buttons","start":0,"end":19}]);
        for (subject, frame) in [("hero", "a"), ("footer", "b")] {
            apply(
                &mut s,
                &json!({"organizer_version":1,"live_collection":true,"evidence_curated":true,
                "observations":[{"action":"create","item_id":null,"text":"Rename the button","kind":"Change","subject":subject,
                "evidence":e,"source_note_ids":[u],"frame_ids":[frame],"frame_id":frame}]}),
                &[u.clone()],
            );
        }
        assert_eq!(s.notes.iter().filter(|n| n.author == "Agent").count(), 2);
        let id = s.notes[1].id.clone();
        let version = s.notes[1].updated_at_ms;
        apply(
            &mut s,
            &json!({"organizer_version":1,"live_collection":true,"evidence_curated":true,
            "observations":[{"action":"attach","item_id":id,"text":"Rename the button","kind":"Change","subject":"hero",
            "expected_updated_at_ms":version,"evidence":e,"source_note_ids":[u],"frame_ids":["b"]}]}),
            &[u],
        );
        assert_eq!(s.notes[1].frame_ids, vec!["a".to_string(), "b".to_string()]);
        assert!(!s.notes[1].history.is_empty());
    }
}

#[cfg(test)]
mod final_attachment_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn verified_final_selection_prunes_attachments_without_deleting_captures() {
        let mut s = Session::default();
        s.add_note(
            "Rename button".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let u = s.notes[0].id.clone();
        s.add_note(
            "Rename button".into(),
            "Change".into(),
            "Agent",
            Some("old"),
            Some([0.1, 0.2]),
            "test",
        );
        let id = s.notes[1].id.clone();
        let version = s.notes[1].updated_at_ms;
        s.notes[1].frame_ids = vec!["old".into(), "best".into()];
        for id in ["old", "best"] {
            s.captures.push(crate::model::Capture {
                id: id.into(),
                ..Default::default()
            });
        }
        let patch = json!({"evidence_curated":true,"verification":{"version":1,"approved":true,"ledger":{id.clone():version},"sources":{u.clone():"Rename button"}},
            "groups":[{"keep_id":id,"merge_ids":[],"kind":"Change","text":"Rename button","subject":"CTA","expected_versions":{id.clone():version},
            "evidence":[{"note_id":u,"quote":"Rename button","start":0,"end":13}],"frame_ids":["best"]}],"retire":[]});
        assert!(reconcile(&mut s, &patch));
        assert_eq!(s.notes[1].frame_ids, vec!["best".to_string()]);
        assert_eq!(s.notes[1].frame_id.as_deref(), Some("best"));
        assert_eq!(s.notes[1].point, None);
        assert_eq!(s.captures.len(), 2);
        assert!(!s.notes[1].history.is_empty());
    }
}
