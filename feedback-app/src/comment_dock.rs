//! Persistent brief and a small conversation above the native instrument.
use crate::{
    model::{now, InteractionContext, Note, Session},
    object_ui as o,
};
use eframe::egui::{self, Align2, Color32 as C, Pos2, Rect, Stroke, TextureHandle, Vec2};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pane {
    Understanding,
    Recap,
}
#[derive(Default)]
pub struct Dock {
    pub capture_mode: crate::capture_settings::CaptureMode,
    pub automatic_capture: bool,
    pub activity: crate::partner_state::Activity,
    pub activity_detail: String,
    pub can_retry: bool,
    pub finishing: bool,
    pub can_new_review: bool,
    pub preview: String,
    pub topic: crate::topic::Bubble,
    pub partial: String,
    pub has_question: bool,
    pub placement: Option<crate::companion_position::Placement>,
    dragging: Option<crate::companion_position::Drag>,
    pub active: Option<Pane>,
    pub expanded: bool,
    pub transcript_tab: bool,
    pub all_transcript_screens: bool,
    focused: Option<String>,
    pub reduce_motion: bool,
    receipt: Option<Receipt>,
    last_clock: Option<Instant>,
    pub regions: Vec<Rect>,
    pub levels: [f32; 6],
    pub evidence: Option<TextureHandle>,
    pub thumbnails: HashMap<String, TextureHandle>,
    dismissed: HashSet<String>,
    bubble_history: HashMap<String, Bubble>,
    bubble_motion: HashMap<String, crate::panel_motion::PanelMotion>,
    chat_clock: HashMap<String, (String, Instant)>,
    panel_motion: crate::panel_motion::PanelMotion,
}
struct Receipt {
    frame: String,
    texture: TextureHandle,
    at: Instant,
    manual: bool,
    from: Option<Rect>,
}
#[derive(Default)]
pub struct Outcome {
    pub settings: bool,
    pub capture_mode: Option<crate::capture_settings::CaptureMode>,
    pub automatic_capture: Option<bool>,
    pub changed: bool,
    pub ask: bool,
    pub show_frame: Option<String>,
    pub listen: bool,
    pub reply_note: Option<String>,
    pub toggle_pause: bool,
    pub end: bool,
    pub new_review: bool,
    pub workspace: bool,
    pub capture: bool,
}
#[derive(Clone)]
struct Bubble {
    id: String,
    text: String,
    at: u64,
    question: bool,
}
fn items(session: &Session) -> Vec<Note> {
    let mut notes: Vec<_> = session
        .notes
        .iter()
        .filter(|n| n.author == "Agent" && !n.archived)
        .cloned()
        .collect();
    notes.sort_by_key(|n| crate::brief::source_time(session, n));
    notes
}
fn brief_items(session: &Session) -> Vec<Note> {
    if session.live_topics.is_empty() {
        return items(session);
    }
    let mut result = vec![];
    for topic in &session.live_topics {
        if let Some(original) = session.notes.iter().find(|n| n.id == topic.id) {
            let mut n = original.clone();
            n.kind = "Theme".into();
            n.text = topic.summary.clone();
            n.subject = topic.title.clone();
            n.frame_ids = topic.frame_ids.clone();
            n.frame_id = n.frame_ids.first().cloned();
            n.evidence_curated = true;
            n.archived = false;
            result.push(n);
        }
    }
    result.extend(
        session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && n.kind == "Question" && !n.archived)
            .cloned(),
    );
    result
}
fn compact_brief_text(session: &Session) -> String {
    brief_items(session)
        .iter()
        .map(|n| {
            if n.kind == "Question" {
                format!(
                    "{}\n{}",
                    n.text,
                    if n.answer.is_empty() {
                        "Open".into()
                    } else {
                        format!(
                            "{}: {}",
                            if n.resolved { "Answered" } else { "So far" },
                            n.answer
                        )
                    }
                )
            } else {
                format!("{}\n{}", n.subject, n.text)
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}
fn question_answer(session: &Session, note: &Note) -> String {
    if !note.answer.is_empty() {
        return note.answer.clone();
    }
    session
        .transcript
        .iter()
        .filter(|t| t.in_reply_to.as_ref() == Some(&note.id))
        .map(|t| t.text.clone())
        .collect::<Vec<_>>()
        .join(" ")
}
impl Dock {
    pub fn refresh_chat(&mut self, session: &Session, at: Instant) {
        // Only meaningful conversational content renews visibility, not evidence attachments.
        for n in session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && (n.kind == "Question" || n.kind == "Decision"))
        {
            let signature = format!("{}|{}|{}", n.text, n.answer, n.resolved);
            let old = self
                .chat_clock
                .entry(n.id.clone())
                .or_insert((signature.clone(), at));
            if old.0 != signature {
                *old = (signature, at);
            }
        }
        for u in session
            .agent_updates
            .iter()
            .filter(|u| matches!(u.kind.as_str(), "answer" | "guide"))
        {
            let old = self
                .chat_clock
                .entry(u.id.clone())
                .or_insert((u.text.clone(), at));
            if old.0 != u.text {
                *old = (u.text.clone(), at);
            }
        }
        if self.active.is_none() {
            let release = self.focused.as_ref().is_some_and(|id| {
                session.notes.iter().any(|n| &n.id == id && n.resolved)
                    || self.chat_clock.get(id).is_some_and(|(_, since)| {
                        at.saturating_duration_since(*since) >= Duration::from_secs(30)
                    })
            });
            if release {
                self.focused = None;
            }
        }
    }
    fn remaining(&self, bubble: &Bubble, session: &Session, at: Instant) -> f32 {
        if bubble.id.starts_with("live-topic-") || bubble.id == "streaming-draft" {
            return 60.;
        }
        let settled = session
            .notes
            .iter()
            .any(|n| n.id == bubble.id && n.resolved);
        let seconds = if settled { 12. } else { 30. };
        self.chat_clock
            .get(&bubble.id)
            .map(|(_, since)| seconds - at.saturating_duration_since(*since).as_secs_f32())
            .unwrap_or(seconds)
    }
    pub fn new(reduce_motion: bool) -> Self {
        Self {
            reduce_motion,
            ..Default::default()
        }
    }
    fn bubbles(&self, session: &Session) -> Vec<Bubble> {
        let mut result: Vec<_> = session
            .agent_updates
            .iter()
            .filter(|u| {
                matches!(u.kind.as_str(), "answer" | "guide" | "capture_status")
                    && !u.text.trim().is_empty()
            })
            .map(|u| Bubble {
                id: u.id.clone(),
                text: u.text.clone(),
                at: u.at_ms,
                question: false,
            })
            .collect();
        result.extend(
            session
                .notes
                .iter()
                .filter(|n| {
                    n.author == "Agent"
                        && !n.archived
                        && (n.kind == "Question" || n.kind == "Decision")
                })
                // A decision that answers a question belongs in that question's bubble.
                // Keep the separate structured Decision in the brief, without repeating it in chat.
                .filter(|n| {
                    n.kind != "Decision"
                        || !session.notes.iter().any(|q| {
                            q.author == "Agent"
                                && q.kind == "Question"
                                && q.resolved
                                && !q.answer_note_ids.is_empty()
                                && q.answer_note_ids
                                    .iter()
                                    .all(|id| n.source_note_ids.contains(id))
                        })
                })
                .map(|n| Bubble {
                    id: n.id.clone(),
                    text: session
                        .agent_updates
                        .iter()
                        .rev()
                        .find(|u| u.item_id.as_ref() == Some(&n.id))
                        .map(|u| u.text.clone())
                        .unwrap_or_else(|| {
                            n.text.trim_start_matches("Decision:").trim().to_owned()
                        }),
                    at: n.updated_at_ms.max(n.at_ms),
                    question: n.kind == "Question",
                }),
        );
        result.retain(|b| {
            !self.dismissed.contains(&b.id) && self.remaining(b, session, Instant::now()) > 0.
        });
        result.sort_by_key(|b| b.at);
        let focused = self
            .focused
            .as_ref()
            .and_then(|id| result.iter().find(|b| &b.id == id))
            .cloned();
        let topic_id = format!("live-topic-{}", self.topic.id);
        let topic_visible = !self.topic.title.is_empty() && !self.dismissed.contains(&topic_id);
        let limit = 3 - usize::from(!self.preview.is_empty()) - usize::from(topic_visible);
        let mut chosen: Vec<_> = result.into_iter().rev().take(limit).collect();
        chosen.reverse();
        if let Some(focused) = focused {
            if !chosen.iter().any(|b| b.id == focused.id) {
                if chosen.len() >= limit {
                    chosen.remove(0);
                }
                chosen.insert(0, focused);
            }
        }
        if !self.preview.is_empty() {
            chosen.push(Bubble {
                id: "streaming-draft".into(),
                text: self.preview.clone(),
                at: 0,
                question: false,
            });
        }
        if topic_visible {
            chosen.push(Bubble {
                id: topic_id,
                text: format!("{}\n{}", self.topic.title, self.topic.detail),
                at: 0,
                question: false,
            });
        }
        chosen
    }
    pub fn question_updated(&mut self, id: &str) {
        // A later spoken answer can revisit a question whose earlier bubble was dismissed.
        self.dismissed.remove(id);
    }
    pub fn panel_height(&self, _: &Session) -> f32 {
        560.
    }
    #[cfg(test)]
    pub fn size(&self, work: Vec2) -> Vec2 {
        if self.active.is_some() {
            Vec2::new(
                (work.x - 54.).clamp(360., 860.),
                (work.y - 54.).clamp(460., 680.),
            )
        } else {
            Vec2::new(o::STRIP.x + 82., 84.)
        }
    }
    pub fn close(&mut self) {
        self.active = None;
        self.focused = None;
        self.expanded = false;
    }
    pub fn open_note(&mut self, id: String, question: bool) {
        self.chat_clock.remove(&id);
        self.dismissed.remove(&id);
        self.focused = Some(id);
        self.active = if question {
            None
        } else {
            Some(Pane::Understanding)
        };
        self.expanded = !question;
    }
    pub fn context(&self, session: &Session) -> Option<InteractionContext> {
        let note = self
            .focused
            .as_ref()
            .and_then(|id| session.notes.iter().find(|n| &n.id == id));
        if self.active.is_none() && note.is_none() {
            return None;
        }
        Some(InteractionContext {
            pane: if note.is_some_and(|n| n.kind == "Question") {
                "Questions"
            } else if self.focused.is_some() {
                "Understanding"
            } else {
                "So far"
            }
            .into(),
            note_id: self.focused.clone(),
            frame_id: note.and_then(|n| n.frame_id.clone()),
        })
    }
    pub fn received(
        &mut self,
        frame: String,
        texture: TextureHandle,
        manual: bool,
        from: Option<Rect>,
    ) {
        self.receipt = Some(Receipt {
            frame,
            texture,
            at: Instant::now(),
            manual,
            from,
        });
    }
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        session: &mut Session,
        busy: bool,
        enabled: bool,
        listening: bool,
        bottom: f32,
    ) -> Outcome {
        let mut outcome = Outcome::default();
        ctx.data_mut(|data| data.remove::<Vec<Rect>>(egui::Id::new("object-tooltip-regions")));
        let screen = ctx.screen_rect();
        let strip = self.placement.map(|p| p.strip).unwrap_or_else(|| {
            Rect::from_min_size(
                Pos2::new(
                    screen.right() - o::STRIP.x - 18.,
                    screen.bottom() - bottom - 44.,
                ),
                o::STRIP,
            )
        });
        self.regions = vec![strip.expand(10.)];
        let current = Instant::now();
        if let Some(at) = self.last_clock {
            if enabled && listening {
                let old = session.active_duration_ms / 1000;
                session.active_duration_ms +=
                    current.saturating_duration_since(at).as_millis() as u64;
                if old != session.active_duration_ms / 1000 {
                    outcome.changed = true;
                }
            }
        }
        self.last_clock = Some(current);
        let finished = session.ended_at_ms.is_some();
        let ready = !finished && !crate::report_view::has_started(session) && !enabled;
        let duration = if ready {
            "Ready".into()
        } else {
            o::timestamp(session.active_duration_ms, 0)
        };
        egui::Area::new(egui::Id::new("object-strip"))
            .fixed_pos(strip.min)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_min_size(strip.size());
                let p = ui.painter();
                o::metal(p, strip, 6.);
                p.line_segment(
                    [
                        strip.left_top() + Vec2::new(-1., 14.),
                        strip.left_top() + Vec2::new(-1., 29.),
                    ],
                    Stroke::new(2_f32, C::from_rgb(247, 117, 24)),
                );
                for (i, level) in self.levels.iter().enumerate() {
                    let h = if !enabled || !listening {
                        2.
                    } else {
                        (2. + level.clamp(0., 1.) * 14.).max(2.)
                    };
                    let center = strip.left_center() + Vec2::new(13. + i as f32 * 4., 0.);
                    p.rect_filled(
                        Rect::from_center_size(center, Vec2::new(2., h)),
                        1.,
                        if enabled && listening {
                            C::from_rgb(247, 117, 24)
                        } else {
                            C::from_rgb(151, 153, 158)
                        },
                    );
                }
                let drag_rect = Rect::from_min_size(strip.min, Vec2::new(86., 44.));
                let handle = ui.interact(
                    drag_rect,
                    ui.id().with("move-companion"),
                    egui::Sense::drag(),
                );
                if handle.drag_started() {
                    if let Some(placement) = self.placement {
                        if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                            self.dragging = Some(crate::companion_position::Drag {
                                pointer: placement.window.min + origin.to_vec2(),
                                anchor: placement.anchor,
                            });
                        }
                    }
                }
                if let Some(drag) = self.dragging {
                    if let Some(pointer) = crate::platform::cursor_in_points(ctx.pixels_per_point())
                    {
                        let desired = drag.at(pointer);
                        let [left, top, right, bottom] = crate::platform::desktop_work_area();
                        let work =
                            Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom));
                        let anchor = crate::companion_position::layout(
                            work,
                            Some([desired.x, desired.y]),
                            false,
                            false,
                            0.,
                        )
                        .anchor;
                        session.companion_anchor = Some([anchor.x, anchor.y]);
                    }
                    ctx.request_repaint();
                    if !ui.input(|i| i.pointer.primary_down()) {
                        self.dragging = None;
                        outcome.changed = true;
                    }
                }
                handle
                    .on_hover_cursor(if self.dragging.is_some() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    })
                    .on_hover_ui(|ui| {
                        ui.label(if enabled && listening {
                            "Listening · Drag to move"
                        } else {
                            "Paused · Drag to move"
                        });
                        // The transparent HWND is clipped to visible UI. Include the
                        // tooltip's frame as well as the strip, without resizing it.
                        self.regions.push(ui.min_rect().expand(8.));
                    });
                ui.painter().text(
                    strip.min + Vec2::new(44., 22.),
                    Align2::LEFT_CENTER,
                    &duration,
                    o::display(12.),
                    C::from_rgb(72, 74, 79),
                );
                let mic =
                    Rect::from_center_size(strip.min + Vec2::new(104., 22.), Vec2::splat(32.));
                let mic_label = if self.finishing {
                    "Finishing review"
                } else if finished {
                    "Open finished review"
                } else if ready {
                    "Start review"
                } else if enabled {
                    "Pause review"
                } else {
                    "Resume review"
                };
                if o::microphone_named(ui, mic, !enabled || !listening, mic_label).clicked() {
                    if finished {
                        outcome.workspace = true;
                    } else if !self.finishing {
                        outcome.toggle_pause = true;
                    }
                }
                self.paint_activity(ui, strip, &mut outcome);
                let folder = Rect::from_min_max(
                    Pos2::new(strip.left() + 139., strip.top() + 1.),
                    Pos2::new(strip.left() + 181., strip.bottom() - 1.),
                );
                let filing = self
                    .receipt
                    .as_ref()
                    .map(|r| r.at.elapsed().as_secs_f32() > if r.manual { 2.6 } else { 1.8 })
                    .unwrap_or(false);
                let response = o::folder(ui, folder, self.active.is_some(), filing);
                if self.has_question {
                    ui.painter().circle_filled(
                        folder.right_top() + Vec2::new(-9., 8.),
                        2.5,
                        C::from_rgb(191, 111, 47),
                    );
                }
                if response.clicked() && finished {
                    outcome.workspace = true;
                } else if response.clicked() {
                    if self.active.is_some() {
                        self.close()
                    } else {
                        self.active = Some(Pane::Recap);
                        self.expanded = true;
                        self.focused = None
                    }
                }
                let finish_rect = Rect::from_min_max(
                    Pos2::new(strip.left() + 183., strip.top() + 1.),
                    Pos2::new(strip.left() + 225., strip.bottom() - 1.),
                );
                let can_finish = !self.finishing && (!finished || self.can_new_review) && !ready;
                let label = if self.finishing {
                    "Finishing your brief"
                } else if finished {
                    "New review — previous review stays saved"
                } else {
                    "Stop review"
                };
                let finish = o::icon_segment(
                    ui,
                    finish_rect,
                    "finish-review",
                    label,
                    if finished && !self.finishing {
                        o::Icon::Plus
                    } else {
                        o::Icon::Stop
                    },
                    false,
                    can_finish,
                );
                if finish.clicked() && can_finish {
                    if finished {
                        outcome.new_review = true;
                    } else {
                        outcome.end = true;
                    }
                }
                if response.secondary_clicked() {
                    match crate::platform::dock_menu(self.capture_mode, self.automatic_capture) {
                        1 => outcome.capture = true,
                        2 => outcome.workspace = true,
                        3 => outcome.end = true,
                        13 => outcome.settings = true,
                        10 => {
                            outcome.capture_mode =
                                Some(crate::capture_settings::CaptureMode::FullScreen)
                        }
                        11 => {
                            outcome.capture_mode =
                                Some(crate::capture_settings::CaptureMode::ActiveWindow)
                        }
                        12 => outcome.automatic_capture = Some(!self.automatic_capture),
                        _ => {}
                    }
                }
            });
        self.paint_receipt(ctx, strip, &mut outcome);
        if let Some(panel) = self.placement.and_then(|p| p.panel) {
            let time = ctx.input(|i| i.time);
            let frame =
                self.panel_motion
                    .sample(time, self.active.map(|_| panel), self.reduce_motion);
            if let Some(frame) = frame {
                self.bubble_history.clear();
                self.bubble_motion.clear();
                self.regions.push(frame.reserve.expand(12.));
                let below = panel.top() > strip.bottom();
                let r = frame.rect.translate(Vec2::new(
                    0.,
                    (if below { -10. } else { 10. }) * (1. - frame.opacity),
                ));
                self.panel(
                    ctx,
                    r,
                    frame.opacity,
                    session,
                    busy,
                    listening,
                    &mut outcome,
                );
                if frame.moving {
                    ctx.request_repaint_after(Duration::from_millis(16));
                }
            } else {
                self.chat(ctx, panel, session, busy, listening, &mut outcome);
            }
        }
        self.regions.extend(
            ctx.data(|d| d.get_temp::<Vec<Rect>>(egui::Id::new("object-tooltip-regions")))
                .unwrap_or_default(),
        );
        if session.set_context(self.context(session), now()) {
            outcome.changed = true;
        }
        outcome
    }
    fn paint_activity(&mut self, ui: &mut egui::Ui, strip: Rect, out: &mut Outcome) {
        use crate::partner_state::Activity as A;
        let center = strip.min + Vec2::new(129., 22.);
        let rect = Rect::from_center_size(center, Vec2::new(17., 36.));
        let hit = ui.interact(rect, ui.id().with("partner-activity"), egui::Sense::click());
        if hit.clicked() {
            if self.activity == A::Error {
                out.workspace = true;
            } else {
                self.active = Some(Pane::Recap);
                self.expanded = true;
            }
        }
        hit.on_hover_ui(|ui| {
            ui.label(self.activity.label());
            self.regions.push(ui.min_rect().expand(8.));
        });
        let p = ui.painter();
        let time = ui.input(|i| i.time) as f32;
        match self.activity {
            A::Thinking | A::Connecting => {
                let color = if self.activity == A::Thinking {
                    C::from_rgb(65, 113, 125)
                } else {
                    C::from_rgb(176, 122, 48)
                };
                p.circle_stroke(center, 4., Stroke::new(1_f32, o::LINE));
                let angle = if self.reduce_motion { 0. } else { time * 3. };
                let points: Vec<_> = (0..16)
                    .map(|i| {
                        let a = angle + i as f32 * 0.12;
                        center + Vec2::angled(a) * 4.
                    })
                    .collect();
                p.add(egui::Shape::line(points, Stroke::new(1.5_f32, color)));
                if !self.reduce_motion {
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                }
            }
            A::Responding => {
                for i in 0..3 {
                    let lift = if self.reduce_motion {
                        0.
                    } else {
                        (time * 5. - i as f32 * 0.8).sin() * 1.5
                    };
                    p.circle_filled(
                        center + Vec2::new((i - 1) as f32 * 4., lift),
                        1.2,
                        C::from_rgb(65, 113, 125),
                    );
                }
                if !self.reduce_motion {
                    ui.ctx().request_repaint_after(Duration::from_millis(33));
                }
            }
            A::Error => {
                let points = vec![
                    center + Vec2::new(0., -4.),
                    center + Vec2::new(4., 0.),
                    center + Vec2::new(0., 4.),
                    center + Vec2::new(-4., 0.),
                ];
                p.add(egui::Shape::convex_polygon(points, o::RED, Stroke::NONE));
            }
            A::Question => {
                p.circle_filled(center, 3., C::from_rgb(191, 111, 47));
            }
            A::Listening => {
                p.circle_stroke(center, 2.3, Stroke::new(1_f32, C::from_rgb(103, 124, 88)));
            }
            A::Paused => {
                p.circle_stroke(center, 2.3, Stroke::new(1_f32, o::MUTED));
            }
        }
    }
    fn paint_receipt(&mut self, ctx: &egui::Context, strip: Rect, out: &mut Outcome) {
        let Some(receipt) = &self.receipt else {
            return;
        };
        let age = receipt.at.elapsed().as_secs_f32();
        let wait = if receipt.manual { 2.6 } else { 1.8 };
        if age >= wait + 0.6 {
            self.receipt = None;
            return;
        }
        let thumbnail = Rect::from_min_size(
            if self.placement.map(|p| p.receipt_left).unwrap_or(true) {
                strip.left_top() - Vec2::new(56., 0.)
            } else {
                strip.right_top() + Vec2::new(13., 0.)
            },
            Vec2::new(43., 44.),
        );
        // Reserve the complete path, rather than reshaping the HWND for every pixel
        // of the flight. The strip and its compositor surface never move or resize.
        self.regions.push(Rect::from_min_max(
            Pos2::new(thumbnail.left().min(strip.left()) - 7., strip.top() - 20.),
            Pos2::new(
                thumbnail.right().max(strip.right()) + 7.,
                strip.bottom() + 7.,
            ),
        ));
        let flying = age > wait;
        if self.reduce_motion && flying {
            return;
        }
        let mut rect = thumbnail;
        if receipt.manual && age < 0.5 && !self.reduce_motion {
            if let Some(from) = receipt.from {
                let t = 1. - (1. - age / 0.5).clamp(0., 1.).powi(3);
                rect = Rect::from_min_max(
                    from.min.lerp(thumbnail.min, t),
                    from.max.lerp(thumbnail.max, t),
                );
            }
        }
        let mut opacity = 1.;
        if flying {
            let t = ((age - wait) / 0.6).clamp(0., 1.);
            let end =
                Rect::from_center_size(strip.left_center() + Vec2::new(160., 0.), Vec2::splat(5.));
            rect = Rect::from_min_max(rect.min.lerp(end.min, t), rect.max.lerp(end.max, t));
            rect = rect.translate(Vec2::new(0., -(t * std::f32::consts::PI).sin() * 12.));
            opacity = ((1. - t) / 0.25).clamp(0., 1.);
        }
        // Paint vertices on a stable layer. A moving egui Area changes layout and
        // hit testing while shrinking; none of that is needed for the paper flight.
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("receipt-paint"),
        ));
        if !flying {
            o::shadow(&painter, rect, 4);
        }
        let alpha = (255. * opacity) as u8;
        painter.rect_filled(rect, 4., C::from_rgba_unmultiplied(246, 246, 247, alpha));
        // Near the folder the sheet is only five pixels across: a fixed 3px inset
        // would invert its image rectangle and briefly flip the texture.
        let inset = 3_f32.min(rect.width().min(rect.height()) * 0.2);
        painter.image(
            receipt.texture.id(),
            rect.shrink(inset),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            C::from_white_alpha(alpha),
        );
        if !flying {
            egui::Area::new(egui::Id::new("receipt-hit-target"))
                .fixed_pos(thumbnail.min)
                .order(egui::Order::Tooltip)
                .fade_in(false)
                .show(ctx, |ui| {
                    ui.set_min_size(thumbnail.size());
                    if o::control(ui, thumbnail, "receipt", "View saved screenshot").clicked() {
                        out.show_frame = Some(receipt.frame.clone());
                    }
                });
        }
        ctx.request_repaint_after(Duration::from_millis(if flying { 16 } else { 80 }));
    }

    fn chat(
        &mut self,
        ctx: &egui::Context,
        panel: Rect,
        session: &Session,
        busy: bool,
        listening: bool,
        _out: &mut Outcome,
    ) {
        let mut bubbles = self.bubbles(session);
        let present: HashSet<_> = bubbles.iter().map(|b| b.id.clone()).collect();
        for bubble in &bubbles {
            self.bubble_history
                .insert(bubble.id.clone(), bubble.clone());
        }
        bubbles.extend(
            self.bubble_history
                .values()
                .filter(|b| !present.contains(&b.id))
                .cloned(),
        );
        let below = self
            .placement
            .is_some_and(|p| panel.top() > p.strip.bottom());
        let mut bottom = if below { panel.top() } else { panel.bottom() };
        for bubble in bubbles.iter().rev() {
            let question = session
                .notes
                .iter()
                .find(|n| n.id == bubble.id && n.kind == "Question");
            let focused = self.focused.as_ref() == Some(&bubble.id);
            let answered = question.is_some_and(|q| q.resolved);
            let answer = question
                .map(|q| question_answer(session, q))
                .unwrap_or_default();
            let text = if focused && !self.partial.is_empty() {
                format!("{}\n\nYou: {}", bubble.text, self.partial)
            } else if !answer.is_empty() {
                format!(
                    "{}\n\n{} {}",
                    bubble.text,
                    if answered { "Got it!" } else { "So far:" },
                    answer
                )
            } else {
                bubble.text.clone()
            };
            let pending = question.is_some_and(|q| {
                session.transcript.iter().any(|t| {
                    t.in_reply_to.as_ref() == Some(&q.id)
                        && t.at_ms > q.updated_at_ms
                        && t.note_id
                            .as_ref()
                            .is_some_and(|id| !q.answer_note_ids.contains(id))
                })
            });
            let footer = if bubble.question { 36. } else { 0. };
            let galley = ctx.layer_painter(egui::LayerId::background()).layout(
                text.clone(),
                o::body(14.),
                o::INK,
                278.,
            );
            let height = (galley.size().y + 32. + footer).clamp(74., 174.);
            let r = Rect::from_min_size(
                Pos2::new(
                    panel.right() - 330.,
                    if below { bottom } else { bottom - height },
                ),
                Vec2::new(330., height),
            );
            let fits = r.top() >= panel.top() && r.bottom() <= panel.bottom();
            let live = present.contains(&bubble.id) && fits;
            if live {
                bottom = if below {
                    r.bottom() + 10.
                } else {
                    r.top() - 10.
                };
            }
            let frame = self
                .bubble_motion
                .entry(bubble.id.clone())
                .or_default()
                .sample(ctx.input(|i| i.time), live.then_some(r), self.reduce_motion);
            let Some(frame) = frame else {
                self.bubble_history.remove(&bubble.id);
                self.bubble_motion.remove(&bubble.id);
                continue;
            };
            self.regions.push(frame.reserve.expand(12.));
            if frame.moving {
                ctx.request_repaint_after(Duration::from_millis(16));
            }
            let fade = frame.opacity;
            let r = frame
                .rect
                .translate(Vec2::new(0., (if below { -8. } else { 8. }) * (1. - fade)));
            egui::Area::new(egui::Id::new(("chat-bubble", &bubble.id)))
                .fixed_pos(r.min)
                .fade_in(false)
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    ui.set_min_size(r.size());
                    ui.set_opacity(fade);
                    if !live {
                        ui.disable();
                    }
                    o::shadow(ui.painter(), r, 8);
                    ui.painter().rect_filled(r, 8., o::PAPER);
                    ui.painter().rect_stroke(
                        r,
                        8.,
                        Stroke::new(
                            if focused { 1.5 } else { 1_f32 },
                            if focused {
                                C::from_rgb(124, 126, 131)
                            } else {
                                o::LINE
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    let close = Rect::from_center_size(
                        r.right_top() + Vec2::new(-14., 14.),
                        Vec2::splat(20.),
                    );
                    let hit = o::control(
                        ui,
                        close,
                        "dismiss-bubble",
                        if bubble.id.starts_with("live-topic-") {
                            "Hide current topic"
                        } else {
                            "Dismiss bubble; keep it in the brief"
                        },
                    );
                    o::icon(ui.painter(), close.shrink(6.), o::Icon::Close, o::MUTED);
                    if hit.clicked() {
                        self.dismissed.insert(bubble.id.clone());
                        if focused {
                            self.focused = None;
                        }
                    }
                    let body = Rect::from_min_max(
                        r.min + Vec2::new(16., 14.),
                        r.max - Vec2::new(28., 14. + footer),
                    );
                    let pick = ui.interact(
                        body,
                        ui.id().with("discuss-bubble"),
                        if bubble.question {
                            egui::Sense::click()
                        } else {
                            egui::Sense::hover()
                        },
                    );
                    if pick.clicked() {
                        self.open_note(bubble.id.clone(), true);
                    }
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        ui.set_clip_rect(body);
                        egui::ScrollArea::vertical()
                            .id_salt(("bubble-text", &bubble.id))
                            .max_height(body.height())
                            .show(ui, |ui| {
                                if bubble.id.starts_with("live-topic-") {
                                    ui.label(
                                        egui::RichText::new(&self.topic.title)
                                            .font(o::body(15.))
                                            .strong()
                                            .color(o::INK),
                                    );
                                    if !self.topic.detail.is_empty() {
                                        ui.add_space(4.);
                                        ui.label(
                                            egui::RichText::new(&self.topic.detail)
                                                .font(o::body(13.))
                                                .color(o::MUTED),
                                        );
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(&bubble.text)
                                            .font(o::body(14.))
                                            .color(o::INK),
                                    );
                                }
                                if focused && !self.partial.is_empty() {
                                    ui.add_space(6.);
                                    ui.label(
                                        egui::RichText::new(format!("You: {}", self.partial))
                                            .font(o::body(14.))
                                            .color(o::MUTED),
                                    );
                                } else if !answer.is_empty() {
                                    ui.add_space(8.);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} {answer}",
                                            if answered { "Got it!" } else { "So far:" }
                                        ))
                                        .font(o::body(14.))
                                        .color(C::from_rgb(78, 83, 89)),
                                    );
                                }
                            });
                    });
                    if bubble.id == "streaming-draft" {
                        ui.painter().text(
                            r.left_bottom() + Vec2::new(16., -7.),
                            Align2::LEFT_BOTTOM,
                            "Draft",
                            o::body(10.),
                            o::MUTED,
                        );
                    }
                    if bubble.question {
                        let line = if answered {
                            "Answered".to_owned()
                        } else if focused {
                            if !listening {
                                "Microphone paused".into()
                            } else if !self.partial.is_empty() {
                                "Listening…".into()
                            } else if busy && pending {
                                "Answer captured · checking…".into()
                            } else {
                                "Listening · just keep talking".into()
                            }
                        } else {
                            if listening {
                                "Answer whenever you're ready"
                            } else {
                                "Microphone paused"
                            }
                            .into()
                        };
                        let status = Rect::from_min_max(
                            r.left_bottom() + Vec2::new(16., -37.),
                            r.right_bottom() - Vec2::new(14., 9.),
                        );
                        ui.painter().with_clip_rect(status).text(
                            status.left_center(),
                            Align2::LEFT_CENTER,
                            &line,
                            o::body(11.),
                            if focused {
                                C::from_rgb(57, 104, 98)
                            } else {
                                o::MUTED
                            },
                        );
                        if focused {
                            let leave = Rect::from_center_size(
                                r.right_bottom() - Vec2::new(18., 23.),
                                Vec2::splat(24.),
                            );
                            if o::control(ui, leave, "leave-reply", "Clear focus").clicked() {
                                self.focused = None;
                            }
                            o::icon(ui.painter(), leave.shrink(7.), o::Icon::Close, o::MUTED);
                        }
                    }
                });
        }
    }
    pub fn transcript(&mut self, ui: &mut egui::Ui, session: &Session, out: &mut Outcome) {
        ui.set_width(ui.available_width().min(720.));
        let rows =
            crate::review_timeline::entries_with_screens(session, self.all_transcript_screens);
        if rows.is_empty() {
            ui.add_space(20.);
            ui.label(
                egui::RichText::new("Your review, as it happens.")
                    .font(o::display(17.))
                    .color(o::INK),
            );
            ui.label(
                egui::RichText::new("Speech and screenshots will appear here.")
                    .font(o::body(13.))
                    .color(o::MUTED),
            );
        }
        for (index, row) in rows.iter().enumerate() {
            ui.push_id(("transcript-row", index), |ui| {
                let (label, color) = match row.kind.as_str() {
                    "speech" => ("You", o::MUTED),
                    "capture" => ("Screen captured", o::MUTED),
                    "topic" => ("Topic", C::from_rgb(113, 97, 151)),
                    "question" => ("Clarification", C::from_rgb(150, 107, 46)),
                    "answer" => ("Clarification answered", C::from_rgb(57, 104, 98)),
                    _ => ("Clarification revisited", C::from_rgb(57, 104, 98)),
                };
                ui.add_space(if row.kind == "topic" { 10. } else { 10. });
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(o::timestamp(row.at, session.started_at_ms))
                            .font(o::body(10.))
                            .color(o::MUTED),
                    );
                    ui.label(egui::RichText::new(label).font(o::body(10.)).color(color));
                });
                if let Some(id) = &row.frame {
                    if let Some(texture) = self.thumbnails.get(id) {
                        let size = texture.size_vec2();
                        let width = (ui.available_width() - 8.).min(190.);
                        let response = ui.add(
                            egui::Image::new(texture)
                                .fit_to_exact_size(Vec2::new(width, width * size.y / size.x))
                                .sense(egui::Sense::click()),
                        );
                        ui.painter().rect_stroke(
                            response.rect.expand(3.),
                            4.,
                            Stroke::new(1_f32, o::LINE),
                            egui::StrokeKind::Outside,
                        );
                        let response = response.on_hover_text(&row.text);
                        if response.clicked() {
                            out.show_frame = Some(id.clone());
                        }
                    } else if ui.small_button("Open captured screen").clicked() {
                        out.show_frame = Some(id.clone());
                    }
                } else {
                    if matches!(row.kind.as_str(), "answer" | "revisited") {
                        if let Some(q) = row
                            .related
                            .as_ref()
                            .and_then(|id| session.notes.iter().find(|q| &q.id == id))
                        {
                            ui.label(
                                egui::RichText::new(&q.text)
                                    .font(o::body(11.))
                                    .color(o::MUTED),
                            );
                        }
                    }
                    ui.label(
                        egui::RichText::new(&row.text)
                            .font(if row.kind == "topic" {
                                o::display(15.)
                            } else {
                                o::body(13.)
                            })
                            .color(if row.kind == "speech" { o::INK } else { color }),
                    );
                }
                ui.add_space(5.);
                if row.kind != "speech" {
                    ui.separator();
                }
            });
        }
        if !self.partial.is_empty() {
            ui.add_space(12.);
            ui.label(
                egui::RichText::new("Speaking…")
                    .font(o::body(10.))
                    .color(o::MUTED),
            );
            ui.label(
                egui::RichText::new(&self.partial)
                    .font(o::body(13.))
                    .color(o::MUTED),
            );
        }
    }

    fn panel(
        &mut self,
        ctx: &egui::Context,
        r: Rect,
        opacity: f32,
        session: &Session,
        busy: bool,
        listening: bool,
        out: &mut Outcome,
    ) {
        let list = brief_items(session);
        egui::Area::new(egui::Id::new("object-folder-panel"))
            .fixed_pos(r.min)
            .fade_in(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                ui.set_min_size(r.size());
                ui.set_opacity(opacity);
                if self.active.is_none() {
                    ui.disable();
                }
                o::shadow(ui.painter(), r, 6);
                ui.painter().rect_filled(r, 6., o::PAPER);
                ui.painter()
                    .rect_stroke(r, 6., Stroke::new(1_f32, o::LINE), egui::StrokeKind::Inside);
                ui.painter().text(
                    r.min + Vec2::new(24., 28.),
                    Align2::LEFT_CENTER,
                    "So far",
                    o::display(20.),
                    o::INK,
                );
                ui.painter().text(
                    r.min + Vec2::new(110., 29.),
                    Align2::LEFT_CENTER,
                    if self.transcript_tab {
                        format!(
                            "{} utterances · {} screens",
                            session.transcript.len(),
                            crate::review_timeline::visible_captures(
                                session,
                                self.all_transcript_screens
                            )
                            .len()
                        )
                    } else {
                        format!("{} items", list.len())
                    },
                    o::body(12.),
                    o::MUTED,
                );
                let close =
                    Rect::from_center_size(r.right_top() + Vec2::new(-25., 28.), Vec2::splat(28.));
                if o::control(ui, close, "close-brief", "Back to review").clicked() {
                    self.close();
                }
                o::icon(ui.painter(), close.shrink(8.), o::Icon::Close, o::INK);
                for (index, label) in ["Brief", "Transcript"].iter().enumerate() {
                    let tab = Rect::from_min_size(
                        r.min + Vec2::new(24. + index as f32 * 95., 48.),
                        Vec2::new(85., 27.),
                    );
                    let active = self.transcript_tab == (index == 1);
                    let hit = o::control(
                        ui,
                        tab,
                        if index == 0 {
                            "review-brief-tab"
                        } else {
                            "review-transcript-tab"
                        },
                        label,
                    );
                    if hit.clicked() {
                        self.transcript_tab = index == 1;
                    }
                    ui.painter().text(
                        tab.left_center() + Vec2::new(0., -1.),
                        Align2::LEFT_CENTER,
                        *label,
                        o::body(12.),
                        if active { o::INK } else { o::MUTED },
                    );
                    if active {
                        ui.painter().line_segment(
                            [tab.left_bottom(), tab.right_bottom() - Vec2::new(18., 0.)],
                            Stroke::new(1.5_f32, o::INK),
                        );
                    }
                }
                if self.transcript_tab {
                    let toggle = Rect::from_min_size(
                        r.right_top() + Vec2::new(-155., 48.),
                        Vec2::new(125., 27.),
                    );
                    if o::control(
                        ui,
                        toggle,
                        "transcript-all-screens",
                        "Toggle all saved screenshots, including background context",
                    )
                    .clicked()
                    {
                        self.all_transcript_screens = !self.all_transcript_screens;
                    }
                    ui.painter().text(
                        toggle.center(),
                        Align2::CENTER_CENTER,
                        if self.all_transcript_screens {
                            "All screens"
                        } else {
                            "Key screens"
                        },
                        o::body(12.),
                        o::MUTED,
                    );
                }
                let body =
                    Rect::from_min_max(r.min + Vec2::new(22., 88.), r.max - Vec2::new(24., 50.));
                ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                    ui.set_clip_rect(body);
                    egui::ScrollArea::vertical()
                        .id_salt(if self.transcript_tab {
                            "review-transcript"
                        } else {
                            "all-brief-items"
                        })
                        .stick_to_bottom(self.transcript_tab)
                        .max_height(body.height())
                        .show(ui, |ui| {
                            ui.set_width(body.width() - 12.);
                            if self.transcript_tab {
                                self.transcript(ui, session, out);
                                return;
                            }
                            if !session.cleanup_warning.is_empty() {
                                ui.label(
                                    egui::RichText::new(&session.cleanup_warning)
                                        .font(o::body(13.))
                                        .color(o::RED),
                                );
                                ui.separator();
                            }
                            if !self.preview.is_empty() {
                                ui.label(
                                    egui::RichText::new(&self.preview)
                                        .font(o::body(13.))
                                        .color(o::MUTED),
                                );
                                ui.separator();
                            }
                            if self.activity == crate::partner_state::Activity::Error {
                                ui.label(egui::RichText::new(&self.activity_detail).color(o::RED));
                                if self.can_retry && ui.small_button("Retry partner").clicked() {
                                    out.ask = true;
                                }
                            }
                            if list.is_empty() {
                                ui.add_space(18.);
                                ui.label("Your feedback will collect here as you talk.");
                            }
                            for (kind, label) in [
                                ("Theme", "Topics"),
                                ("Change", "Changes"),
                                ("Idea", "Ideas"),
                                ("Decision", "Decisions"),
                                ("Question", "Clarifications"),
                                ("Observation", "Observations"),
                            ] {
                                let group: Vec<_> =
                                    list.iter().filter(|n| n.kind == kind).collect();
                                if group.is_empty() {
                                    continue;
                                }
                                ui.add_space(8.);
                                ui.label(
                                    egui::RichText::new(format!("{}  {}", label, group.len()))
                                        .font(o::display(15.))
                                        .color(o::INK),
                                );
                                ui.add_space(6.);
                                for item in group {
                                    ui.push_id(&item.id, |ui| {
                                        if kind == "Theme" && !item.subject.is_empty() {
                                            ui.label(
                                                egui::RichText::new(&item.subject)
                                                    .font(o::display(15.))
                                                    .color(o::INK),
                                            );
                                            ui.add_space(5.);
                                        }
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(&item.text)
                                                        .font(o::body(13.))
                                                        .color(o::INK),
                                                )
                                                .sense(egui::Sense::click()),
                                            )
                                            .clicked()
                                        {
                                            self.open_note(item.id.clone(), kind == "Question");
                                        }
                                        let ids = crate::brief::frames(session, item);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · {} screenshots{}",
                                                o::timestamp(
                                                    crate::brief::source_time(session, item),
                                                    session.started_at_ms
                                                ),
                                                ids.len(),
                                                if kind == "Question" {
                                                    if item.resolved {
                                                        " · Answered"
                                                    } else {
                                                        " · Open"
                                                    }
                                                } else {
                                                    ""
                                                }
                                            ))
                                            .font(o::body(11.))
                                            .color(o::MUTED),
                                        );
                                        if kind == "Question" {
                                            let answer = question_answer(session, item);
                                            if !answer.is_empty() {
                                                ui.add_space(5.);
                                                ui.label(
                                                    egui::RichText::new(format!("You: {answer}"))
                                                        .font(o::body(12.))
                                                        .color(C::from_rgb(57, 104, 98)),
                                                );
                                            }
                                        }
                                        if !ids.is_empty() {
                                            ui.add_space(7.);
                                            egui::ScrollArea::horizontal()
                                                .id_salt("item-screenshots")
                                                .max_height(148.)
                                                .show(ui, |ui| {
                                                    ui.horizontal(|ui| {
                                                        for id in &ids {
                                                            if let Some(texture) =
                                                                self.thumbnails.get(id)
                                                            {
                                                                let size = texture.size_vec2();
                                                                let height = if kind == "Theme" {
                                                                    120.
                                                                } else {
                                                                    80.
                                                                };
                                                                let width = (height * size.x
                                                                    / size.y)
                                                                    .clamp(65., 240.);
                                                                let response =
                                                                    ui.add(
                                                                        egui::Image::new(texture)
                                                                            .fit_to_exact_size(
                                                                                Vec2::new(
                                                                                    width, height,
                                                                                ),
                                                                            )
                                                                            .sense(
                                                                                egui::Sense::click(
                                                                                ),
                                                                            ),
                                                                    );
                                                                if response.clicked() {
                                                                    out.show_frame =
                                                                        Some(id.clone());
                                                                }
                                                            } else if ui
                                                                .small_button("View screenshot")
                                                                .clicked()
                                                            {
                                                                out.show_frame = Some(id.clone());
                                                            }
                                                        }
                                                    });
                                                });
                                        }
                                        ui.add_space(8.);
                                        ui.separator();
                                        ui.add_space(6.);
                                    });
                                }
                            }
                        });
                });
                let footer = r.bottom() - 27.;
                ui.painter().text(
                    Pos2::new(r.left() + 24., footer),
                    Align2::LEFT_CENTER,
                    if busy {
                        "Updating your brief…"
                    } else if listening {
                        "Listening continues"
                    } else {
                        "Microphone paused"
                    },
                    o::body(11.),
                    o::MUTED,
                );
                let copy = Rect::from_center_size(
                    Pos2::new(r.right() - 77., footer),
                    Vec2::new(110., 28.),
                );
                let hit = o::control(
                    ui,
                    copy,
                    "copy-brief",
                    "Copy all structured items and screenshot references",
                );
                ui.painter().text(
                    copy.center(),
                    Align2::CENTER_CENTER,
                    if self.transcript_tab {
                        "Copy transcript"
                    } else {
                        "Copy brief"
                    },
                    o::body(12.),
                    o::INK,
                );
                if hit.clicked() {
                    ui.ctx().copy_text(if self.transcript_tab {
                        crate::review_timeline::text(session)
                    } else {
                        compact_brief_text(session)
                    });
                }
            });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn questions_settle_into_brief_and_a_new_answer_reappears() {
        let mut s = Session::default();
        s.add_note(
            "Which button?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let mut d = Dock::default();
        let at = Instant::now();
        d.refresh_chat(&s, at - Duration::from_secs(31));
        assert!(d.bubbles(&s).is_empty());
        assert_eq!(items(&s).len(), 1); // fading never archives the question
        s.notes[0].resolved = true;
        s.notes[0].answer = "Keep the free trial.".into();
        d.refresh_chat(&s, at);
        assert_eq!(d.bubbles(&s).len(), 1);
        let b = d.bubbles(&s)[0].clone();
        assert!(d.remaining(&b, &s, at + Duration::from_secs(11)) > 0.);
        assert!(d.remaining(&b, &s, at + Duration::from_secs(13)) < 0.);
        s.notes[0].updated_at_ms += 1; // attachment-only changes do not renew the timer
        d.refresh_chat(&s, at + Duration::from_secs(14));
        assert!(d.remaining(&b, &s, at + Duration::from_secs(14)) < 0.);
        s.notes[0].answer = "Actually keep the demo button.".into();
        d.refresh_chat(&s, at + Duration::from_secs(15));
        assert!(d.remaining(&b, &s, at + Duration::from_secs(16)) > 0.);
        assert_eq!(items(&s).len(), 1);
        d.open_note(s.notes[0].id.clone(), true);
        d.refresh_chat(&s, at + Duration::from_secs(17));
        assert!(d.focused.is_none()); // a settled question doesn't leave an invisible reply mode
    }
    #[test]
    fn topic_refines_in_place_and_shares_three_bubble_budget() {
        let mut d = Dock::default();
        let mut s = Session::default();
        for i in 0..4 {
            s.add_note(
                format!("Question {i}"),
                "Question".into(),
                "Agent",
                None,
                None,
                "test",
            );
        }
        d.topic = crate::topic::Bubble {
            id: 7,
            title: "Hero".into(),
            detail: "Considering the buttons.".into(),
        };
        d.preview = "A draft".into();
        assert_eq!(d.bubbles(&s).len(), 3);
        let id = d.bubbles(&s).last().unwrap().id.clone();
        d.topic.title = "Hero buttons".into();
        assert_eq!(d.bubbles(&s).last().unwrap().id, id);
        d.dismissed.insert(id);
        assert!(!d
            .bubbles(&s)
            .iter()
            .any(|b| b.id.starts_with("live-topic-")));
        d.topic.id = 8;
        assert!(d.bubbles(&s).iter().any(|b| b.id == "live-topic-8"));
        assert_eq!(s.notes.len(), 4); // provisional topics are not structured feedback
    }
    #[test]
    fn routine_notes_are_quiet_and_the_brief_is_not_truncated() {
        let mut s = Session::default();
        for i in 0..18 {
            s.add_note(
                format!("Change {i}"),
                "Change".into(),
                "Agent",
                None,
                None,
                "test",
            );
        }
        let d = Dock::default();
        assert_eq!(items(&s).len(), 18);
        assert!(d.bubbles(&s).is_empty());
        s.add_note(
            "Which button?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        s.notes.last_mut().unwrap().resolved = true;
        s.notes.last_mut().unwrap().answer = "Keep the free account button".into();
        assert_eq!(items(&s).len(), 19);
        assert_eq!(d.bubbles(&s).len(), 1);
        assert_eq!(
            question_answer(&s, s.notes.last().unwrap()),
            "Keep the free account button"
        );
    }
    #[test]
    fn at_most_three_bubbles_and_a_selected_old_question_is_kept() {
        let mut s = Session::default();
        s.add_note(
            "Older question?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let id = s.notes[0].id.clone();
        for i in 0..5 {
            s.add_note(
                format!("Decision {i}"),
                "Decision".into(),
                "Agent",
                None,
                None,
                "test",
            );
        }
        let mut d = Dock::default();
        assert_eq!(d.bubbles(&s).len(), 3);
        d.open_note(id.clone(), true);
        let bubbles = d.bubbles(&s);
        assert_eq!(bubbles.len(), 3);
        assert!(bubbles.iter().any(|b| b.id == id));
        s.notes[0].resolved = true;
        assert_eq!(d.context(&s).unwrap().note_id, Some(id));
    }
    #[test]
    fn a_spoken_decision_updates_the_question_without_a_duplicate_bubble() {
        let mut s = Session::default();
        s.add_note(
            "Which button?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        s.notes[0].resolved = true;
        s.notes[0].answer = "Keep the free account button.".into();
        s.notes[0].answer_note_ids = vec!["spoken-answer".into()];
        s.add_note(
            "Keep the free account button.".into(),
            "Decision".into(),
            "Agent",
            None,
            None,
            "test",
        );
        s.notes[1].source_note_ids = vec!["spoken-answer".into()];
        let dock = Dock::default();
        assert_eq!(items(&s).len(), 2);
        assert_eq!(dock.bubbles(&s).len(), 1);
        assert!(dock.bubbles(&s)[0].question);
        assert_eq!(
            question_answer(&s, &s.notes[0]),
            "Keep the free account button."
        );
    }
    #[test]
    fn quiet_feedback_never_opens_the_folder() {
        let dock = Dock::default();
        assert!(dock.active.is_none());
        assert_eq!(
            dock.size(Vec2::new(1920., 1080.)),
            Vec2::new(o::STRIP.x + 82., 84.)
        );
    }
    #[test]
    fn revisiting_a_dismissed_question_needs_no_reply_mode() {
        let mut s = Session::default();
        s.add_note(
            "Blue or orange?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let id = s.notes[0].id.clone();
        let mut dock = Dock::default();
        dock.dismissed.insert(id.clone());
        assert!(dock.bubbles(&s).is_empty());
        s.notes[0].answer = "Orange.".into();
        s.notes[0].resolved = true;
        dock.question_updated(&id);
        assert_eq!(dock.bubbles(&s)[0].id, id);
        assert!(dock.context(&s).is_none());
        assert!(dock.active.is_none());
    }
    #[test]
    fn receipt_never_resizes_the_native_window_or_reshapes_the_flight_region() {
        let ctx = egui::Context::default();
        o::install(&ctx);
        let texture = ctx.load_texture(
            "receipt-test",
            egui::ColorImage::new([2, 2], C::WHITE),
            Default::default(),
        );
        for manual in [false, true] {
            let mut dock = Dock::default();
            let size = dock.size(Vec2::new(1920., 1080.));
            dock.received("frame".into(), texture.clone(), manual, None);
            let mut session = Session::default();
            let mut region = None;
            let wait = if manual { 2.6 } else { 1.8 };
            for age in [0., wait - 0.1, wait + 0.01, wait + 0.3, wait + 0.59] {
                dock.receipt.as_mut().unwrap().at = Instant::now() - Duration::from_secs_f32(age);
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| {
                    dock.show(ctx, &mut session, false, false, false, 12.);
                });
                assert_eq!(dock.size(Vec2::new(1920., 1080.)), size);
                if let Some(previous) = &region {
                    assert_eq!(previous, &dock.regions);
                } else {
                    region = Some(dock.regions.clone());
                }
            }
            dock.receipt.as_mut().unwrap().at =
                Instant::now() - Duration::from_secs_f32(wait + 0.7);
            let _ = ctx.run(Default::default(), |ctx| {
                dock.show(ctx, &mut session, false, false, false, 12.);
            });
            assert!(dock.receipt.is_none());
            assert_eq!(dock.size(Vec2::new(1920., 1080.)), size);
        }
    }
    #[test]
    fn selected_question_keeps_its_frame_and_reply_context() {
        let mut s = Session::default();
        s.add_note(
            "Keep Editor?".into(),
            "Question".into(),
            "Agent",
            Some("frame-a"),
            None,
            "test",
        );
        let id = s.notes[0].id.clone();
        let mut d = Dock::default();
        d.open_note(id.clone(), true);
        let c = d.context(&s).unwrap();
        assert_eq!(c.pane, "Questions");
        assert_eq!(c.note_id, Some(id));
        assert_eq!(c.frame_id.as_deref(), Some("frame-a"));
        d.close();
        assert!(d.context(&s).is_none());
    }
}
