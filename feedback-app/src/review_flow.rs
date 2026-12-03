//! Product lifecycle: library → target picker → companion → report.
use crate::{model::*, object_ui as o, report_view, Review};
use eframe::egui::{self, Color32, Pos2, Rect, RichText, Stroke, Vec2};
use std::path::PathBuf;
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Welcome,
    Selecting,
    Active,
    Report,
}
#[derive(Default)]
pub struct Flow {
    pub phase: Phase,
    pub history_loaded: bool,
    history: Vec<History>,
    pub notice: String,
}
struct History {
    folder: PathBuf,
    title: String,
    detail: String,
    cover: Option<PathBuf>,
    texture: Option<egui::TextureHandle>,
    loaded: bool,
}
impl Flow {
    pub fn initial(session: &Session, preview: bool) -> Self {
        Self {
            phase: if preview {
                Phase::Active
            } else if session.ended_at_ms.is_some() || report_view::has_content(session) {
                Phase::Report
            } else {
                Phase::Welcome
            },
            ..Default::default()
        }
    }
}
pub fn review_title(s: &Session) -> String {
    let title = s.final_report["title"]
        .as_str()
        .filter(|t| !t.trim().is_empty())
        .or_else(|| {
            s.captures
                .iter()
                .find(|c| !c.window.trim().is_empty())
                .map(|c| c.window.as_str())
        })
        .or_else(|| s.live_topics.first().map(|t| t.title.as_str()))
        .unwrap_or("Saved review");
    let title = title
        .trim_end_matches(" - Google Chrome")
        .trim_end_matches(" - Google Chrome for Testing")
        .trim();
    if title.chars().count() > 58 {
        format!("{}…", title.chars().take(57).collect::<String>())
    } else {
        title.to_owned()
    }
}
fn age(at: u64) -> String {
    let days = (now() / 86_400_000).saturating_sub(at / 86_400_000);
    match days {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        n => format!("{n} days ago"),
    }
}
impl Review {
    pub fn begin_review_selection(&mut self, ctx: &egui::Context) {
        if self.session.ended_at_ms.is_some() {
            if let Err(e) = self.new_review() {
                self.flow.notice = e;
                return;
            }
        }
        self.flow.phase = Phase::Selecting;
        self.open_settings();
        self.settings.begin_review = true;
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Minimized(false),
        );
    }
    pub fn welcome_window(&mut self, ctx: &egui::Context) {
        if !self.flow.history_loaded {
            self.flow.history_loaded = true;
            self.flow.history.clear();
            let dir = self.project.join(crate::runtime_paths::sessions());
            let mut paths: Vec<_> = std::fs::read_dir(dir)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.path().is_dir())
                .collect();
            paths.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
            for entry in paths.into_iter().take(60) {
                let file = entry.path().join("session.json");
                if std::fs::metadata(&file).is_ok_and(|m| m.len() > 8 * 1024 * 1024) {
                    continue;
                }
                let Some(s) = std::fs::read(&file)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Session>(&b).ok())
                else {
                    continue;
                };
                if s.ended_at_ms.is_none() || !report_view::has_content(&s) {
                    continue;
                }
                let cover = s.captures.iter().find_map(|c| {
                    let f = entry.path().join(&c.image);
                    f.is_file().then_some(f)
                });
                self.flow.history.push(History {
                    folder: entry.path(),
                    title: review_title(&s),
                    detail: format!(
                        "{}     {}     {} screens",
                        age(s.started_at_ms),
                        o::timestamp(s.active_duration_ms, 0),
                        s.captures.len()
                    ),
                    cover,
                    texture: None,
                    loaded: false,
                });
            }
        }
        // One local thumbnail per paint; never decode a whole library on the UI thread.
        if let Some(h) = self.flow.history.iter_mut().find(|h| !h.loaded) {
            h.loaded = true;
            if let Some(path) = &h.cover {
                if let Ok(im) = image::open(path) {
                    let small = im.thumbnail(200, 112).to_rgba8();
                    h.texture = Some(ctx.load_texture(
                        format!("library-{}", h.folder.display()),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [small.width() as usize, small.height() as usize],
                            small.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            ctx.request_repaint();
        }
        let mut new = false;
        let mut open = None;
        let mut settings = false;
        egui::TopBottomPanel::top("welcome-chrome")
            .exact_height(56.)
            .frame(
                egui::Frame::NONE
                    .fill(o::PANEL)
                    .inner_margin(egui::Margin::symmetric(24, 12)),
            )
            .show(ctx, |ui| {
                if self.flow.phase == Phase::Selecting {
                    ui.disable();
                }
                ui.horizontal(|ui| {
                    o::brand(ui);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if o::button(ui, "Settings", true, false).clicked() {
                            settings = true;
                        }
                    });
                });
            });
        self.guided_controls(ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(o::PAPER).inner_margin(30))
            .show(ctx, |ui| {
                if self.flow.phase == Phase::Selecting {
                    ui.disable();
                }
                o::enter(ui, "library-enter", self.dock.reduce_motion);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Reviews").font(o::display(25.)).color(o::INK));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if o::button(ui, "+  New review", !self.model_busy, true).clicked() {
                            new = true;
                        }
                    });
                });
                ui.add_space(19.);
                if !self.flow.notice.is_empty() {
                    ui.label(&self.flow.notice);
                    ui.add_space(10.);
                }
                egui::ScrollArea::vertical()
                    .id_salt("previous-reviews")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.flow.history.is_empty() {
                            ui.add_space(40.);
                            ui.label(
                                RichText::new("Your completed reviews will appear here.")
                                    .color(o::MUTED),
                            );
                        }
                        for h in &self.flow.history {
                            ui.push_id(&h.folder, |ui| {
                                let (r, response) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 92.),
                                    egui::Sense::click(),
                                );
                                response.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        &h.title,
                                    )
                                });
                                let hover = ctx.animate_bool_with_time(
                                    response.id.with("hover"),
                                    response.hovered(),
                                    0.10,
                                );
                                let down = ctx.animate_bool_with_time(
                                    response.id.with("down"),
                                    response.is_pointer_button_down_on(),
                                    0.06,
                                );
                                ui.painter().rect_filled(
                                    r,
                                    6.,
                                    o::mix(
                                        o::PAPER,
                                        Color32::from_gray(226),
                                        hover * 0.45 + down * 0.35,
                                    ),
                                );
                                let cover = Rect::from_center_size(
                                    Pos2::new(r.left() + 58., r.center().y),
                                    Vec2::new(104., 60.),
                                );
                                ui.painter().rect_filled(cover, 4., o::PANEL);
                                if let Some(t) = &h.texture {
                                    let size = t.size_vec2();
                                    let scale =
                                        (cover.width() / size.x).min(cover.height() / size.y);
                                    ui.painter().image(
                                        t.id(),
                                        Rect::from_center_size(cover.center(), size * scale),
                                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                                        Color32::WHITE,
                                    );
                                } else {
                                    o::icon(
                                        ui.painter(),
                                        cover.shrink2(Vec2::new(38., 16.)),
                                        o::Icon::Folder,
                                        o::MUTED,
                                    );
                                }
                                ui.painter().rect_stroke(
                                    cover,
                                    4.,
                                    Stroke::new(1_f32, o::LINE),
                                    egui::StrokeKind::Inside,
                                );
                                let text_area = Rect::from_min_max(
                                    Pos2::new(r.left() + 128., r.top() + 12.),
                                    Pos2::new(r.right() - 32., r.bottom() - 10.),
                                );
                                let painter = ui.painter().with_clip_rect(text_area);
                                painter.text(
                                    Pos2::new(text_area.left(), r.center().y - 11.),
                                    egui::Align2::LEFT_CENTER,
                                    &h.title,
                                    o::display(16.),
                                    o::INK,
                                );
                                painter.text(
                                    Pos2::new(text_area.left(), r.center().y + 14.),
                                    egui::Align2::LEFT_CENTER,
                                    &h.detail,
                                    o::body(12.),
                                    o::MUTED,
                                );
                                o::icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        Pos2::new(r.right() - 14., r.center().y),
                                        Vec2::splat(14.),
                                    ),
                                    o::Icon::Chevron,
                                    o::MUTED,
                                );
                                ui.painter().line_segment(
                                    [
                                        r.left_bottom() + Vec2::new(6., 0.),
                                        r.right_bottom() - Vec2::new(6., 0.),
                                    ],
                                    Stroke::new(1_f32, o::LINE),
                                );
                                if response.has_focus() {
                                    ui.painter().rect_stroke(
                                        r,
                                        6.,
                                        Stroke::new(1.5_f32, o::ORANGE),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                                if response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    open = Some(h.folder.clone());
                                }
                            });
                        }
                    });
            });
        if new {
            self.begin_review_selection(ctx);
        }
        if settings {
            self.open_settings();
        }
        if let Some(folder) = open {
            if let Err(e) = self.open_previous_review(folder) {
                self.flow.notice = e;
            } else {
                self.flow.phase = Phase::Report;
            }
        }
    }
}

pub fn transcript_markdown(session: &Session, folder: &std::path::Path) -> String {
    let mut out = String::from("# Review transcript\n\n");
    for entry in crate::review_timeline::entries_with_screens(session, true) {
        let time = o::timestamp(entry.at, session.started_at_ms);
        if let Some(id) = entry.frame {
            if let Some(c) = session.captures.iter().find(|c| c.id == id) {
                let marked = format!("annotated-{id}.png");
                let image = if folder.join(&marked).is_file() {
                    marked
                } else {
                    c.image.clone()
                };
                out.push_str(&format!("\n![Screen at {time}]({image})\n\n"));
            }
        } else if !entry.text.trim().is_empty() {
            let label = match entry.kind.as_str() {
                "speech" => "You",
                "question" => "Question",
                "answer" => "Answer",
                "topic" => "Topic",
                _ => "Note",
            };
            out.push_str(&format!("**{time} · {label}**\n{}\n\n", entry.text));
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_a_saved_report_never_enters_the_active_companion() {
        let mut s = Session::default();
        assert_eq!(Flow::initial(&s, false).phase, Phase::Welcome);
        s.ended_at_ms = Some(now());
        assert_eq!(Flow::initial(&s, false).phase, Phase::Report);
    }
    #[test]
    fn transcript_export_preserves_words_and_saved_evidence_links() {
        let mut s = Session::default();
        s.add_note(
            "Keep both options, for now.".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "Fixture",
        );
        s.captures.push(Capture {
            id: "f".into(),
            at_ms: now(),
            image: "frame.png".into(),
            ..Default::default()
        });
        let text = transcript_markdown(&s, std::path::Path::new("Z:/absent"));
        assert!(text.contains("Keep both options, for now.") && text.contains("](frame.png)"));
    }
}
