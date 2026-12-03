//! The review is one document: a live draft, then a readable final brief.
use crate::{model::*, object_ui as o, Review};
use eframe::egui::{self, Color32, RichText, Stroke, Vec2};
use std::{collections::HashSet, path::PathBuf};

#[derive(Default)]
pub struct State {
    selected: Option<usize>,
    questions: bool,
    transcript: bool,
    pub editing: bool,
    handoff: bool,
    notice: String,
    previous: Option<PathBuf>,
    missing_images: HashSet<String>,
}

impl State {
    pub fn fresh(previous: PathBuf) -> Self {
        Self {
            notice: "Previous review saved. This review starts paused.".into(),
            previous: Some(previous),
            ..Default::default()
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    title: String,
    detail: String,
    kind: String,
    frames: Vec<String>,
}

/// Only use the final synthesis once it exists. Never hide part of the live
/// outline behind a newly returned partial model response.
pub fn items(session: &Session) -> Vec<Item> {
    let valid_frames = |ids: Vec<String>| {
        let mut seen = HashSet::new();
        ids.into_iter()
            .filter(|id| session.captures.iter().any(|c| &c.id == id) && seen.insert(id.clone()))
            .collect()
    };
    if let Some(items) = session.final_report["items"].as_array() {
        return items
            .iter()
            .map(|item| Item {
                title: item["title"].as_str().unwrap_or("Feedback").into(),
                detail: item["detail"].as_str().unwrap_or("").into(),
                kind: item["kind"].as_str().unwrap_or("Feedback").into(),
                frames: valid_frames(
                    item["frame_ids"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|id| id.as_str().map(str::to_owned))
                        .collect(),
                ),
            })
            .collect();
    }
    if !session.live_topics.is_empty() {
        return session
            .live_topics
            .iter()
            .map(|topic| Item {
                title: topic.title.clone(),
                detail: topic.summary.clone(),
                kind: "Theme".into(),
                frames: valid_frames(topic.frame_ids.clone()),
            })
            .collect();
    }
    session
        .notes
        .iter()
        .filter(|n| n.author == "Agent" && !n.archived && n.kind != "Question")
        .map(|n| Item {
            title: if n.subject.is_empty() {
                n.kind.clone()
            } else {
                n.subject.clone()
            },
            detail: n.text.clone(),
            kind: n.kind.clone(),
            frames: valid_frames(crate::brief::frames(session, n)),
        })
        .collect()
}

pub fn has_started(s: &Session) -> bool {
    s.recording_started || s.active_duration_ms > 0 || has_content(s)
}

pub fn has_content(s: &Session) -> bool {
    !s.notes.is_empty()
        || !s.transcript.is_empty()
        || !s.captures.is_empty()
        || !s.summary.is_empty()
        || !s.live_topics.is_empty()
}

fn label(ui: &mut egui::Ui, text: impl Into<String>, size: f32, color: Color32) {
    ui.add(egui::Label::new(RichText::new(text.into()).font(o::body(size)).color(color)).wrap());
}
fn heading(ui: &mut egui::Ui, text: &str, size: f32) {
    ui.add(egui::Label::new(RichText::new(text).font(o::display(size)).color(o::INK)).wrap());
}

/// Share the instrument's satin material, including tactile hover/press states.
pub(crate) fn button(
    ui: &mut egui::Ui,
    text: &str,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    o::button(ui, text, enabled, primary)
}

impl Review {
    fn phase_label(&self) -> &'static str {
        if self.guided.exporting {
            return "Preparing builder feedback";
        }
        if self.guided.preparing {
            return "Preparing your review";
        }
        if self.ending.is_some()
            || self.final_report_pending
            || self.model_busy && self.model_summary
        {
            "Finishing your brief"
        } else if self.session.ended_at_ms.is_some() {
            "Review finished"
        } else if self.paused && !has_started(&self.session) {
            "Ready when you are"
        } else if self.paused {
            "Review paused"
        } else if self.partner.speech_ready {
            "Listening"
        } else {
            "Connecting microphone"
        }
    }

    pub fn report_window(&mut self, ctx: &egui::Context) {
        let finishing = self.ending.is_some()
            || self.final_report_pending
            || self.model_busy && self.model_summary;
        let ended = self.session.ended_at_ms.is_some();
        let content = has_content(&self.session);
        let items = items(&self.session);
        let questions = self
            .session
            .notes
            .iter()
            .filter(|n| n.author == "Agent" && n.kind == "Question" && !n.archived)
            .cloned()
            .collect::<Vec<_>>();
        let can_new = self.can_new_review();
        let mut pause = false;
        let mut finish = false;
        let mut fresh = false;
        let mut library = false;
        let mut retry = false;
        let mut handoff = None;
        let mut previous_review = None;
        let mut export_action = 0;
        let mut settings = false;
        egui::TopBottomPanel::top("review-chrome")
            .exact_height(58.)
            .frame(
                egui::Frame::NONE
                    .fill(o::PANEL)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    o::brand(ui);
                    if ended && o::button(ui, "‹  Library", !finishing, false).clicked() {
                        library = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.scope(|ui| {
                            let style = ui.style_mut();
                            style.spacing.button_padding = Vec2::new(18., 8.);
                            style.visuals.widgets.inactive.weak_bg_fill = o::INK;
                            style.visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(67);
                            style.visuals.widgets.active.weak_bg_fill = Color32::from_gray(24);
                            style.visuals.widgets.inactive.fg_stroke.color = Color32::WHITE;
                            style.visuals.widgets.hovered.fg_stroke.color = Color32::WHITE;
                            style.visuals.widgets.active.fg_stroke.color = Color32::WHITE;
                            style.visuals.override_text_color = Some(Color32::WHITE);
                            ui.menu_button("Export", |ui| {
                                ui.visuals_mut().override_text_color = Some(o::INK);
                                for (n, text) in [
                                    (1, "Copy brief"),
                                    (2, "Save brief as Markdown"),
                                    (3, "Copy transcript"),
                                    (4, "Save transcript as Markdown"),
                                ] {
                                    if ui
                                        .add_enabled(content, egui::Button::new(text).frame(false))
                                        .clicked()
                                    {
                                        export_action = n;
                                        ui.close_menu();
                                    }
                                }
                                ui.separator();
                                if ui
                                    .add_enabled(
                                        ended && !finishing && !self.model_busy && content,
                                        egui::Button::new("Prepare handoff").frame(false),
                                    )
                                    .clicked()
                                {
                                    self.report.handoff = true;
                                    ui.close_menu();
                                }
                            });
                        });
                        if button(ui, "+  New review", can_new, false).clicked() && can_new {
                            fresh = true;
                        }
                        if !ended && !finishing {
                            if button(
                                ui,
                                "Finish",
                                !self.capturing && !self.hold_mode && has_started(&self.session),
                                false,
                            )
                            .clicked()
                            {
                                finish = true;
                            }
                            let name = if self.paused {
                                if has_started(&self.session) {
                                    "Resume"
                                } else {
                                    "Start review"
                                }
                            } else {
                                "Pause"
                            };
                            if button(ui, name, !self.speech_draining, true).clicked() {
                                pause = true;
                            }
                        }
                        ui.menu_button("More", |ui| {
                            if ui.button("Review target & AI").clicked() {
                                settings = true;
                                ui.close_menu();
                            }
                            if ended
                                && !finishing
                                && content
                                && ui
                                    .button(if self.report.editing {
                                        "Done editing"
                                    } else {
                                        "Edit text"
                                    })
                                    .clicked()
                            {
                                self.report.editing = !self.report.editing;
                                ui.close_menu();
                            }
                            if let Some(previous) = &self.report.previous {
                                if ui.button("Previous review").clicked() {
                                    previous_review = Some(previous.clone());
                                    ui.close_menu();
                                }
                            }
                        });
                    });
                });
            });
        if finishing || !self.report.notice.is_empty() {
            egui::TopBottomPanel::bottom("review-status")
                .frame(
                    egui::Frame::NONE
                        .fill(o::PANEL)
                        .inner_margin(egui::Margin::symmetric(24, 8)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        if finishing {
                            ui.spinner();
                            label(
                                ui,
                                "Recording stopped. Preparing your report…",
                                12.,
                                o::MUTED,
                            );
                        } else {
                            label(ui, self.report.notice.clone(), 12., o::MUTED);
                        }
                    });
                });
        }
        match export_action {
            1 => {
                ctx.copy_text(document(&self.session));
                self.report.notice = "Brief copied.".into();
            }
            3 => {
                ctx.copy_text(crate::review_flow::transcript_markdown(
                    &self.session,
                    &self.folder,
                ));
                self.report.notice = "Transcript copied.".into();
            }
            2 | 4 => {
                self.save();
                let (name, text) = if export_action == 2 {
                    ("review.md", document(&self.session))
                } else {
                    (
                        "transcript.md",
                        crate::review_flow::transcript_markdown(&self.session, &self.folder),
                    )
                };
                self.report.notice = match std::fs::write(self.folder.join(name), text) {
                    Ok(()) => format!("Saved to {}", self.folder.join(name).display()),
                    Err(e) => format!("Could not export: {e}"),
                };
            }
            _ => {}
        }
        if settings {
            self.open_settings();
        }
        self.guided_controls(ctx);
        if ctx.screen_rect().width() >= 800. && (!items.is_empty() || !questions.is_empty()) {
            egui::SidePanel::left("review-outline")
                .resizable(false)
                .exact_width(190.)
                .frame(
                    egui::Frame::NONE
                        .fill(o::PANEL)
                        .inner_margin(egui::Margin::symmetric(12, 24)),
                )
                .show(ctx, |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(crate::review_flow::review_title(&self.session))
                                .font(o::display(15.)),
                        )
                        .wrap(),
                    );
                    ui.add_space(5.);
                    label(
                        ui,
                        format!(
                            "{} of review time",
                            o::timestamp(self.session.active_duration_ms, 0)
                        ),
                        11.,
                        o::MUTED,
                    );
                    ui.add_space(25.);
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if o::nav(
                            ui,
                            "Overview",
                            self.report.selected.is_none() && !self.report.questions,
                        )
                        .clicked()
                        {
                            self.report.selected = None;
                            self.report.questions = false;
                            self.report.transcript = false;
                        }
                        for (i, item) in items.iter().enumerate() {
                            ui.push_id(i, |ui| {
                                if o::nav(
                                    ui,
                                    &item.title,
                                    self.report.selected == Some(i) && !self.report.questions,
                                )
                                .clicked()
                                {
                                    self.report.selected = Some(i);
                                    self.report.questions = false;
                                    self.report.transcript = false;
                                }
                            });
                        }
                        if !questions.is_empty() {
                            ui.add_space(15.);
                            if o::nav(
                                ui,
                                &format!("Questions ({})", questions.len()),
                                self.report.questions,
                            )
                            .clicked()
                            {
                                self.report.questions = true;
                                self.report.transcript = false;
                            }
                        }
                    });
                });
        }
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(o::PAPER).inner_margin(30)).show(ctx,|ui|{
            ui.horizontal(|ui|{
                if o::tab(ui,"Brief",!self.report.transcript).clicked(){self.report.transcript=false;}
                if o::tab(ui,"Transcript",self.report.transcript).clicked(){self.report.transcript=true;}
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ended&&!finishing{let(r,_)=ui.allocate_exact_size(Vec2::splat(12.),egui::Sense::hover());ui.painter().circle_filled(r.center(),4.,o::ORANGE);}
                    label(ui,self.phase_label(),11.,o::MUTED);
                });
            });
            ui.separator();
            ui.add_space(22.);
            egui::ScrollArea::vertical().id_salt(("review-document",self.report.transcript,self.report.selected,self.report.questions))
                .auto_shrink([false,false]).show(ui,|ui|{
                ui.set_max_width(ui.available_width().min(1080.));
                o::enter(ui,("report-enter",self.folder.clone(),self.report.transcript,self.report.selected,self.report.questions),self.dock.reduce_motion);
                if self.report.transcript {
                    heading(ui,"Transcript",25.);ui.add_space(12.);
                    ui.horizontal(|ui|{if o::tab(ui,"Key screens",!self.dock.all_transcript_screens).clicked(){self.dock.all_transcript_screens=false;}if o::tab(ui,"All screens",self.dock.all_transcript_screens).clicked(){self.dock.all_transcript_screens=true;}});
                    let mut out=crate::comment_dock::Outcome::default();
                    self.dock.transcript(ui,&self.session,&mut out);
                    if let Some(id)=out.show_frame {self.viewing=Some(id);}
                    return;
                }
                heading(ui,if ended {"Review brief"}else{"Your review so far"},27.);
                let duration=o::timestamp(self.session.active_duration_ms,0);
                label(ui,format!("{} of review time",duration),12.,o::MUTED);
                ui.add_space(20.);
                if let Some(error)=self.partner.model_error.as_ref().or(self.partner.speech_error.as_ref()) {
                    label(ui,if ended {"The final report needs attention. Your collected draft is preserved."}else{"The connection needs attention. Your collected feedback is preserved."},13.,o::RED);
                    label(ui,error.clone(),12.,o::MUTED);
                    if ended && !self.model_busy && button(ui,"Retry final report",true,false).clicked(){retry=true;}
                    ui.add_space(14.);
                }
                if !self.session.cleanup_warning.is_empty(){label(ui,self.session.cleanup_warning.clone(),13.,o::RED);ui.add_space(12.);}
                if self.report.editing {
                    label(ui,"Quick summary",12.,o::MUTED);
                    if ui.add(egui::TextEdit::multiline(&mut self.session.quick_summary).desired_width(f32::INFINITY).desired_rows(3)).changed(){self.dirty=true;}
                    ui.add_space(12.);
                    if let Some(entries)=self.session.final_report.get_mut("items").and_then(|i|i.as_array_mut()) {
                        let mut changed=false;
                        for (i,item) in entries.iter_mut().enumerate(){ui.push_id(i,|ui|{
                            let mut title=item["title"].as_str().unwrap_or("").to_owned();
                            let mut detail=item["detail"].as_str().unwrap_or("").to_owned();
                            if ui.text_edit_singleline(&mut title).changed(){item["title"]=title.into();changed=true;}
                            if ui.add(egui::TextEdit::multiline(&mut detail).desired_width(f32::INFINITY)).changed(){item["detail"]=detail.into();changed=true;}
                            ui.add_space(12.);
                        });}
                        if changed {self.session.summary=edited_markdown(&self.session);self.dirty=true;}
                    } else {
                        label(ui,"Collected brief",12.,o::MUTED);
                        if ui.add(egui::TextEdit::multiline(&mut self.session.summary).desired_width(f32::INFINITY).desired_rows(18)).changed(){self.dirty=true;}
                    }
                    return;
                }
                if !self.report.questions && self.report.selected.is_none() {
                    let summary=if !self.session.quick_summary.trim().is_empty(){self.session.quick_summary.clone()}
                        else {self.session.final_report["summary"].as_str().unwrap_or("").to_owned()};
                    if !summary.is_empty(){ui.scope(|ui|{ui.set_max_width(690.);label(ui,summary,15.,o::INK);});ui.add_space(28.);}
                }
                if !self.report.questions {
                    if items.is_empty() {
                        if !self.session.summary.trim().is_empty(){plain_markdown(ui,&self.session.summary);}
                        else if content {heading(ui,"Your feedback is collected.",21.);label(ui,"The brief will appear here as your thoughts are organized. The transcript and saved screens are already available.",14.,o::MUTED);}
                        else if self.session.review_plan.is_object(){heading(ui,"Your feedback will appear here.",21.);label(ui,format!("Open a prepared situation above, then start the review. You can take over the browser, talk, or hold {} to draw.",crate::platform::draw_key_label()),14.,o::MUTED);}
                        else {heading(ui,"Bring something to review.",23.);label(ui,format!("Open a prototype, document or app. Start the review and talk through what you see. Hold {} to draw; release it to save the screen.",crate::platform::draw_key_label()),15.,o::MUTED);}
                    }
                    let selected=self.report.selected.filter(|i|*i<items.len());
                    for (i,item) in items.iter().enumerate().filter(|(i,_)|selected.is_none()||selected==Some(*i)) {
                        ui.push_id(i,|ui|{
                            ui.scope(|ui|{
                                ui.set_max_width(690.);
                                heading(ui,&item.title,19.);
                                ui.add_space(7.);
                                label(ui,&item.detail,14.,o::INK);
                                if item.kind=="Open point"{ui.add_space(6.);label(ui,"Still open",11.,o::MUTED);}
                            });
                            if !item.frames.is_empty(){
                                ui.add_space(12.);
                                self.report_screens(ui,&item.frames);
                            }
                            ui.add_space(30.);
                        });
                    }
                }
                if self.report.questions || self.report.selected.is_none() {
                    if !questions.is_empty(){ui.add_space(12.);heading(ui,"Questions and answers",20.);ui.add_space(12.);}
                    for q in &questions {
                        ui.separator();ui.add_space(12.);label(ui,&q.text,15.,o::INK);ui.add_space(6.);
                        label(ui,if q.answer.is_empty(){"Open — no answer recorded.".into()}else if q.resolved{q.answer.clone()}else{format!("So far: {}",q.answer)},14.,if q.answer.is_empty(){o::MUTED}else{o::INK});
                        self.report_screens(ui,&crate::brief::frames(&self.session,q));ui.add_space(12.);
                    }
                }
                for artifact in &self.session.artifacts {
                    ui.separator();heading(ui,&artifact.kind,20.);
                    if ui.small_button(format!("Copy {}",artifact.kind)).clicked(){ctx.copy_text(artifact.text.clone());}
                    plain_markdown(ui,&artifact.text);
                }
                if !ended && !finishing {
                    ui.add_space(20.);
                    egui::CollapsingHeader::new("Type a note instead").show(ui,|ui|{
                        ui.add(egui::TextEdit::multiline(&mut self.input).hint_text("What are you noticing?").desired_width(f32::INFINITY).desired_rows(2));
                        if ui.button("Add note").clicked(){self.add_input();}
                    });
                }
            });
        });
        self.load_report_thumbnails(ctx);
        if self.report.handoff {
            let mut open = true;
            egui::Window::new("Prepare handoff").open(&mut open).collapsible(false).resizable(false).default_width(390.).show(ctx,|ui|{
                label(ui,"Prepare a local draft from this review, including the relevant evidence and open points.",14.,o::INK);
                ui.add_space(12.);
                for kind in ["Implementation brief","Ticket drafts","Document"] {
                    if button(ui,kind,!self.model_busy,false).clicked() && !self.model_busy {handoff=Some(kind.to_owned());}
                }
                ui.add_space(12.);label(ui,"You can review and copy the draft before sending it anywhere.",12.,o::MUTED);
            });
            self.report.handoff = open;
        }
        if let Some(folder) = previous_review {
            if let Err(e) = self.open_previous_review(folder) {
                self.report.notice = e;
            }
        }
        if pause {
            self.toggle_pause(ctx);
            if !self.paused && !std::env::args().any(|a| a == "--ui-preview") {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        if finish {
            self.end_review();
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        if fresh {
            self.begin_review_selection(ctx);
        }
        if library {
            self.flow.phase = crate::review_flow::Phase::Welcome;
            self.flow.history_loaded = false;
        }
        if retry {
            self.request_model(true, ctx);
        }
        if let Some(kind) = handoff {
            self.report.handoff = false;
            self.deliverable = Some(kind);
            self.request_model(true, ctx);
        }
    }

    fn report_screens(&mut self, ui: &mut egui::Ui, frames: &[String]) {
        let gap = 14.;
        let available = ui.available_width().max(180.);
        let cols = if available >= 880. {
            3usize
        } else if available >= 460. {
            2usize
        } else {
            1usize
        };
        let card_width = ((available - gap * (cols - 1) as f32) / cols as f32).clamp(160., 300.);
        for row in frames.chunks(cols) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for id in row {
                    ui.push_id(id, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(card_width);
                            if let Some(t) = self.dock.thumbnails.get(id) {
                                let size = t.size_vec2();
                                let response = ui.add(
                                    egui::Image::new(t)
                                        .fit_to_exact_size(Vec2::new(
                                            card_width,
                                            card_width * size.y / size.x.max(1.),
                                        ))
                                        .corner_radius(5.)
                                        .sense(egui::Sense::click()),
                                );
                                let hover = ui.ctx().animate_bool_with_time(
                                    response.id.with("hover"),
                                    response.hovered(),
                                    0.10,
                                );
                                ui.painter().rect_stroke(
                                    response.rect.expand(2.),
                                    6.,
                                    Stroke::new(1_f32, o::mix(o::LINE, o::INK, hover)),
                                    egui::StrokeKind::Outside,
                                );
                                if response
                                    .on_hover_cursor(egui::CursorIcon::ZoomIn)
                                    .on_hover_text("Open saved screen")
                                    .clicked()
                                {
                                    self.viewing = Some(id.clone());
                                }
                            } else if o::button(ui, "View saved screen", true, false).clicked() {
                                self.viewing = Some(id.clone());
                            }
                            if let Some(c) = self.session.captures.iter().find(|c| &c.id == id) {
                                ui.add_space(3.);
                                label(
                                    ui,
                                    format!(
                                        "Screen at {}",
                                        o::timestamp(c.at_ms, self.session.started_at_ms)
                                    ),
                                    11.,
                                    o::MUTED,
                                );
                            }
                        });
                    });
                }
            });
            ui.add_space(10.);
        }
    }
    fn load_report_thumbnails(&mut self, ctx: &egui::Context) {
        let mut ids = items(&self.session)
            .into_iter()
            .flat_map(|i| i.frames)
            .collect::<HashSet<_>>();
        if self.report.transcript {
            ids.extend(crate::review_timeline::visible_captures(
                &self.session,
                self.dock.all_transcript_screens,
            ));
        }
        for q in self
            .session
            .notes
            .iter()
            .filter(|n| n.kind == "Question" && !n.archived)
        {
            ids.extend(crate::brief::frames(&self.session, q));
        }
        let mut loaded = 0;
        for id in ids {
            if self.dock.thumbnails.contains_key(&id) || self.report.missing_images.contains(&id) {
                continue;
            }
            if loaded >= 2 {
                ctx.request_repaint();
                break;
            }
            loaded += 1;
            if let Some(c) = self.session.captures.iter().find(|c| c.id == id) {
                if let Ok(image) = image::open(self.folder.join(&c.image)) {
                    let mut pixels = image.to_rgba8();
                    for s in self
                        .session
                        .strokes
                        .iter()
                        .filter(|s| s.frame_id == id && s.completed_at_ms > 0)
                    {
                        crate::evidence::paint(&mut pixels, s);
                    }
                    let small = image::DynamicImage::ImageRgba8(pixels)
                        .thumbnail(640, 400)
                        .to_rgba8();
                    let t = ctx.load_texture(
                        format!("report-thumb-{id}"),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [small.width() as usize, small.height() as usize],
                            small.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    );
                    self.dock.thumbnails.insert(id, t);
                } else {
                    self.report.missing_images.insert(id);
                }
            }
        }
    }
}

fn plain_markdown(ui: &mut egui::Ui, text: &str) {
    // Readable fallback for local drafts/artifacts; no raw Markdown editor.
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            ui.add_space(7.);
        } else if line.starts_with("![") {
            continue;
        } else if line.starts_with('#') {
            heading(ui, line.trim_start_matches('#').trim(), 19.);
        } else {
            label(ui, line.replace("**", ""), 14., o::INK);
        }
    }
}
fn document(s: &Session) -> String {
    let body = if s.final_report["items"].is_array() {
        edited_markdown(s)
    } else if !s.summary.trim().is_empty() {
        s.summary.clone()
    } else {
        s.local_summary()
    };
    let mut out = format!(
        "# Review brief\n\n{}\n\n{}",
        s.quick_summary.trim(),
        body.trim_start_matches("# Review report").trim()
    );
    if !s.cleanup_warning.is_empty() && !out.contains(&s.cleanup_warning) {
        out.push_str(&format!("\n\n> {}\n", s.cleanup_warning));
    }
    out
}
fn edited_markdown(s: &Session) -> String {
    let mut text = String::from("# Review report\n\n");
    for item in items(s) {
        text.push_str(&format!(
            "## {}\n\n**{}** — {}\n\n",
            item.title, item.kind, item.detail
        ));
        for id in item.frames {
            if let Some(c) = s.captures.iter().find(|c| c.id == id) {
                text.push_str(&format!("![{}]({})\n\n", id, c.image));
            }
        }
    }
    let questions = s
        .notes
        .iter()
        .filter(|n| n.author == "Agent" && n.kind == "Question" && !n.archived)
        .collect::<Vec<_>>();
    if !questions.is_empty() {
        text.push_str("## Questions and answers\n\n");
    }
    for q in questions {
        text.push_str(&format!(
            "- **{}**\n  {}\n",
            q.text,
            if q.answer.is_empty() {
                "Open — no answer recorded."
            } else {
                &q.answer
            }
        ));
        if !q.resolved && !q.answer.is_empty() {
            text.push_str("  Status: still open.\n");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn copied_brief_includes_report_and_answers_without_appending_raw_transcript() {
        let mut s = Session::default();
        s.quick_summary = "Make the choice simpler".into();
        s.final_report = serde_json::json!({"items":[{"title":"Pricing","kind":"Change","detail":"Two plans","frame_ids":[]}]});
        s.notes.push(Note {
            kind: "Question".into(),
            author: "Agent".into(),
            text: "Which plans?".into(),
            answer: "Free and Pro".into(),
            resolved: true,
            ..Default::default()
        });
        s.transcript.push(Transcript {
            words: vec![],
            visual_frames: vec![],
            started_at_ms: 1,
            ended_at_ms: 2,
            in_reply_to: None,
            note_id: None,
            at_ms: 2,
            text: "Raw transcript is separate".into(),
            confidence: 1.,
            frame_id: None,
        });
        let text = document(&s);
        assert!(text.contains("Two plans"));
        assert!(text.contains("Free and Pro"));
        assert!(!text.contains("Raw transcript is separate"));
    }
    #[test]
    fn final_items_keep_distinct_topics_and_only_saved_evidence() {
        let mut s = Session::default();
        s.captures.push(Capture {
            id: "screen".into(),
            image: "a.png".into(),
            ..Default::default()
        });
        s.final_report = serde_json::json!({"summary":"Keep both","items":[{"title":"Rename","kind":"Change","detail":"Call it Start","frame_ids":["screen","missing","screen"]},{"title":"Price","kind":"Open point","detail":"Confirm price","frame_ids":[]}]});
        let rows = items(&s);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].frames, vec!["screen"]);
        assert!(edited_markdown(&s).contains("Call it Start"));
        assert!(edited_markdown(&s).contains("Confirm price"));
    }
    #[test]
    fn live_brief_keeps_every_theme_and_questions_remain_in_ledger() {
        let mut s = Session::default();
        for i in 0..12 {
            s.live_topics.push(LiveTopic {
                id: format!("t{i}"),
                at_ms: i,
                title: format!("Topic {i}"),
                summary: "Keep this".into(),
                frame_ids: vec![],
            });
        }
        s.notes.push(Note {
            kind: "Question".into(),
            author: "Agent".into(),
            text: "Which price?".into(),
            answer: "Twenty".into(),
            resolved: true,
            ..Default::default()
        });
        assert_eq!(items(&s).len(), 12);
        assert!(edited_markdown(&s).contains("Twenty"));
    }
}
