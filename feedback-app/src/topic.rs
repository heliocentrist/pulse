//! Independent topic and completed-speech conversation workers. No shared in-flight queue.
use crate::{
    model::{now, Session},
    platform, Message,
};
use eframe::egui;
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

#[derive(Clone, Default)]
pub struct Bubble {
    pub id: u64,
    pub title: String,
    pub detail: String,
}

#[derive(Default)]
pub struct Tracker {
    conversation_only: bool,
    dialogue: Option<Box<Tracker>>,
    pending_questions: VecDeque<Value>,
    queued_context: Vec<Value>,
    pub bubble: Bubble,
    pub updated_questions: Vec<String>,
    pub navigation_requests: Vec<Value>,
    pub finishing: bool,
    hint_sequence: u64,
    worker: Option<mpsc::Sender<Value>>,
    flight: Option<Flight>,
    last_dispatch: Option<Instant>,
    last_label_at: Option<Instant>,
    last_key: String,
    last_final_sent: usize,
    last_final_applied: usize,
    sequence: u64,
    pub error: Option<String>,
    disabled: bool,
    started_at_ms: u64,
}
struct Flight {
    id: u64,
    key: String,
    epoch: u64,
    count: usize,
    partial: String,
    at: Instant,
    packet: Value,
}

fn key(s: &Session, partial: &str, revision: u64) -> String {
    format!("{}:{revision}:{partial}", s.transcript.len())
}

/// A topic is a provisional orientation cue, never an accepted edit or answer.
/// New ASR fragments need not invalidate a one-second-old label. Keep session,
/// source-rewrite and short age guards; question/answer validation stays strict.
pub fn fresh_topic_result(session: &Session, packet: &Value, count: usize, age_ms: u64) -> bool {
    if age_ms > 4000 || session.transcript.len() < count {
        return false;
    }
    packet["speech"]
        .as_array()
        .into_iter()
        .flatten()
        .all(|sent| {
            sent["id"].as_str().is_none_or(|id| {
                session.transcript.iter().any(|t| {
                    t.note_id.as_deref() == Some(id)
                        && sent["text"].as_str() == Some(t.text.as_str())
                })
            })
        })
}

impl Tracker {
    /// One grounded suggestion; stale or unrelated suggestions must never force a question.
    pub fn offer_hint(
        &mut self,
        session: &Session,
        hints: &Value,
        current: &[String],
        stamp: u64,
        paused: bool,
    ) -> bool {
        if self.conversation_only {
            return false;
        }
        if paused || self.finishing {
            return false;
        }
        let Some(h) = hints.as_array().and_then(|a| a.first()) else {
            return false;
        };
        let ids: Vec<String> = h["source_note_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        let triggers: Vec<String> = h["trigger_note_ids"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|i| i.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_else(|| ids.clone());
        if ids.is_empty()
            || ids.len() > 3
            || triggers.is_empty()
            || triggers
                .iter()
                .any(|id| !current.contains(id) || !ids.contains(id))
            || ids.iter().any(|id| {
                !session
                    .notes
                    .iter()
                    .any(|n| &n.id == id && n.author == "You")
            })
        {
            return false;
        }
        let at = triggers
            .iter()
            .filter_map(|id| {
                session
                    .transcript
                    .iter()
                    .find(|t| t.note_id.as_ref() == Some(id))
                    .map(|t| t.ended_at_ms)
            })
            .max()
            .unwrap_or(0);
        if at == 0 || stamp < at || stamp - at > 120000 {
            return false;
        }
        let question = h["question"].as_str().unwrap_or("");
        let subject = h["subject"].as_str().unwrap_or("");
        if question.trim().is_empty()
            || question.chars().count() > 240
            || subject.chars().count() > 100
        {
            return false;
        }
        if session
            .notes
            .iter()
            .any(|q| q.kind == "Question" && !q.archived && q.text.eq_ignore_ascii_case(question))
        {
            return false;
        }
        // Bind to saved words, not a model-authored quotation.
        let words = ids
            .iter()
            .filter_map(|id| {
                session
                    .notes
                    .iter()
                    .find(|n| &n.id == id && n.author == "You")
            })
            .map(|n| n.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        if words.is_empty() {
            return false;
        }
        self.hint_sequence += 1;
        if self.pending_questions.len() >= 3
            || self.pending_questions.iter().any(|q| {
                q["question"]
                    .as_str()
                    .is_some_and(|text| text.eq_ignore_ascii_case(question))
            })
        {
            return false;
        }
        self.pending_questions.push_back(
            json!({"id":self.hint_sequence,"question":question,"subject":subject,
            "question_type":h["question_type"],"source_note_ids":ids,"trigger_note_ids":triggers,"source_at_ms":at}),
        );
        true
    }

    pub fn queued_clarifications(&self) -> Vec<Value> {
        self.pending_questions.iter().cloned().collect()
    }

    /// Only this queue publishes questions. Fast workers can only name topics or match answers.
    pub fn publish_question(
        &mut self,
        session: &mut Session,
        quiet: bool,
        paused: bool,
        folder: &Path,
    ) -> bool {
        if self.conversation_only || self.finishing || paused || !quiet {
            return false;
        }
        let stamp = now();
        while let Some(candidate) = self.pending_questions.pop_front() {
            if stamp.saturating_sub(candidate["source_at_ms"].as_u64().unwrap_or(0)) > 120000 {
                continue;
            }
            let question = candidate["question"].as_str().unwrap_or("");
            let subject = candidate["subject"].as_str().unwrap_or("");
            let normalize = |text: &str| {
                text.chars()
                    .filter(|c| c.is_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect::<String>()
            };
            if session.notes.iter().any(|q| {
                q.kind == "Question"
                    && q.author == "Agent"
                    && !q.archived
                    && (normalize(&q.text) == normalize(question)
                        || (!q.resolved && q.subject.eq_ignore_ascii_case(subject)))
            }) {
                continue;
            }
            let ids: Vec<String> = candidate["source_note_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect();
            let frame = ids.iter().find_map(|id| {
                session
                    .notes
                    .iter()
                    .find(|n| &n.id == id)
                    .and_then(|n| n.frame_id.clone())
            });
            session.add_note(
                question.into(),
                "Question".into(),
                "Agent",
                frame.as_deref(),
                None,
                "Organizer clarification",
            );
            let note = session.notes.last_mut().unwrap();
            note.subject = subject.into();
            note.question_type = candidate["question_type"]
                .as_str()
                .unwrap_or("clarification")
                .into();
            note.source_note_ids = ids;
            let published_id = note.id.clone();
            session.review_events.push(crate::model::ReviewEvent {
                at_ms: stamp,
                kind: "question".into(),
                text: question.into(),
                related_id: Some(published_id.clone()),
            });
            let note = session.notes.iter().find(|n| n.id == published_id).unwrap();
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder.join("organizer-question-events.jsonl"))
            {
                let _ = writeln!(
                    file,
                    "{}",
                    json!({"at_ms":stamp,"question_id":note.id,"source_to_question_ms":stamp.saturating_sub(candidate["source_at_ms"].as_u64().unwrap_or(stamp)),"candidate":candidate})
                );
            }
            return true;
        }
        false
    }

    pub fn pending_final(&self, session: &Session) -> bool {
        if !self.conversation_only {
            return self
                .dialogue
                .as_ref()
                .is_some_and(|d| d.pending_final(session));
        }
        !self.disabled
            && self.worker.is_some()
            && self.error.is_none()
            && (self.flight.is_some()
                || (self.last_final_applied < session.transcript.len()
                    && session
                        .transcript
                        .last()
                        .is_some_and(|t| t.at_ms >= self.started_at_ms)))
    }
    pub fn start(&mut self, project: &Path, tx: mpsc::Sender<Message>, ctx: egui::Context) {
        self.finishing = false;
        self.started_at_ms = now();
        if !self.conversation_only {
            let dialogue = self.dialogue.get_or_insert_with(|| {
                Box::new(Tracker {
                    conversation_only: true,
                    ..Default::default()
                })
            });
            dialogue.start(project, tx.clone(), ctx.clone());
        }
        if self.worker.is_some() {
            return;
        }
        self.worker = Some(worker(project.to_owned(), tx, ctx, self.conversation_only));
    }
    pub fn tick(
        &mut self,
        session: &Session,
        partial: &str,
        revision: u64,
        epoch: u64,
        speaking: bool,
        folder: &Path,
    ) {
        if !self.conversation_only
            && self
                .last_label_at
                .is_some_and(|at| at.elapsed() > Duration::from_secs(20))
        {
            self.bubble = Bubble::default();
            self.last_label_at = None;
        }
        if !self.conversation_only {
            let queued = self.queued_clarifications();
            if let Some(d) = self.dialogue.as_mut() {
                d.queued_context = queued;
                d.finishing = self.finishing;
                d.bubble = self.bubble.clone(); // A hint only; dialogue never owns the topic bubble.
                d.tick(session, partial, revision, epoch, speaking, folder);
            }
        } else if !partial.is_empty() || speaking {
            return; // Completed speech only; no paid call for partials.
        }
        if self.disabled || self.flight.is_some() {
            return;
        }
        let at = Instant::now();
        let stamp = now();
        let open_question = session
            .notes
            .iter()
            .any(|n| n.author == "Agent" && n.kind == "Question" && !n.archived && !n.resolved);
        let cadence = if self.conversation_only && (open_question || !crate::guided_review::scoped_scripts(&session.review_plan).is_empty()) {
            1500
        } else {
            7000
        };
        if self
            .last_dispatch
            .is_some_and(|last| at.duration_since(last) < Duration::from_millis(cadence))
        {
            return;
        }
        let next = key(session, partial, revision);
        if next == self.last_key {
            return;
        }
        let recent = session.transcript.last().is_some_and(|t| {
            t.at_ms >= self.started_at_ms && stamp.saturating_sub(t.ended_at_ms) < 30000
        });
        if partial.is_empty() && (!recent || speaking) {
            return;
        }
        if !partial.is_empty() && partial.split_whitespace().count() < 6 {
            return;
        }
        // Final text has already passed ASR endpointing. Wait briefly for coalesced finals.
        if partial.is_empty()
            && session.transcript.last().is_some_and(|t| {
                stamp.saturating_sub(t.at_ms) < if self.conversation_only { 400 } else { 500 }
            })
        {
            return;
        }
        let Some(worker) = &self.worker else {
            return;
        };
        let questions: Vec<_> = session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && n.kind == "Question" && !n.archived)
            .rev()
            .take(if self.conversation_only { usize::MAX } else { 0 })
            .map(|n| json!({"id":n.id,"text":n.text,"answer":n.answer,"resolved":n.resolved,
                "asked_at_ms":n.at_ms,"updated_at_ms":n.updated_at_ms,"subject":n.subject,"question_type":n.question_type,
                "decision_item_id":n.decision_item_id,
                "decision_updated_at_ms":n.decision_item_id.as_ref().and_then(|id|session.notes.iter().find(|d|&d.id==id)).map(|d|d.updated_at_ms)}))
            .collect();
        let mut speech: Vec<_> = session
            .transcript
            .iter()
            .rev()
            .take(if self.conversation_only {
                session
                    .transcript
                    .len()
                    .saturating_sub(self.last_final_applied)
                    + 4
            } else {
                12
            })
            .map(|t| json!({"id":t.note_id,"text":t.text,"started_at_ms":t.started_at_ms,"ended_at_ms":t.ended_at_ms}))
            .collect();
        speech.reverse();
        let fresh: Vec<_> = session
            .transcript
            .iter()
            .skip(self.last_final_applied)
            .filter_map(|t| t.note_id.clone())
            .collect();
        let scene = if self.conversation_only {
            session
                .transcript
                .last()
                .and_then(|t| t.frame_id.as_ref().or(t.visual_frames.last()))
                .and_then(|id| session.captures.iter().find(|c| &c.id == id))
                .map(|c| json!({"frame_id":c.id,"window":c.window}))
        } else {
            None
        };
        // Question frequency is conversational guidance, never a time/count quota.
        // Avoid proposing another question while one is still queued for display.
        let questions_permitted = self.queued_context.is_empty();
        let mut packet = json!({"session_started_at_ms":session.started_at_ms,"at_ms":stamp,"speech":speech,"partial":partial,
            "current":{"title":self.bubble.title,"detail":self.bubble.detail},
            "questions":questions,"fresh_speech_ids":fresh,"questions_permitted":questions_permitted,
            "queued_clarifications":self.queued_context,
            "focus":session.current_context,"scene":scene,"audit_path":folder.join("model-calls.jsonl")});
        if self.conversation_only {
            packet["guided_review"] = crate::guided_review::navigation_context(session);
            packet["input_revision"] = json!(revision);
        }
        if worker.send(packet.clone()).is_err() {
            self.worker = None;
            return;
        }
        self.sequence += 1;
        self.last_key = next.clone();
        if partial.is_empty() {
            self.last_final_sent = session.transcript.len();
        }
        self.last_dispatch = Some(at);
        self.flight = Some(Flight {
            id: self.sequence,
            key: next,
            epoch,
            count: session.transcript.len(),
            partial: partial.into(),
            at,
            packet,
        });
    }
    pub fn receive(
        &mut self,
        value: Value,
        session: &mut Session,
        partial: &str,
        revision: u64,
        epoch: u64,
        paused: bool,
        folder: &Path,
    ) -> bool {
        if value["_session_started_at_ms"]
            .as_u64()
            .is_some_and(|id| id != session.started_at_ms)
        {
            return false;
        }
        if value["_dialogue"].as_bool() == Some(true) && !self.conversation_only {
            let Some(d) = self.dialogue.as_mut() else {
                return false;
            };
            d.finishing = self.finishing;
            let current: Vec<String> = d
                .flight
                .as_ref()
                .map(|f| {
                    f.packet["fresh_speech_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|i| i.as_str().map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            let eligible = d.flight.as_ref().is_some_and(|f| {
                !paused
                    && epoch == f.epoch
                    && f.partial.is_empty()
                    && f.at.elapsed() < Duration::from_secs(15)
            }) && value.get("error").is_none();
            let hints = value["value"]["clarification_hints"].clone();
            if value["value"]["navigation"].is_object() {
                if let Some(f) = d.flight.as_ref() {
                    let mut nav=value["value"]["navigation"].clone();
                    nav["_eligible"]=json!(eligible && !self.finishing && partial.is_empty()
                        && f.count==session.transcript.len()
                        && f.packet["input_revision"]==revision
                        && f.at.elapsed()<Duration::from_secs(10));
                    nav["_context"]=f.packet["guided_review"].clone();
                    nav["_fresh_ids"]=f.packet["fresh_speech_ids"].clone();
                    nav["_input_revision"]=json!(revision);
                    nav["_epoch"]=json!(epoch);
                    nav["_dispatched_at_ms"]=f.packet["at_ms"].clone();
                    self.navigation_requests.push(nav);
                }
            }
            let changed = d.receive(value, session, partial, revision, epoch, paused, folder);
            self.updated_questions = std::mem::take(&mut d.updated_questions);
            let offered = eligible && self.offer_hint(session, &hints, &current, now(), paused);
            return changed || offered;
        }
        let Some(f) = self.flight.take() else {
            return false;
        };
        let accepted = !paused
            && epoch == f.epoch
            && if self.conversation_only {
                f.at.elapsed() < Duration::from_secs(15)
            } else {
                fresh_topic_result(
                    session,
                    &f.packet,
                    f.count,
                    f.at.elapsed().as_millis() as u64,
                )
            };
        let result = &value["value"];
        self.disabled = result["disabled"].as_bool() == Some(true);
        let error = value["error"].as_str();
        self.error = error.map(str::to_owned);
        // Completed answers are durable evidence, unlike an ephemeral topic label.
        // Continuing to speak need not discard them; pause/epoch/version checks still apply.
        self.updated_questions.clear();
        let answer_allowed = self.conversation_only
            && error.is_none()
            && !paused
            && epoch == f.epoch
            && f.at.elapsed() < Duration::from_secs(if self.conversation_only { 15 } else { 10 })
            && f.partial.is_empty()
            && result["confidence"].as_f64().unwrap_or(0.) >= 0.85;
        if answer_allowed {
            let ids: Vec<String> = f.packet["fresh_speech_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            let patch =
                json!({"organizer_version":1,"question_answers":result["question_answers"]});
            self.updated_questions = crate::brief::apply(session, &patch, &ids);
            for id in &self.updated_questions {
                if let Some(q) = session.notes.iter().find(|q| &q.id == id) {
                    let at = session
                        .transcript
                        .iter()
                        .filter(|t| {
                            t.note_id
                                .as_ref()
                                .is_some_and(|source| q.answer_note_ids.contains(source))
                        })
                        .map(|t| t.ended_at_ms)
                        .max()
                        .unwrap_or_else(now);
                    session.review_events.push(crate::model::ReviewEvent {
                        at_ms: at,
                        kind: if q.resolved { "answer" } else { "revisited" }.into(),
                        text: q.answer.clone(),
                        related_id: Some(q.id.clone()),
                    });
                }
            }
        }
        let changed = !self.updated_questions.is_empty();
        if changed || (accepted && error.is_none() && f.partial.is_empty()) {
            self.last_final_applied = self.last_final_applied.max(f.count);
        }
        let logged = json!({"at_ms":now(),"request":f.packet,"response":value,"accepted":accepted && error.is_none(),
            "applied_answer_ids":self.updated_questions,
            "native_roundtrip_ms":f.at.elapsed().as_millis(),
            "last_final_to_result_ms": session.transcript.last().map(|t|now().saturating_sub(t.ended_at_ms))});
        if let Ok(mut file) =
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(folder.join(if self.conversation_only {
                    "dialogue-events.jsonl"
                } else {
                    "topic-events.jsonl"
                }))
        {
            let _ = writeln!(file, "{logged}");
        }
        if error.is_some() {
            // Recover on the next input, not a paid retry loop while the user is silent.
            return false;
        }
        if !accepted {
            // New text will be coalesced into the next request; never queue old utterances.
            if self.last_key == f.key {
                self.last_key.clear();
            }
            return changed;
        }
        if self.conversation_only {
            return changed;
        }
        if result["confidence"].as_f64().unwrap_or(0.) < 0.65 {
            return false;
        }
        let title = result["title"].as_str().unwrap_or("");
        if result["transition"] == "clear" {
            self.bubble = Bubble::default();
            self.last_label_at = None;
            return changed;
        }
        if title.is_empty() {
            return changed;
        }
        if self.bubble.title.is_empty() || result["transition"] == "switch" {
            self.bubble.id = f.id;
        }
        let topic_changed = self.bubble.title != title;
        if topic_changed {
            session.review_events.push(crate::model::ReviewEvent {
                at_ms: now(),
                kind: "topic".into(),
                text: title.into(),
                related_id: None,
            });
        }
        self.bubble.title = title.into();
        self.bubble.detail = result["detail"].as_str().unwrap_or("").into();
        self.last_label_at = Some(Instant::now());

        changed || topic_changed
    }
}

/// Apply recorded topic packets with the real native acceptance rules. Speech
/// availability is frozen; elapsed time is measured API work plus recorded IPC.
pub fn replay(input: &Path, output: &Path) -> Result<(), String> {
    let data: Value = serde_json::from_slice(&std::fs::read(input).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    let source: Session =
        serde_json::from_value(data["session"].clone()).map_err(|e| e.to_string())?;
    let mut tracker = Tracker::default();
    tracker.bubble.title = data["initial_title"].as_str().unwrap_or("").into();
    let mut rows = vec![];
    for (index, event) in data["events"]
        .as_array()
        .ok_or("Missing events")?
        .iter()
        .enumerate()
    {
        let packet = &event["request"];
        let dispatched = packet["at_ms"].as_u64().ok_or("Missing dispatch time")?;
        let age = event["native_roundtrip_ms"]
            .as_u64()
            .ok_or("Missing elapsed time")?;
        let completed = dispatched + age;
        let mut session = source.clone();
        session.transcript.retain(|t| t.at_ms <= completed);
        session.notes.retain(|n| n.at_ms <= completed);
        let count = source
            .transcript
            .iter()
            .filter(|t| t.at_ms <= dispatched)
            .count();
        tracker.flight = Some(Flight {
            id: index as u64 + 1,
            key: String::new(),
            epoch: 1,
            count,
            partial: packet["partial"].as_str().unwrap_or("").into(),
            at: Instant::now() - Duration::from_millis(age),
            packet: packet.clone(),
        });
        let accepted = fresh_topic_result(&session, packet, count, age);
        let paused = source.ended_at_ms.is_some_and(|end| completed >= end);
        tracker.receive(
            event["response"].clone(),
            &mut session,
            "",
            1,
            1,
            paused,
            output.parent().ok_or("Output parent")?,
        );
        rows.push(json!({"dispatched_at_ms":dispatched,"completed_at_ms":completed,"accepted":accepted && !paused,
            "title":tracker.bubble.title,"candidate":event["response"]["value"]["title"]}));
    }
    std::fs::write(
        output,
        serde_json::to_vec_pretty(&rows).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

fn worker(
    project: PathBuf,
    tx: mpsc::Sender<Message>,
    ctx: egui::Context,
    dialogue: bool,
) -> mpsc::Sender<Value> {
    let (send, recv) = mpsc::channel::<Value>();
    std::thread::spawn(move || {
        // One persistent Python worker. No model request is made before speech arrives.
        let mut process = None;
        for packet in recv {
            if process.is_none() {
                let mut cmd = Command::new(project.join(".venv/Scripts/python.exe"));
                cmd.arg("-u")
                    .arg(project.join(if dialogue {
                        "feedback-app/scripts/review_dialogue.py"
                    } else {
                        "feedback-app/scripts/topic_detector.py"
                    }))
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                platform::no_console(&mut cmd);
                if let Ok(mut child) = cmd.spawn() {
                    let input = child.stdin.take().unwrap();
                    let output = child.stdout.take().unwrap();
                    let (out_tx, out_rx) = mpsc::channel();
                    std::thread::spawn(move || {
                        for line in BufReader::new(output).lines().map_while(Result::ok) {
                            if let Ok(v) = serde_json::from_str::<Value>(&line) {
                                if v["type"] == "topic_result" && out_tx.send(v).is_err() {
                                    break;
                                }
                            }
                        }
                    });
                    process = Some((child, input, out_rx));
                }
            }
            let mut response = None;
            if let Some((_, input, output)) = process.as_mut() {
                if writeln!(input, "{packet}")
                    .and_then(|_| input.flush())
                    .is_ok()
                {
                    let codex=std::fs::read(project.join(".pulse/review-settings.json")).ok()
                        .and_then(|b|serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v|v["backend"]=="codex");
                    response = output.recv_timeout(Duration::from_secs(if codex {45}else{12})).ok();
                }
            }
            if response.is_none() {
                if let Some((mut child, _, _)) = process.take() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
            if tx
                .send(Message::Topic({
                    let mut value = response
                        .unwrap_or_else(|| json!({"error":"Conversation connection unavailable"}));
                    value["_dialogue"] = json!(dialogue);
                    value["_session_started_at_ms"] = packet["session_started_at_ms"].clone();
                    value
                }))
                .is_err()
            {
                break;
            }
            ctx.request_repaint();
        }
        if let Some((mut child, _, _)) = process {
            let _ = child.kill();
            let _ = child.wait();
        }
    });
    send
}

/// A fast question may have arrived after the organizer took its snapshot.
/// Preserve all changes/answers but don't present a second concurrent new question.
pub fn avoid_competing_question(value: &mut Value, session: &Session) {
    let open = session.notes.iter().any(|n| {
        (n.source == "Live topic clarification" || n.source == "Organizer clarification")
            && !n.resolved
            && !n.archived
            && now().saturating_sub(n.at_ms) < 20000
    });
    if !open {
        return;
    }
    if let Some(items) = value["observations"].as_array_mut() {
        items.retain(|n| n["kind"] != "Question" || n["item_id"].as_str().is_some());
    }
    if value["intervention"] == "question" {
        value["intervention"] = json!("none");
        value["message"] = json!("");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn topic_waits_for_context_and_silence_never_dispatches() {
        let (send, recv) = mpsc::channel();
        let mut tracker = Tracker {
            worker: Some(send),
            last_dispatch: Some(Instant::now()),
            ..Default::default()
        };
        let mut session = Session::default();
        tracker.tick(&session, "", 1, 1, false, Path::new("Z:/absent"));
        assert!(recv.try_recv().is_err());
        session.transcript.push(crate::model::Transcript {
            at_ms: now() - 500,
            started_at_ms: now() - 3000,
            ended_at_ms: now() - 500,
            note_id: Some("source".into()),
            text: "We only need one of these two buttons.".into(),
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
            words: vec![],
            visual_frames: vec![],
        });
        tracker.last_dispatch = Some(Instant::now() - Duration::from_secs(8));
        tracker.tick(&session, "", 1, 1, false, Path::new("Z:/absent"));
        assert!(recv.try_recv().is_ok());
        assert!(tracker.flight.is_some());
        tracker.tick(&session, "", 1, 1, false, Path::new("Z:/absent"));
        assert!(recv.try_recv().is_err()); // Never queue behind an in-flight request.
    }
    #[test]
    fn provisional_topic_survives_appended_speech_but_not_rewritten_sources_or_old_responses() {
        let mut s = Session::default();
        s.transcript.push(crate::model::Transcript {
            note_id: Some("a".into()),
            text: "Review the requirements".into(),
            at_ms: 100,
            started_at_ms: 0,
            ended_at_ms: 90,
            words: vec![],
            visual_frames: vec![],
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
        });
        let packet = json!({"speech":[{"id":"a","text":"Review the requirements"}]});
        let mut newer = s.transcript[0].clone();
        newer.note_id = Some("b".into());
        newer.text = "Now build it".into();
        s.transcript.push(newer);
        assert!(fresh_topic_result(&s, &packet, 1, 1200));
        assert!(!fresh_topic_result(&s, &packet, 1, 5000));
        assert!(!fresh_topic_result(&s, &packet, 3, 1200));
        s.transcript[0].text = "Actually cancel this".into();
        assert!(!fresh_topic_result(&s, &packet, 1, 1200));
    }
    #[test]
    fn silence_clears_an_unsupported_label_without_a_model_call() {
        let (tx, rx) = mpsc::channel();
        let mut tracker = Tracker {
            worker: Some(tx),
            last_label_at: Some(Instant::now() - Duration::from_secs(21)),
            bubble: Bubble {
                id: 1,
                title: "Old concern".into(),
                detail: String::new(),
            },
            ..Default::default()
        };
        tracker.tick(&Session::default(), "", 0, 0, false, Path::new("Z:/absent"));
        assert!(tracker.bubble.title.is_empty());
        assert!(rx.try_recv().is_err());
    }
    #[test]
    #[cfg(feature="guided-review")]
    fn navigation_results_keep_independent_freshness_guards_without_changing_answer_rules() {
        for guard in 0..7 {
            let mut session=Session::default();
            session.transcript.push(crate::model::Transcript{note_id:Some("u".into()),text:"Show me the next thing.".into(),
                at_ms:now(),started_at_ms:now(),ended_at_ms:now(),in_reply_to:None,frame_id:None,confidence:1.,words:vec![],visual_frames:vec![]});
            let packet=json!({"speech":[{"id":"u","text":"Show me the next thing."}],"fresh_speech_ids":["u"],
                "guided_review":{"revision":0},"input_revision":2,"at_ms":now()});
            let flight=Flight{id:1,key:String::new(),epoch:7,count:1,partial:String::new(),at:Instant::now(),packet};
            let mut tracker=Tracker{dialogue:Some(Box::new(Tracker{conversation_only:true,flight:Some(flight),..Default::default()})),
                finishing:guard==6,..Default::default()};
            if guard==5{session.transcript.push(session.transcript[0].clone());}
            tracker.receive(json!({"_dialogue":true,"value":{"navigation":{"action":"next","target_id":null,"note_id":"u","quote":"Show me the next thing."},
                "question_answers":[],"clarification_hints":[],"confidence":1.}}),&mut session,
                if guard==3{"Actually wait"}else{""},if guard==4{3}else{2},if guard==2{8}else{7},guard==1,Path::new("Z:/absent"));
            assert_eq!(tracker.navigation_requests.len(),1);
            assert_eq!(tracker.navigation_requests[0]["_eligible"],guard==0,"guard {guard}");
            assert_eq!(tracker.navigation_requests[0]["_fresh_ids"],json!(["u"]));
        }
    }
    #[test]
    fn dialogue_dispatches_while_topic_request_is_in_flight_but_never_on_partials() {
        let (topic_tx, topic_rx) = mpsc::channel();
        let (qa_tx, qa_rx) = mpsc::channel();
        let mut tracker = pending();
        tracker.conversation_only = false;
        tracker.worker = Some(topic_tx);
        tracker.dialogue = Some(Box::new(Tracker {
            conversation_only: true,
            worker: Some(qa_tx),
            ..Default::default()
        }));
        let mut session = Session::default();
        session.transcript.push(crate::model::Transcript {
            at_ms: now() - 1200,
            started_at_ms: now() - 3000,
            ended_at_ms: now() - 1300,
            note_id: Some("fresh".into()),
            text: "Keep the bottom button.".into(),
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
            words: vec![],
            visual_frames: vec![],
        });
        tracker.tick(
            &session,
            "still speaking",
            1,
            1,
            true,
            Path::new("Z:/absent"),
        );
        assert!(qa_rx.try_recv().is_err());
        tracker.tick(&session, "", 1, 1, false, Path::new("Z:/absent"));
        assert!(qa_rx.try_recv().is_ok());
        assert!(topic_rx.try_recv().is_err()); // Independent of the busy topic worker.
    }

    #[test]
    fn topic_role_cannot_mutate_question_ledger() {
        let mut tracker = pending();
        tracker.conversation_only = false;
        let mut session = Session::default();
        assert!(tracker.receive(
            reply(),
            &mut session,
            "",
            1,
            1,
            false,
            Path::new("Z:/absent")
        ));
        assert!(session.notes.is_empty());
        assert_eq!(session.review_events[0].kind, "topic");
    }
    #[test]
    fn previous_review_reply_does_not_consume_the_new_review_flight() {
        let mut t = pending();
        let mut s = Session::default();
        let mut old = reply();
        old["_session_started_at_ms"] = json!(s.started_at_ms - 1);
        assert!(!t.receive(old, &mut s, "", 1, 1, false, Path::new("Z:/absent")));
        assert!(t.flight.is_some());
        assert!(s.review_events.is_empty());
    }
    fn pending() -> Tracker {
        Tracker {
            conversation_only: true,
            flight: Some(Flight {
                id: 1,
                key: "test".into(),
                epoch: 1,
                count: 0,
                partial: String::new(),
                at: Instant::now(),
                packet: json!({}),
            }),
            ..Default::default()
        }
    }
    fn reply() -> Value {
        json!({"value":{"confidence":0.96,"transition":"switch","title":"Hero buttons",
            "detail":"Considering one action.","question":"Which button should stay?"}})
    }
    #[test]
    fn pause_or_new_speech_cannot_create_a_question() {
        let mut s = Session::default();
        assert!(!pending().receive(reply(), &mut s, "", 1, 1, true, Path::new("Z:/absent")));
        assert!(!pending().receive(reply(), &mut s, "", 2, 1, false, Path::new("Z:/absent")));
        assert!(s.notes.is_empty());
    }
    #[test]
    fn fast_answer_updates_original_question_and_rejects_stale_revision() {
        let mut s = Session::default();
        s.add_note(
            "Which button?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "Live topic clarification",
        );
        let q = s.notes[0].id.clone();
        let version = s.notes[0].updated_at_ms;
        s.add_note(
            "Keep the bottom button.".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "speech",
        );
        let u = s.notes[1].id.clone();
        let mut value = reply();
        value["value"]["question_answers"] = json!([{"question_id":q,"answer":"Keep the bottom button.","resolved":true,"source_note_ids":[u],"expected_updated_at_ms":version,
            "evidence":[{"note_id":u,"quote":"Keep the bottom button.","start":0,"end":23}],"decision":null}]);
        let mut tracker = pending();
        tracker.flight.as_mut().unwrap().packet = json!({"fresh_speech_ids":[u]});
        assert!(tracker.receive(
            value.clone(),
            &mut s,
            "And rename it",
            2,
            1,
            false,
            Path::new("Z:/absent")
        ));
        assert_eq!(s.notes[0].id, q);
        assert!(s.notes[0].resolved);
        assert_eq!(s.notes[0].answer, "Keep the bottom button.");
        let mut stale = pending();
        stale.flight.as_mut().unwrap().packet = json!({"fresh_speech_ids":[u]});
        value["value"]["question"] = json!("");
        value["value"]["question_answers"][0]["answer"] = json!("Wrong stale answer");
        assert!(!stale.receive(value, &mut s, "", 1, 1, false, Path::new("Z:/absent")));
        assert_eq!(s.notes[0].answer, "Keep the bottom button.");
    }
}

#[cfg(test)]
mod organizer_question_tests {
    use super::*;
    #[test]
    fn organizer_is_the_only_author_and_waits_for_pause() {
        let mut session = Session::default();
        let stamp = now();
        session.add_note(
            "Change the outdated price".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let id = session.notes[0].id.clone();
        session.transcript.push(crate::model::Transcript {
            at_ms: stamp - 35000,
            started_at_ms: stamp - 36000,
            ended_at_ms: stamp - 35000,
            note_id: Some(id.clone()),
            text: "Change the outdated price".into(),
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
            words: vec![],
            visual_frames: vec![],
        });
        let hints = json!([{"question":"Earlier you said the Solo price was outdated. What should it be?","subject":"Solo price","question_type":"fact","source_note_ids":[id]}]);
        let mut t = Tracker::default();
        assert!(t.offer_hint(&session, &hints, &[id.clone()], stamp, false)); // 35s old is expected.
        assert!(!t.publish_question(&mut session, false, false, Path::new("Z:/absent")));
        assert!(t.publish_question(&mut session, true, false, Path::new("Z:/absent")));
        assert_eq!(session.notes.last().unwrap().kind, "Question");
        assert_eq!(
            session.notes.last().unwrap().source,
            "Organizer clarification"
        );
        assert!(!t.offer_hint(&session, &hints, &[id], stamp, false)); // Never duplicate an asked question.
        assert!(!t.publish_question(&mut session, true, false, Path::new("Z:/absent")));
    }
    #[test]
    fn cross_batch_followup_needs_fresh_trigger_and_waits_for_pause() {
        let mut s = Session::default();
        let stamp = now();
        for (id, text, age) in [
            ("earlier", "There are some more things", 36000),
            ("fresh", "that are missing here", 33000),
        ] {
            s.add_note(text.into(), "Idea".into(), "You", None, None, "test");
            s.notes.last_mut().unwrap().id = id.into();
            s.transcript.push(crate::model::Transcript {
                at_ms: stamp - age,
                started_at_ms: stamp - age - 1000,
                ended_at_ms: stamp - age,
                note_id: Some(id.into()),
                text: text.into(),
                in_reply_to: None,
                frame_id: None,
                confidence: 1.,
                words: vec![],
                visual_frames: vec![],
            });
        }
        let hint = json!([{"question":"What else feels missing?","subject":"Other missing things",
            "question_type":"clarification","source_note_ids":["earlier","fresh"],"trigger_note_ids":["fresh"]}]);
        let mut t = Tracker::default();
        assert!(t.offer_hint(&s, &hint, &["fresh".into()], stamp, false));
        assert!(!t.publish_question(&mut s, false, false, Path::new("Z:/absent")));
        assert!(t.publish_question(&mut s, true, false, Path::new("Z:/absent")));
        assert_eq!(
            s.notes.last().unwrap().source_note_ids,
            ["earlier", "fresh"]
        );
        let mut bad = hint.clone();
        bad[0]["trigger_note_ids"] = json!(["earlier"]);
        assert!(!Tracker::default().offer_hint(&s, &bad, &["fresh".into()], stamp, false));
    }
    #[test]
    fn useful_clarifications_have_no_time_or_count_quota() {
        let mut t = Tracker::default();
        let mut s = Session::default();
        let stamp = now();
        for i in 0..6 {
            s.add_note(
                format!("Previous clarification {i}"),
                "Question".into(),
                "Agent",
                None,
                None,
                "Organizer clarification",
            );
            let n = s.notes.last_mut().unwrap();
            n.at_ms = stamp - 1000 - i * 1000;
            n.resolved = true;
        }
        t.pending_questions.push_back(json!({"question":"Which price did you mean?","subject":"Pricing","source_at_ms":stamp,"source_note_ids":[]}));
        assert!(!t.publish_question(&mut s, false, false, Path::new("Z:/absent")));
        assert!(t.publish_question(&mut s, true, false, Path::new("Z:/absent")));
        assert_eq!(s.notes.len(), 7);
    }

    #[test]
    fn recent_question_history_never_disables_generation() {
        let (send, recv) = mpsc::channel();
        let mut tracker = Tracker {
            conversation_only: true,
            worker: Some(send),
            ..Default::default()
        };
        let mut session = Session::default();
        for i in 0..6 {
            session.add_note(
                format!("Asked question {i}"),
                "Question".into(),
                "Agent",
                None,
                None,
                "test",
            );
            session.notes.last_mut().unwrap().resolved = true;
        }
        session.transcript.push(crate::model::Transcript {
            at_ms: now() - 1200,
            started_at_ms: now() - 3000,
            ended_at_ms: now() - 1300,
            note_id: Some("fresh".into()),
            text: "This section looks sloppy, but I can't explain it yet.".into(),
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
            words: vec![],
            visual_frames: vec![],
        });
        tracker.tick(&session, "", 1, 1, false, Path::new("Z:/absent"));
        let packet = recv.try_recv().unwrap();
        assert_eq!(packet["questions_permitted"], true);
        assert_eq!(packet["questions"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn resolved_questions_are_not_resurrected_by_queued_duplicate() {
        let mut t = Tracker::default();
        t.pending_questions.push_back(json!({"question":"Which button should stay?","subject":"Footer","source_at_ms":now(),"source_note_ids":[]}));
        let mut s = Session::default();
        s.add_note(
            "Which button should stay?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "Organizer clarification",
        );
        s.notes[0].resolved = true;
        s.notes[0].answer = "Bottom".into();
        assert!(!t.publish_question(&mut s, true, false, Path::new("Z:/absent")));
        assert_eq!(s.notes.len(), 1);
    }
    #[test]
    fn only_compact_conversation_result_can_queue_a_question() {
        let mut session = Session::default();
        let stamp = now();
        session.add_note(
            "This CTA is unclear".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        let source = session.notes[0].id.clone();
        session.transcript.push(crate::model::Transcript {
            at_ms: stamp - 2000,
            started_at_ms: stamp - 5000,
            ended_at_ms: stamp - 2000,
            note_id: Some(source.clone()),
            text: "This CTA is unclear".into(),
            in_reply_to: None,
            frame_id: None,
            confidence: 1.,
            words: vec![],
            visual_frames: vec![],
        });
        let mut root = Tracker::default();
        let mut child = Tracker {
            conversation_only: true,
            flight: Some(Flight {
                id: 1,
                key: "test".into(),
                epoch: 3,
                count: 1,
                partial: String::new(),
                at: Instant::now(),
                packet: json!({}),
            }),
            ..Default::default()
        };
        child.flight.as_mut().unwrap().epoch = 3;
        child.flight.as_mut().unwrap().partial.clear();
        child.flight.as_mut().unwrap().packet = json!({"fresh_speech_ids":[source]});
        root.dialogue = Some(Box::new(child));
        let result = json!({"_dialogue":true,"value":{"confidence":1.0,"question_answers":[],
            "clarification_hints":[{"question":"What should visitors understand they'll get?","subject":"CTA",
            "question_type":"clarification","source_note_ids":[source],"trigger_note_ids":[source]}]}});
        assert!(root.receive(
            result,
            &mut session,
            "",
            1,
            3,
            false,
            Path::new("Z:/absent")
        ));
        assert_eq!(root.pending_questions.len(), 1);
        assert!(!root.publish_question(&mut session, false, false, Path::new("Z:/absent")));
        assert!(root.publish_question(&mut session, true, false, Path::new("Z:/absent")));
        assert_eq!(
            session
                .notes
                .iter()
                .filter(|n| n.kind == "Question")
                .count(),
            1
        );
    }
}
