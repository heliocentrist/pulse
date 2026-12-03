#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod brief;
mod comment_dock;
mod companion_position;
mod conversation;
mod evidence;
mod grounding;
#[cfg(feature = "guided-review")]
#[path = "../../prototypes/guided-review/src/native.rs"]
mod guided_review;
#[cfg(not(feature = "guided-review"))]
#[path = "guided_review_disabled.rs"]
mod guided_review;
mod object_surface;
mod object_ui;
mod panel_motion;
mod partner_state;
mod report_view;
mod review_timeline;
mod runtime_paths;
mod screenshot_viewer;
mod topic;
use conversation::{Conversation, SpeechAnchor, Turn};
mod browser_bridge;
mod capture_check;
mod capture_settings;
mod review_flow;
mod review_settings;
mod review_target;
#[cfg(target_os = "windows")]
mod window_capture;
use capture_settings::CaptureMode;
mod capture_events;
mod draw_profile;
mod model;
mod platform;
mod sampling;
mod visual_buffer;
use eframe::egui::{self, Color32, Pos2, Rect, Stroke as Pen, Vec2};
use model::*;
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::{Duration, Instant},
};

pub enum Message {
    Guided(u64, serde_json::Value),
    CodexStatus(Result<serde_json::Value, String>),
    Capture(Result<Capture, String>),
    CaptureUnavailable(Option<review_target::Target>, String),
    TargetThumbnail(u64, usize, Result<egui::ColorImage, String>),
    Voice(u64, serde_json::Value),
    Model(u64, Result<serde_json::Value, String>),
    ModelPreview(u64, String),
    Topic(serde_json::Value),
    Status(String),
    Hotkey,
    HoldStart,
    HoldEnd,
    #[cfg(target_os = "macos")]
    MicrophonePermission(bool),
    CaptureProbe(sampling::Probe),
    BufferSelection(visual_buffer::Selection),
    CaptureHint(sampling::Hint),
    LiveSample {
        id: u64,
        epoch: u64,
        started_at_ms: u64,
        trigger: String,
        result: Result<serde_json::Value, String>,
    },
}
struct Review {
    settings: review_settings::Settings,
    flow: review_flow::Flow,
    guided: guided_review::State,
    session: Session,
    folder: PathBuf,
    project: PathBuf,
    tx: mpsc::Sender<Message>,
    rx: mpsc::Receiver<Message>,
    selected: Option<String>,
    textures: HashMap<String, egui::TextureHandle>,
    drawing: bool,
    viewing: Option<String>,
    viewer: screenshot_viewer::Viewer,
    hold_mode: bool,
    hold_pressed: bool,
    hold_anchor: Option<String>,
    hold_surface: object_surface::HoldSurface,
    anchor: Option<[f32; 2]>,
    active_stroke: Option<usize>,
    redo_strokes: Vec<Stroke>,
    surface_ready: u8,
    surface_image: Option<String>,
    surface_was_visible: bool,
    audio_updated: Instant,
    input: String,
    kind: String,
    status: String,
    capturing: bool,
    capture_issue: Option<String>,
    model_busy: bool,
    model_summary: bool,
    model_reconcile: bool,
    pending_report: bool,
    organizer_dirty: bool,
    semantic_deadline: Option<Instant>,
    semantic_wait_for_deadline: bool,
    semantic_flush_reason: Option<String>,
    organizer_activity: Instant,
    request_source_count: usize,
    reconciled_source_count: usize,
    partner: partner_state::Partner,
    topic: topic::Tracker,
    request_turn: Option<Turn>,
    speech_draining: bool,
    speech: Option<Child>,
    speak: bool,
    tab: String,
    report: report_view::State,
    dock: comment_dock::Dock,
    request_frame: Option<String>,
    request_question: Option<String>,
    request_has_answer: bool,
    conversation: Conversation,
    voice_epoch: u64,
    live: sampling::Live,
    live_enabled: bool,
    buffer: visual_buffer::Buffer,
    capture_mode: CaptureMode,
    last_exclusion: Instant,
    startup: bool,
    ending: Option<Instant>,
    final_report_pending: bool,
    deliverable: Option<String>,
    request_deliverable: Option<String>,
    paused: bool,
    dirty: bool,
    last_save: Instant,
}
fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--product-info") {
        println!(
            "{}",
            serde_json::json!({"deliverable":if cfg!(feature="guided-review"){"guided-review"}else{"feedback"},"guided_review":cfg!(feature="guided-review"),"sessions":runtime_paths::sessions()})
        );
        return Ok(());
    }
    #[cfg(not(feature = "guided-review"))]
    if args.iter().any(|a| a == "--handover") {
        eprintln!("Use prototypes/guided-review/start.ps1 for implementation handovers.");
        std::process::exit(2);
    }
    if args.iter().any(|a| a == "--list-review-targets") {
        println!(
            "{}",
            serde_json::to_string(&platform::capture_targets()).unwrap()
        );
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if args.iter().any(|a| a == "--macos-permissions") {
        println!("{}", platform::permissions());
        return Ok(());
    }
    let _profile_dump = draw_profile::start(&args);
    if args.get(1).map(String::as_str) == Some("--topic-replay") {
        topic::replay(
            std::path::Path::new(args.get(2).expect("input.json")),
            std::path::Path::new(args.get(3).expect("output.json")),
        )
        .expect("Topic replay failed");
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--timeline-check") {
        let session: Session =
            serde_json::from_slice(&fs::read(args.get(2).expect("session.json")).unwrap()).unwrap();
        let result = serde_json::json!({"saved_captures":session.captures.len(),
            "key_captures":review_timeline::visible_captures(&session,false),
            "all_rows":review_timeline::entries_with_screens(&session,true).len(),
            "key_rows":review_timeline::entries(&session).len()});
        fs::write(
            args.get(3).expect("output.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--followup-check") {
        let input: serde_json::Value =
            serde_json::from_slice(&fs::read(args.get(2).expect("check input")).unwrap()).unwrap();
        let folder = PathBuf::from(args.get(3).expect("isolated output"));
        let mut session: Session = serde_json::from_value(input["session"].clone()).unwrap();
        let ready = input["replay_ready_at_ms"].as_u64().unwrap();
        let stamp = now();
        for t in &mut session.transcript {
            t.started_at_ms = stamp.saturating_sub(ready.saturating_sub(t.started_at_ms));
            t.ended_at_ms = stamp.saturating_sub(ready.saturating_sub(t.ended_at_ms));
        }
        let current: Vec<String> =
            serde_json::from_value(input["current_turn_note_ids"].clone()).unwrap();
        let mut tracker = topic::Tracker::default();
        let accepted = tracker.offer_hint(&session, &input["hints"], &current, stamp, false);
        let while_speaking = tracker.publish_question(&mut session, false, false, &folder);
        let at_pause = tracker.publish_question(&mut session, true, false, &folder);
        session.save(&folder).unwrap();
        let result = serde_json::json!({"accepted":accepted,"published_while_speaking":while_speaking,"published_at_pause":at_pause,
            "questions":session.notes.iter().filter(|n|n.kind=="Question").collect::<Vec<_>>()});
        fs::write(
            folder.join("check.json"),
            serde_json::to_vec_pretty(&result).unwrap(),
        )
        .unwrap();
        println!("{result}");
        assert!(accepted && !while_speaking && at_pause);
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--buffer-check") {
        visual_buffer::check(&PathBuf::from(args.get(2).expect("isolated QA directory")));
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--capture-check") {
        capture_check::run(&PathBuf::from(args.get(2).expect("isolated QA directory")));
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--apply-brief") {
        let result = (|| -> Result<(), String> {
            let folder = PathBuf::from(args.get(2).ok_or("Missing session folder")?);
            let patch = PathBuf::from(args.get(3).ok_or("Missing result file")?);
            let path = folder.join("session.json");
            let mut session: Session =
                serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            let value: serde_json::Value =
                serde_json::from_slice(&fs::read(&patch).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if value.get("error").is_some() {
                return Err("Cannot apply a failed model result".into());
            }
            fs::copy(
                &path,
                folder.join(format!("session-before-brief-{}.json", now())),
            )
            .map_err(|e| e.to_string())?;
            let ids: Vec<_> = session
                .notes
                .iter()
                .filter(|n| n.author == "You")
                .map(|n| n.id.clone())
                .collect();
            brief::apply(&mut session, &value, &ids);
            session.summary = brief::export(&session);
            session.save(&folder)?;
            Ok(())
        })();
        match result {
            Ok(()) => println!("Brief updated; original session backed up."),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--fixture") {
        return eframe::run_native(
            "Pulse review fixture - Invite a teammate",
            eframe::NativeOptions {
                viewport: egui::ViewportBuilder::default()
                    .with_inner_size([900., 640.])
                    .with_maximized(!args.iter().any(|a| a == "--windowed")),
                ..Default::default()
            },
            Box::new(|cc| {
                cc.egui_ctx.set_visuals(egui::Visuals::light());
                Ok(Box::new(Fixture {
                    email: "alex@example.test".into(),
                    role: "Editor".into(),
                }))
            }),
        );
    }
    if args.get(1).map(String::as_str) == Some("--visual-sample") {
        let folder = PathBuf::from(args.get(2).expect("session directory"));
        let result = (|| -> Result<serde_json::Value, String> {
            let mut text = String::new();
            std::io::stdin()
                .take(1024 * 1024)
                .read_to_string(&mut text)
                .map_err(|e| e.to_string())?;
            let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
            let policy = serde_json::from_value(v["policy"].clone()).map_err(|e| e.to_string())?;
            platform::sample(
                &folder,
                policy,
                v["trigger"].as_str().unwrap_or("during"),
                platform::CaptureOptions {
                    owner_pid: v["owner_pid"].as_u64().unwrap_or(0) as u32,
                    mode: CaptureMode::parse(v["capture_mode"].as_str().unwrap_or("full_screen")),
                    target: v["target_hwnd"].as_i64().unwrap_or(0),
                },
                v["until_ms"].as_u64().unwrap_or(0),
                serde_json::from_value(v["hint"].clone()).ok(),
            )
        })()
        .unwrap_or_else(|e| serde_json::json!({"error":e}));
        print!("{}", result);
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--capture") {
        let folder = PathBuf::from(args.get(2).expect("capture directory"));
        let result = platform::capture(
            &folder,
            platform::CaptureOptions {
                owner_pid: args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0),
                mode: CaptureMode::parse(args.get(4).map(String::as_str).unwrap_or("full_screen")),
                target: args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0),
            },
        )
        .map(|c| serde_json::to_value(c).unwrap())
        .unwrap_or_else(|e| serde_json::json!({"error":e}));
        print!("{}", result);
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--hold-capture") {
        let folder = PathBuf::from(args.get(2).expect("capture directory"));
        let owner = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
        let result = platform::hold_capture(
            &folder,
            platform::CaptureOptions {
                owner_pid: owner,
                mode: CaptureMode::parse(args.get(4).map(String::as_str).unwrap_or("full_screen")),
                target: args.get(5).and_then(|s| s.parse().ok()).unwrap_or(0),
            },
        )
        .unwrap_or_else(|e| serde_json::json!({"error":e}));
        print!("{}", result);
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--browser-host")
        || args
            .get(1)
            .map(|s| s.starts_with("chrome-extension://"))
            .unwrap_or(false)
    {
        browser_bridge::serve();
        return Ok(());
    }
    let project = runtime_paths::project();
    let folder = if args.get(1).map(String::as_str) == Some("--session") {
        PathBuf::from(args.get(2).expect("session directory"))
    } else {
        project
            .join(runtime_paths::sessions())
            .join(format!("session-{}", now()))
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1060., 800.])
            .with_min_inner_size([620., 520.])
            .with_transparent(true)
            .with_title("Pulse — Review brief"),
        ..Default::default()
    };
    eframe::run_native(
        "Pulse Review",
        options,
        Box::new(move |cc| Ok(Box::new(Review::new(cc, project, folder)))),
    )
}
struct Fixture {
    email: String,
    role: String,
}
impl eframe::App for Fixture {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(90.);
            ui.horizontal(|ui| {
                ui.add_space(140.);
                ui.vertical(|ui| {
                    ui.set_max_width(640.);
                    ui.heading(egui::RichText::new("Invite a teammate").size(34.));
                    ui.add_space(14.);
                    ui.label("Share the workspace and keep the project moving.");
                    ui.add_space(40.);
                    ui.label("Teammate email");
                    ui.add(egui::TextEdit::singleline(&mut self.email).desired_width(420.));
                    ui.add_space(28.);
                    ui.label("Workspace role");
                    egui::ComboBox::from_id_salt("fixture-role")
                        .selected_text(&self.role)
                        .show_ui(ui, |ui| {
                            for role in ["Editor", "Viewer", "Administrator"] {
                                ui.selectable_value(&mut self.role, role.into(), role);
                            }
                        });
                    ui.add_space(45.);
                    let _ = ui.button("Send invitation (fixture only)");
                    ui.add_space(16.);
                    ui.label("Synthetic local example. No invitation is sent.");
                });
            });
        });
    }
}
impl Review {
    fn new(cc: &eframe::CreationContext<'_>, project: PathBuf, folder: PathBuf) -> Self {
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = object_ui::PAPER;
        visuals.window_fill = object_ui::PAPER;
        visuals.override_text_color = Some(object_ui::INK);
        visuals.selection.bg_fill = Color32::from_rgb(224, 225, 228);
        visuals.selection.stroke.color = object_ui::INK;
        cc.egui_ctx.set_visuals(visuals);
        cc.egui_ctx.enable_accesskit();
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8., 8.);
        style.spacing.button_padding = Vec2::new(10., 7.);
        style
            .text_styles
            .insert(egui::TextStyle::Body, egui::FontId::proportional(14.));
        style
            .text_styles
            .insert(egui::TextStyle::Button, egui::FontId::proportional(13.));
        style
            .text_styles
            .insert(egui::TextStyle::Small, egui::FontId::proportional(12.));
        style.animation_time = 0.12;
        style.visuals.widgets.inactive.bg_fill = object_ui::PANEL;
        style.visuals.widgets.inactive.weak_bg_fill = object_ui::PANEL;
        style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1_f32, object_ui::LINE);
        style.visuals.widgets.hovered.bg_fill = Color32::WHITE;
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_gray(231);
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1_f32, object_ui::MUTED);
        style.visuals.widgets.active.bg_fill = Color32::from_gray(216);
        style.visuals.widgets.active.weak_bg_fill = Color32::from_gray(216);
        style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1_f32, object_ui::INK);
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1_f32, object_ui::LINE);
        cc.egui_ctx.set_style(style);
        object_ui::install(&cc.egui_ctx);
        let session: Session = fs::read(folder.join("session.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let mut session: Session = session;
        session.set_context(None, now());
        // Old saved strokes predate timing. Treat those as finished historical marks.
        for (index, stroke) in session.strokes.iter_mut().enumerate() {
            if stroke.id.is_empty() {
                stroke.id = format!("legacy-{}-{index}", stroke.frame_id);
                stroke.completed_at_ms = session.started_at_ms.max(1);
            }
        }
        // Launch ready, never open the microphone without an explicit action.
        let paused = true;
        let tab = if session.ended_at_ms.is_some() {
            "Summary"
        } else {
            "Review"
        }
        .into();
        let selected = session.captures.last().map(|c| c.id.clone());
        // Visual QA only: inspect the real hold surface without holding a key
        // through automation. Normal sessions always start with drawing off.
        let hold_preview = ((std::env::args().any(|a| a == "--ui-preview")
            && std::env::args().any(|a| a == "--hold-preview"))
            || (std::env::args().any(|a| a == "--hold-benchmark")
                && paused
                && std::env::args().any(|a| a == "--profile-draw")))
            && selected.is_some();
        let (tx, rx) = mpsc::channel();
        let semantic_pending = fs::read(folder.join(".semantic-state.json"))
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .is_some_and(|v| v["pending"].as_array().is_some_and(|p| !p.is_empty()));
        platform::capture_hotkey(tx.clone(), cc.egui_ctx.clone());
        capture_events::watch(tx.clone(), cc.egui_ctx.clone());
        let capture_mode = review_target::load()
            .map(|t| t.mode)
            .unwrap_or_else(|| capture_settings::load(&project));
        capture_events::target(capture_mode);
        let buffered = capture_settings::buffered(&project);
        let automatic_capture = capture_settings::automatic(&project) && !buffered;
        let flow = review_flow::Flow::initial(
            &session,
            std::env::args().any(|a| a == "--ui-preview")
                && !std::env::args().any(|a| a == "--flow-preview"),
        );
        Self {
            flow,
            session,
            folder,
            project,
            capture_mode,
            settings: Default::default(),
            guided: guided_review::State::initial(),
            tx,
            rx,
            selected,
            textures: HashMap::new(),
            drawing: hold_preview,
            viewing: None,
            viewer: Default::default(),
            hold_mode: hold_preview,
            hold_pressed: hold_preview,
            hold_anchor: None,
            hold_surface: Default::default(),
            anchor: None,
            active_stroke: None,
            redo_strokes: vec![],
            surface_ready: 0,
            surface_image: None,
            surface_was_visible: false,
            audio_updated: Instant::now(),
            input: String::new(),
            kind: "Change".into(),
            status: "Capture a screen, then point, draw and think aloud.".into(),
            capturing: false,
            capture_issue: None,
            model_busy: false,
            model_summary: false,
            model_reconcile: false,
            pending_report: false,
            organizer_dirty: false,
            semantic_deadline: semantic_pending.then(|| Instant::now() + Duration::from_secs(2)),
            semantic_wait_for_deadline: false,
            semantic_flush_reason: None,
            organizer_activity: Instant::now(),
            request_source_count: 0,
            reconciled_source_count: 0,
            partner: partner_state::Partner::default(),
            topic: topic::Tracker::default(),
            request_turn: None,
            speech_draining: false,
            speech: None,
            speak: false,
            tab,
            report: Default::default(),
            dock: {
                let mut dock = comment_dock::Dock::new(platform::reduce_motion());
                if std::env::args().any(|a| a == "--ui-preview")
                    && !std::env::args().any(|a| a == "--report-preview")
                {
                    dock.active = Some(comment_dock::Pane::Recap);
                    dock.expanded = true;
                    dock.transcript_tab = std::env::args().any(|a| a == "--transcript-preview");
                }
                dock
            },
            request_frame: None,
            request_question: None,
            request_has_answer: false,
            conversation: Conversation::default(),
            voice_epoch: 0,
            live: sampling::Live::default(),
            live_enabled: automatic_capture,
            buffer: visual_buffer::Buffer::new(buffered),
            last_exclusion: Instant::now() - Duration::from_secs(2),
            paused,
            startup: true,
            ending: None,
            final_report_pending: false,
            deliverable: None,
            request_deliverable: None,

            dirty: false,
            last_save: Instant::now(),
        }
    }
    fn can_new_review(&self) -> bool {
        self.session.ended_at_ms.is_some()
            && self.ending.is_none()
            && !self.model_busy
            && !self.final_report_pending
            && !self.guided.exporting
            && !self.guided.preparing
            && !self.capturing
            && !self.drawing
            && !self.hold_mode
            && !self.speech_draining
    }
    fn new_review(&mut self) -> Result<(), String> {
        if !self.can_new_review() {
            return Err("Finish the current review first.".into());
        }
        // Persist before replacing any working state; never delete the old review.
        self.session.save(&self.folder)?;
        let previous = self.folder.clone();
        let mut stamp = now();
        let parent = self.folder.parent().ok_or("No session directory")?;
        let mut folder = parent.join(format!("session-{stamp}"));
        while folder.exists() {
            stamp += 1;
            folder = parent.join(format!("session-{stamp}"));
        }
        let session = Session {
            started_at_ms: stamp,
            companion_anchor: self.session.companion_anchor,
            ..Default::default()
        };
        session.save(&folder)?;
        self.reset_review(session, folder);
        self.report = report_view::State::fresh(previous);
        Ok(())
    }
    fn open_previous_review(&mut self, folder: PathBuf) -> Result<(), String> {
        if !self.paused
            || (self.session.ended_at_ms.is_none() && report_view::has_content(&self.session))
            || self.model_busy
            || self.capturing
            || self.speech_draining
        {
            return Err("Finish the current review before opening another.".into());
        }
        let saved: Session = serde_json::from_slice(
            &fs::read(folder.join("session.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        if saved.ended_at_ms.is_none() {
            return Err("This review has not finished yet.".into());
        }
        self.session.save(&self.folder)?;
        self.reset_review(saved, folder);
        Ok(())
    }
    fn reset_review(&mut self, session: Session, folder: PathBuf) {
        self.capture_issue = None;
        let request_id = self.partner.request_id + 1;
        self.stop_speech();
        self.voice_epoch += 1;
        self.buffer = visual_buffer::Buffer::new(self.buffer.enabled);
        self.topic = Default::default();
        self.partner = partner_state::Partner {
            request_id,
            ..Default::default()
        };
        self.guided = Default::default();
        self.session = session;
        self.flow = review_flow::Flow::initial(&self.session, false);
        self.folder = folder;
        self.selected = None;
        self.textures.clear();
        self.viewing = None;
        self.viewer = Default::default();
        self.drawing = false;
        self.hold_mode = false;
        self.hold_pressed = false;
        self.hold_anchor = None;
        self.hold_surface = Default::default();
        self.anchor = None;
        self.active_stroke = None;
        self.redo_strokes.clear();
        self.surface_ready = 0;
        self.surface_image = None;
        self.surface_was_visible = false;
        self.input.clear();
        self.dock = comment_dock::Dock::new(self.dock.reduce_motion);
        self.live = Default::default();
        self.conversation.clear();
        self.request_turn = None;
        self.request_frame = None;
        self.request_question = None;
        self.request_has_answer = false;
        self.request_source_count = 0;
        self.reconciled_source_count = 0;
        self.model_busy = false;
        self.model_summary = false;
        self.model_reconcile = false;
        self.pending_report = false;
        self.organizer_dirty = false;
        self.semantic_deadline = None;
        self.semantic_wait_for_deadline = false;
        self.semantic_flush_reason = None;
        self.speech_draining = false;
        self.ending = None;
        self.final_report_pending = false;
        self.deliverable = None;
        self.request_deliverable = None;
        self.paused = true;
        self.report = Default::default();
        self.tab = "Summary".into();
        self.dirty = false;
        self.last_save = Instant::now();
        self.status = "Review loaded. Microphone paused.".into();
    }
    fn save(&mut self) {
        match self.session.save(&self.folder) {
            Ok(()) => {
                self.dirty = false;
                self.last_save = Instant::now();
            }
            Err(e) => self.status = format!("Could not save session: {e}"),
        }
    }
    fn set_capture_mode(&mut self, mode: CaptureMode) {
        if mode == self.capture_mode {
            return;
        }
        match capture_settings::save(&self.project, mode) {
            Ok(()) => {
                self.capture_mode = mode;
                capture_events::target(mode);
                self.live.policy = Default::default();
                self.live.in_flight = None;
                self.live.hint = None;
                self.live.next = Instant::now();
                if self.live.context().is_some() {
                    self.live.trigger = Some("resume".into());
                }
                self.status = format!("Capture area: {}", mode.label());
            }
            Err(e) => self.status = format!("Could not save capture setting: {e}"),
        }
    }
    fn open_settings(&mut self) {
        self.settings.open = true;
        self.settings.begin_review = false;
        self.settings.status.clear();
        self.settings.refresh_targets(platform::capture_targets());
        let config: serde_json::Value = fs::read(self.project.join(".pulse/review-settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        self.settings.backend = config["backend"].as_str().unwrap_or("openrouter").into();
    }
    fn review_settings(&mut self, ctx: &egui::Context) {
        self.settings
            .prepare_thumbnails(self.tx.clone(), ctx.clone());
        let action = self.settings.show(ctx);
        if self.flow.phase == review_flow::Phase::Selecting && !self.settings.open {
            self.flow.phase = if self.session.recording_started {
                review_flow::Phase::Active
            } else {
                review_flow::Phase::Welcome
            };
        }
        if action.refresh {
            self.settings.refresh_targets(platform::capture_targets());
        }
        if let Some(target) = action.target {
            if !self.paused || self.capturing || self.drawing {
                self.settings.status = "Pause the review before changing its target.".into();
            } else {
                match platform::validate_target(&target)
                    .and_then(|_| review_target::save(&target))
                    .and_then(|_| capture_settings::save(&self.project, target.mode))
                {
                    Ok(()) => {
                        self.capture_issue = None;
                        self.session
                            .agent_updates
                            .retain(|u| u.kind != "capture_status");
                        self.guided.target_confirmed = true;
                        self.capture_mode = target.mode;
                        capture_events::target(target.mode);
                        self.buffer = visual_buffer::Buffer::new(self.buffer.enabled);
                        self.live = Default::default();
                        self.settings.status = format!(
                            "Reviewing {}. Capture stays locked to this target.",
                            target.title
                        );
                        if action.start {
                            if !self.session.recording_started
                                && !report_view::has_content(&self.session)
                                && !self.session.review_plan.is_object()
                            {
                                self.session.started_at_ms = now();
                            }
                            self.dock.close();
                            self.settings.open = false;
                            self.settings.begin_review = false;
                            self.settings.cancel_thumbnails();
                            self.flow.phase = review_flow::Phase::Active;
                            self.toggle_pause(ctx);
                            ctx.send_viewport_cmd_to(
                                egui::ViewportId::ROOT,
                                egui::ViewportCommand::Minimized(true),
                            );
                        }
                    }
                    Err(e) => self.settings.status = e,
                }
            }
        }
        if action.check {
            let send = self.tx.clone();
            let context = ctx.clone();
            let project = self.project.clone();
            std::thread::spawn(move || {
                let result = (|| -> Result<serde_json::Value, String> {
                    let mut cmd = Command::new(runtime_paths::python(&project));
                    cmd.arg(project.join("feedback-app/scripts/codex_transport.py"))
                        .stdout(Stdio::piped())
                        .stderr(Stdio::null());
                    platform::no_console(&mut cmd);
                    let output = cmd.output().map_err(|e| e.to_string())?;
                    serde_json::from_slice(&output.stdout).map_err(|_| {
                        "Codex check failed. Install Codex CLI and run codex login.".into()
                    })
                })();
                let _ = send.send(Message::CodexStatus(result));
                context.request_repaint();
            });
        }
        if let Some(value) = action.backend {
            let key = "backend";
            if !self.paused || self.model_busy || self.speech_draining {
                self.settings.status =
                    "Pause and let the current model request finish before changing connection."
                        .into();
                return;
            }
            match capture_settings::save_value(&self.project, key, value.clone().into()) {
                Ok(()) => {
                    self.settings.backend = value;
                    self.voice_epoch += 1;
                    self.topic = Default::default();
                    self.partner.model_error = None;
                    self.settings.status="AI connection saved. Resume when ready; there is no automatic provider fallback.".into();
                }
                Err(e) => self.settings.status = e,
            }
        }
    }
    fn set_automatic_capture(&mut self, enabled: bool) {
        match capture_settings::save_buffered(&self.project, enabled)
            .and_then(|_| capture_settings::save_automatic(&self.project, false))
        {
            Ok(()) => {
                self.buffer.enabled = enabled;
                self.live_enabled = false;
                self.live = sampling::Live::default();
                self.buffer
                    .configure(false, self.drawing || self.hold_mode, self.capture_mode);
                self.status = if enabled {
                    "Local visual buffer on while speaking; only relevant frames enter the brief."
                } else {
                    "Automatic visual context off. Explicit captures remain available."
                }
                .into();
            }
            Err(e) => self.status = format!("Could not save capture setting: {e}"),
        }
    }
    fn capture_unavailable(&mut self, ctx: &egui::Context, error: String) {
        if !self.paused {
            self.toggle_pause(ctx);
        }
        self.hold_mode = false;
        self.hold_pressed = false;
        self.buffer.configure(false, false, self.capture_mode);
        self.capture_issue = Some(error.clone());
        self.session
            .agent_updates
            .retain(|u| u.kind != "capture_status");
        self.session.agent_updates.push(AgentUpdate {
            id: "capture-unavailable".into(),
            at_ms: now(),
            text: error.clone(),
            kind: "capture_status".into(),
            item_id: None,
            in_reply_to: None,
            frame_id: None,
            confirmed: false,
        });
        if !self.settings.open {
            self.open_settings();
        }
        self.settings.begin_review = true;
        self.flow.phase = review_flow::Phase::Selecting;
        self.settings.status = error.clone();
        self.status = format!("Screen capture needs attention: {error}");
        self.dirty = true;
    }
    fn capture(&mut self, ctx: &egui::Context) {
        if self.capturing || self.session.ended_at_ms.is_some() || self.ending.is_some() {
            return;
        }
        if let Err(error) = platform::validate_capture_target() {
            self.capture_unavailable(ctx, error);
            return;
        }
        self.settings.cancel_thumbnails();
        self.viewing = None;
        self.buffer.configure(false, true, self.capture_mode);
        self.capturing = true;
        self.status = format!("Capturing {}…", self.capture_mode.label().to_lowercase());
        let mode = self.capture_mode;
        let target = platform::review_target(std::process::id());
        self.drawing = false;
        // The companion is already excluded from capture. Minimizing the root
        // during a hold can trigger an unnecessary desktop transition.
        if !self.hold_mode {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let folder = self.folder.clone();
        let holding = self.hold_mode;
        let owner_pid = std::process::id();
        let send = self.tx.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(if holding { 20 } else { 450 }));
            let result = (|| {
                let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
                command
                    .args([
                        if holding {
                            "--hold-capture"
                        } else {
                            "--capture"
                        },
                        folder.to_str().ok_or("Invalid session path")?,
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                platform::no_console(&mut command);
                command.args([
                    owner_pid.to_string(),
                    mode.key().to_string(),
                    target.to_string(),
                ]);
                let child = command.spawn().map_err(|e| e.to_string())?;
                let output = bounded_output(child, 15)?;
                let value: serde_json::Value =
                    serde_json::from_slice(&output).map_err(|e| e.to_string())?;
                if let Some(e) = value.get("error") {
                    return Err(e.to_string());
                }
                if holding {
                    if let Ok(probe) = serde_json::from_value(value["probe"].clone()) {
                        let _ = send.send(Message::CaptureProbe(probe));
                    }
                    serde_json::from_value(value["capture"].clone()).map_err(|e| e.to_string())
                } else {
                    serde_json::from_value(value).map_err(|e| e.to_string())
                }
            })();
            let _ = send.send(Message::Capture(result));
            context.request_repaint();
        });
    }
    fn listen(&mut self, ctx: &egui::Context) {
        if self.session.ended_at_ms.is_some() || self.ending.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        match platform::prepare_microphone(self.tx.clone(), ctx.clone()) {
            platform::MicPermission::Ready => {}
            platform::MicPermission::Prompting => {
                self.paused = true;
                self.partner.speech_error = None;
                self.status =
                    "Allow microphone access in the macOS prompt to start listening…".into();
                return;
            }
            platform::MicPermission::Denied(error) => {
                self.paused = true;
                self.partner.speech_error = Some(error.clone());
                self.status = error;
                return;
            }
        }
        self.buffer
            .start(&self.folder, self.tx.clone(), ctx.clone());
        self.topic
            .start(&self.project, self.tx.clone(), ctx.clone());
        self.voice_epoch += 1;
        self.live = sampling::Live::default();
        self.conversation.speech = None;
        if let Some(mut child) = self.speech.take() {
            let _ = child.kill();
            let _ = child.wait();
            self.status = "Listening stopped.".into();
            return;
        }
        self.partner.speech_ready = false;
        self.partner.speech_error = None;
        self.partner.partial.clear();
        let mut cmd = Command::new(runtime_paths::python(&self.project));
        cmd.arg("-u")
            .arg(self.project.join("feedback-app/scripts/speech_stream.py"));
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        platform::no_console(&mut cmd);
        match cmd.spawn() {
            Ok(mut child) => {
                let epoch = self.voice_epoch;
                let output = child.stdout.take().unwrap();
                self.speech = Some(child);
                let send = self.tx.clone();
                let context = ctx.clone();
                std::thread::spawn(move || {
                    for line in BufReader::new(output).lines().map_while(Result::ok) {
                        if let Ok(value) = serde_json::from_str(&line) {
                            if send.send(Message::Voice(epoch, value)).is_err() {
                                break;
                            }
                            context.request_repaint();
                        }
                    }
                    let _ = send.send(Message::Voice(epoch, serde_json::json!({"type":"closed"})));
                    context.request_repaint();
                });
                self.status = "Connecting streaming speech…".into();
            }
            Err(_) => {
                let text =
                    "Could not start speech. Run feedback-app/setup.ps1 to install dependencies."
                        .to_string();
                self.partner.speech_error = Some(text.clone());
                self.paused = true;
                self.status = text;
            }
        }
    }
    fn stop_speech(&mut self) {
        self.partner.speech_ready = false;
        self.partner.partial.clear();
        if let Some(mut child) = self.speech.take() {
            self.speech_draining = true;
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(b"{\"type\":\"stop\"}\n");
                let _ = input.flush();
            }
            std::thread::spawn(move || {
                let at = Instant::now();
                loop {
                    if matches!(child.try_wait(), Ok(Some(_))) {
                        break;
                    }
                    if at.elapsed() > Duration::from_secs(5) {
                        let _ = child.kill();
                        let _ = child.wait();
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            });
        }
    }
    fn toggle_pause(&mut self, ctx: &egui::Context) {
        #[cfg(feature = "guided-review")]
        if self.paused
            && (self.guided.preparing
                || (self.session.review_plan.is_object()
                    && self.session.review_plan["selected_change_ids"]
                        .as_array()
                        .is_none_or(|ids| ids.is_empty())))
        {
            self.guided.notice =
                "Wait for preparation, then select at least one change to review.".into();
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            return;
        }
        #[cfg(feature = "guided-review")]
        if self.paused
            && self.session.review_plan.is_object()
            && !self.guided.target_confirmed
            && !std::env::args().any(|a| a == "--ui-preview")
        {
            self.open_settings();
            self.settings.status =
                "Choose the preview browser window for this review, then start the microphone."
                    .into();
            return;
        }
        if self.session.ended_at_ms.is_some() || self.ending.is_some() {
            self.status = "Review finished. Start a new review to record again.".into();
            return;
        }
        if self.paused && !std::env::args().any(|a| a == "--ui-preview") {
            if self.flow.phase != review_flow::Phase::Active {
                self.begin_review_selection(ctx);
                return;
            }
            if let Err(error) = platform::validate_capture_target() {
                self.capture_unavailable(ctx, error);
                return;
            }
        }
        if std::env::args().any(|a| a == "--ui-preview") {
            self.paused = !self.paused;
            self.partner.speech_ready = !self.paused;
            self.session.recording_started |= !self.paused;
            return;
        }
        if self.speech_draining {
            self.status = "Finishing the last speech segment…".into();
            return;
        }
        if self.paused {
            self.paused = false;
            self.session.recording_started = true;
            self.dirty = true;
            if self.speech.is_none() {
                self.listen(ctx);
            }
        } else {
            self.paused = true;
            self.live = sampling::Live::default();
            self.drawing = false;
            self.stop_speech();
            self.status = "Paused. Voice and screen sampling are stopped.".into();
        }
    }
    fn end_review(&mut self) {
        if self.ending.is_some() || self.session.ended_at_ms.is_some() {
            return;
        }
        self.flow.phase = review_flow::Phase::Report;
        self.flow.history_loaded = false;
        self.add_input();
        self.finish_stroke();
        self.paused = true;
        self.buffer.configure(false, true, self.capture_mode);
        self.dock.close();
        self.report.editing = false;
        self.topic.finishing = true;
        self.guided.auto_export = self.session.review_plan.is_object();
        self.ending = Some(Instant::now());
        self.stop_speech();
        self.status = "Finishing the current thought…".into();
        self.drawing = false;
        self.finish_stroke();
    }
    fn advance_ending(&mut self, ctx: &egui::Context) {
        if let Some(at) = self.ending {
            if at.elapsed() < Duration::from_secs(6)
                && (self.speech_draining
                    || self.conversation.speech.is_some()
                    || self.live.blocks_dispatch())
            {
                return;
            }
            if at.elapsed() < Duration::from_secs(12) && self.topic.pending_final(&self.session) {
                self.topic.tick(
                    &self.session,
                    "",
                    self.partner.input_revision,
                    self.voice_epoch,
                    false,
                    &self.folder,
                );
                return;
            }
            if self.model_busy {
                return;
            }
            self.ending = None;
            self.paused = true;
            self.voice_epoch += 1;
            self.stop_speech();
            self.speech_draining = false; // Old recognizer events are now invalidated.
            self.live = sampling::Live::default();
            self.conversation.clear();
            self.session.ended_at_ms = Some(now());
            self.session.summary = self.session.local_summary();
            self.final_report_pending =
                !self.session.notes.is_empty() || !self.session.transcript.is_empty();
            self.tab = "Summary".into();
            self.dock.close();
            self.dirty = true;
            self.save();
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
        }
        if self.final_report_pending && !self.model_busy {
            self.final_report_pending = false;
            self.request_model(true, ctx);
        }
    }
    fn sample_live(&mut self, ctx: &egui::Context) {
        if self.paused
            || !self.partner.speech_ready
            || self.speech.is_none()
            || !self.live_enabled
            || self.drawing
            || self.capturing
            || !self.live.ready()
        {
            return;
        }
        let Some(started_at_ms) = self.live.context() else {
            return;
        };
        let Some(until_ms) = self.live.capture_until_ms() else {
            return;
        };
        let trigger = self.live.trigger.take().unwrap_or_else(|| {
            if self.live.speaking.is_some() {
                "during"
            } else {
                "speech_end"
            }
            .into()
        });
        let id = now();
        let epoch = self.voice_epoch;
        self.live.scheduled(id);
        let input = serde_json::json!({"policy":self.live.policy,"trigger":trigger,"owner_pid":std::process::id(),
            "until_ms":until_ms,"hint":self.live.hint.take(),"capture_mode":self.capture_mode,"target_hwnd":platform::review_target(std::process::id())});
        let folder = self.folder.clone();
        let send = self.tx.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| -> Result<serde_json::Value, String> {
                let mut command = Command::new(std::env::current_exe().map_err(|e| e.to_string())?);
                command
                    .arg("--visual-sample")
                    .arg(folder)
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                platform::no_console(&mut command);
                let mut child = command.spawn().map_err(|e| e.to_string())?;
                if let Some(mut input_pipe) = child.stdin.take() {
                    input_pipe
                        .write_all(&serde_json::to_vec(&input).unwrap())
                        .map_err(|e| e.to_string())?;
                }
                let value: serde_json::Value = serde_json::from_slice(&bounded_output(child, 8)?)
                    .map_err(|e| e.to_string())?;
                if let Some(error) = value["error"].as_str() {
                    return Err(error.into());
                }
                Ok(value)
            })();
            let _ = send.send(Message::LiveSample {
                id,
                epoch,
                started_at_ms,
                trigger,
                result,
            });
            context.request_repaint();
        });
    }
    fn speech_anchor(&self, started_at_ms: u64) -> SpeechAnchor {
        let context = self.session.context_at(started_at_ms);
        let focused = context
            .as_ref()
            .and_then(|c| c.note_id.as_ref())
            .and_then(|id| self.session.notes.iter().find(|n| &n.id == id));
        SpeechAnchor {
            frame_id: if self.drawing {
                self.selected.clone()
            } else {
                context
                    .as_ref()
                    .and_then(|c| c.frame_id.clone())
                    .or_else(|| focused.and_then(|n| n.frame_id.clone()))
                    .or_else(|| {
                        if self.live_enabled {
                            self.hold_anchor.clone()
                        } else {
                            // A reference to the most recent explicit capture,
                            // not a claim about pixels currently on the screen.
                            self.session
                                .captures
                                .iter()
                                .filter(|c| c.at_ms <= started_at_ms)
                                .max_by_key(|c| c.at_ms)
                                .map(|c| c.id.clone())
                        }
                    })
            },
            point: if self.drawing {
                self.anchor
            } else {
                focused.and_then(|n| n.point)
            },
            context,
            started_at_ms,
            received_at: Instant::now(),
        }
    }
    fn queue_note(
        &mut self,
        id: String,
        context: Option<InteractionContext>,
        frame: Option<String>,
    ) {
        self.partner.input_revision += 1;
        self.organizer_dirty = true;
        self.organizer_activity = Instant::now();

        let mut turn = Turn::new(context, frame, Instant::now());
        turn.note_ids.push(id);
        self.conversation.enqueue(turn);
    }
    fn selected_capture(&self) -> Option<&Capture> {
        self.selected
            .as_ref()
            .and_then(|id| self.session.captures.iter().find(|c| &c.id == id))
    }
    fn add_input(&mut self) {
        if self.input.trim().is_empty() {
            return;
        }
        self.session.add_note(
            std::mem::take(&mut self.input),
            self.kind.clone(),
            "You",
            self.selected.as_deref(),
            self.anchor,
            "typed",
        );
        if let Some(note) = self.session.notes.last() {
            self.queue_note(
                note.id.clone(),
                self.session.current_context.clone(),
                self.selected.clone(),
            );
        }
        self.dirty = true;
        self.save();
    }
    fn semantic_flush_due(&self) -> Option<&'static str> {
        let deadline = self.semantic_deadline?;
        if self.model_busy
            || self.partner.model_error.is_some()
            || self.capturing
            || self.drawing
            || self.conversation.has_pending()
            || self.live.blocks_dispatch()
        {
            return None;
        }
        if Instant::now() >= deadline {
            return Some("deadline");
        }
        let quiet = !self.semantic_wait_for_deadline
            && self.conversation.speech.is_none()
            && self.partner.partial.is_empty()
            && self.organizer_activity.elapsed() >= Duration::from_millis(1800);
        quiet.then_some("silence")
    }
    fn request_model(&mut self, summary: bool, ctx: &egui::Context) {
        // Final synthesis reads the complete narration directly; no live flush or
        // item-repair pass is needed before asking for the final report.
        self.request_model_mode(summary, false, ctx);
    }
    fn request_model_mode(&mut self, summary: bool, reconcile: bool, ctx: &egui::Context) {
        if std::env::args().any(|a| a == "--ui-preview") {
            self.status = "Visual preview: model requests are disabled.".into();
            return;
        }
        if self.model_busy {
            return;
        }
        self.add_input();
        if self.session.notes.is_empty() && self.session.strokes.is_empty() {
            self.conversation.clear();
            self.status = "Capture an observation first.".into();
            return;
        }
        if !summary && !reconcile && self.buffer.prepare(&self.session) {
            self.status = "Selecting the view from when you spoke…".into();
            return;
        }
        if self.live.blocks_dispatch() {
            self.status = "Waiting for the current screen sample to finish…".into();
            return;
        }
        if self.active_stroke.is_some() {
            self.status = "Finish the mark first; I’ll include the complete drawing.".into();
            return;
        }
        self.save();
        let stamp = now();
        let turn = if reconcile || summary {
            None
        } else {
            self.conversation.pop_batch()
        };
        let context = turn.as_ref().and_then(|t| t.context.clone()).or_else(|| {
            if turn.is_none() {
                self.session.current_context.clone()
            } else {
                None
            }
        });
        let transcripts: Vec<_> = self
            .session
            .transcript
            .iter()
            .filter(|t| {
                summary
                    || reconcile
                    || turn
                        .as_ref()
                        .map(|turn| {
                            t.note_id
                                .as_ref()
                                .map(|id| turn.note_ids.contains(id))
                                .unwrap_or(false)
                        })
                        .unwrap_or(false)
            })
            .collect();
        let buffered_speech_turn = self.buffer.enabled && turn.is_some() && !transcripts.is_empty();
        let mut preferred: Vec<String> = transcripts
            .iter()
            .flat_map(|t| t.visual_frames.clone())
            .collect();
        if let Some(turn) = &turn {
            for id in &turn.stroke_ids {
                if let Some(stroke) = self.session.strokes.iter().find(|s| &s.id == id) {
                    preferred.push(stroke.frame_id.clone());
                }
            }
        }
        if let Some(id) = context.as_ref().and_then(|c| c.frame_id.clone()) {
            preferred.push(id);
        }
        preferred.sort_by_key(|id| {
            self.session
                .captures
                .iter()
                .find(|c| &c.id == id)
                .map(|c| c.at_ms)
                .unwrap_or(0)
        });
        preferred.dedup();
        let frame = preferred.last().cloned().or_else(|| {
            if buffered_speech_turn {
                return None;
            }
            turn.as_ref()
                .map(|t| t.frame_id.clone())
                .unwrap_or_else(|| self.selected.clone())
        });
        let visuals = if summary
            || reconcile
            || (buffered_speech_turn && preferred.is_empty() && frame.is_none())
        {
            serde_json::json!([])
        } else {
            match evidence::prepare(
                &self.session,
                &self.folder,
                frame.as_deref(),
                &preferred,
                stamp,
            ) {
                Ok(v) => v,
                Err(e) => {
                    if let Some(t) = turn {
                        self.conversation.enqueue(t);
                    }
                    self.status = format!("Could not prepare drawing: {e}");
                    return;
                }
            }
        };
        let input = self.folder.join(format!("request-{stamp}.json"));
        let output = input.with_extension("result.json");
        let mut snapshot = self.session.clone();
        // A previous capture selected in the UI is not evidence of the current spoken view.
        if buffered_speech_turn {
            for t in &mut snapshot.transcript {
                if turn.as_ref().is_some_and(|turn| {
                    t.note_id
                        .as_ref()
                        .is_some_and(|id| turn.note_ids.contains(id))
                }) {
                    if t.frame_id
                        .as_ref()
                        .is_some_and(|id| !preferred.contains(id))
                    {
                        t.frame_id = None;
                    }
                    if let Some(n) = snapshot
                        .notes
                        .iter_mut()
                        .find(|n| Some(&n.id) == t.note_id.as_ref())
                    {
                        if n.frame_id
                            .as_ref()
                            .is_some_and(|id| !preferred.contains(id))
                        {
                            n.frame_id = None;
                            n.point = None;
                            n.element = None;
                        }
                    }
                }
            }
        }
        snapshot.strokes.retain(|s| s.completed_at_ms > 0);
        for stroke in &mut snapshot.strokes {
            if stroke.points.len() > 128 {
                let len = stroke.points.len();
                stroke.points = (0..128)
                    .map(|i| stroke.points[i * (len - 1) / 127])
                    .collect();
            }
        }
        let question = Session::question_id(context.as_ref());
        let timeline:Vec<_> = transcripts.iter().map(|t| {
            let moments:Vec<_> = self.session.visual_moments.iter().filter(|m| m.speech_started_at_ms == t.started_at_ms).map(|m| {
                serde_json::json!({"frame_id":m.frame_id,"at_ms":m.at_ms,"relative_to_speech_start_ms":m.at_ms as i64-t.started_at_ms as i64,"reason":m.reason,
                "observed_until_ms":self.session.captures.iter().find(|c|c.id==m.frame_id).and_then(|c|c.observed_until_ms),
                "image_attached":visuals.as_array().unwrap().iter().any(|v|v["frame_id"].as_str() == Some(&m.frame_id))})
            }).collect();
            serde_json::json!({"note_id":t.note_id,"text":t.text,"started_at_ms":t.started_at_ms,"ended_at_ms":t.ended_at_ms,"screenshots":moments})
        }).collect();
        let deliverable = if reconcile {
            None
        } else {
            self.deliverable.take()
        };
        let grounding_note_ids = turn
            .as_ref()
            .map(|t| t.note_ids.clone())
            .unwrap_or_else(|| {
                transcripts
                    .iter()
                    .filter_map(|t| t.note_id.clone())
                    .collect()
            });
        let grounding_stroke_ids =
            turn.as_ref()
                .map(|t| t.stroke_ids.clone())
                .unwrap_or_else(|| {
                    if summary || deliverable.is_some() {
                        snapshot.strokes.iter().map(|s| s.id.clone()).collect()
                    } else {
                        vec![]
                    }
                });
        let grounding = grounding::build(
            &self.session,
            &visuals,
            &grounding_note_ids,
            &grounding_stroke_ids,
            context.as_ref(),
            stamp,
        );
        let request = serde_json::json!({"requested_at_ms":stamp,"flush_reason":self.semantic_flush_reason.take(),"mode":if reconcile{"reconcile"}else if deliverable.is_some(){"artifact"}else if summary{"summary"}else{"reply"},"deliverable":deliverable,"session":snapshot,"selected_frame":frame,
            "conversation_owner":"fast","interaction_context":context,"response_to":question,"current_turn_note_ids":turn.as_ref().map(|t| &t.note_ids),
            "current_turn_stroke_ids":turn.as_ref().map(|t| &t.stroke_ids),"visual_evidence":visuals,"visual_timeline":timeline,"grounding":grounding,
            "queued_clarifications":self.topic.queued_clarifications()});
        if let Err(e) = fs::write(&input, serde_json::to_vec(&request).unwrap()) {
            self.status = e.to_string();
            if let Some(t) = turn {
                self.conversation.enqueue(t);
            }
            return;
        }
        self.request_deliverable = deliverable;
        self.request_frame = frame;
        self.request_has_answer = question
            .as_ref()
            .map(|id| {
                self.session.notes.iter().any(|n| {
                    n.author == "You"
                        && n.in_reply_to.as_ref() == Some(id)
                        && turn
                            .as_ref()
                            .map(|t| t.note_ids.contains(&n.id))
                            .unwrap_or(false)
                })
            })
            .unwrap_or(false);
        self.request_question = question;
        self.model_busy = true;
        let request_id = self.partner.begin();
        self.request_turn = turn;
        self.model_summary = summary;
        self.model_reconcile = reconcile;
        self.request_source_count = self
            .session
            .notes
            .iter()
            .filter(|n| n.author == "You")
            .count();
        if reconcile {
            self.organizer_dirty = false;
        }
        self.status = if reconcile {
            "Checking your brief against the full conversation."
        } else if summary {
            if self.paused {
                "Preparing the review report or draft. Capture is stopped."
            } else {
                "Preparing the review report. Listening continues."
            }
        } else {
            "Your partner is reviewing the thought. You can keep speaking and drawing."
        }
        .into();
        let project = self.project.clone();
        let send = self.tx.clone();
        let context = ctx.clone();
        std::thread::spawn(move || {
            let result = (|| {
                let mut cmd = Command::new(runtime_paths::python(&project));
                cmd.arg(project.join("feedback-app/scripts/agent.py"))
                    .arg(&input)
                    .arg(&output)
                    .current_dir(&project)
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null());
                platform::no_console(&mut cmd);
                let mut child = cmd.spawn().map_err(|e| e.to_string())?;
                let output_stream = child.stdout.take().ok_or("Missing partner stream")?;
                let preview_send = send.clone();
                let preview_context = context.clone();
                let reader = std::thread::spawn(move || {
                    for line in BufReader::new(output_stream.take(512 * 1024))
                        .lines()
                        .map_while(Result::ok)
                    {
                        if let Ok(event) = serde_json::from_str::<serde_json::Value>(&line) {
                            if event["type"] == "reply_preview" {
                                let _ = preview_send.send(Message::ModelPreview(
                                    request_id,
                                    event["text"].as_str().unwrap_or("").into(),
                                ));
                                preview_context.request_repaint();
                            }
                        }
                    }
                });
                let waited = bounded_output(child, if reconcile { 300 } else { 110 });
                let _ = reader.join();
                waited?;
                let value: serde_json::Value =
                    serde_json::from_slice(&fs::read(output).map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                if let Some(error) = value.get("error") {
                    Err(error.as_str().unwrap_or("Model request failed").into())
                } else {
                    Ok(value)
                }
            })();
            let _ = send.send(Message::Model(request_id, result));
            context.request_repaint();
        });
    }
    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                Message::Guided(epoch, value) => {
                    if epoch == self.session.started_at_ms {
                        self.guided_event(value);
                    }
                }
                Message::CodexStatus(result) => {
                    self.settings.checking = false;
                    match result {
                        Ok(v) => {
                            self.settings.codex_connected = v["connected"].as_bool() == Some(true);
                            self.settings.status = if self.settings.codex_connected {
                                "Codex is ready. Pulse selects models automatically. Choose Use Codex to enable it.".into()
                            } else {
                                v["error"].as_str().unwrap_or("Codex is unavailable").into()
                            };
                        }
                        Err(e) => self.settings.status = e,
                    }
                }
                Message::LiveSample {
                    id,
                    epoch,
                    started_at_ms,
                    trigger,
                    result,
                } => {
                    if epoch != self.voice_epoch || self.live.in_flight != Some(id) {
                        continue;
                    }
                    self.live.in_flight = None;
                    if self.paused
                        || !self.live_enabled
                        || self.drawing
                        || self.dock.active.is_some()
                    {
                        self.live.tail = None;
                        continue;
                    }
                    if trigger == "speech_end" && self.live.tail == Some(started_at_ms) {
                        self.live.tail = None;
                    }
                    match result {
                        Ok(v) => {
                            if let Ok(policy) = serde_json::from_value(v["policy"].clone()) {
                                self.live.policy = policy;
                            }
                            let mut retained = None;
                            if !v["capture"].is_null() {
                                if let Ok(c) =
                                    serde_json::from_value::<Capture>(v["capture"].clone())
                                {
                                    retained = Some((
                                        c.id.clone(),
                                        c.at_ms,
                                        v["reason"].as_str().unwrap_or("visual_change").to_owned(),
                                    ));
                                    let image_id = c.id.clone();
                                    self.hold_anchor = None;
                                    self.session.captures.push(c);
                                    if let Some(texture) = self.texture(ctx, &image_id) {
                                        self.dock.evidence = Some(texture.clone());
                                        self.dock.received(image_id, texture, false, None);
                                    }
                                }
                            } else if trigger == "speech_start"
                                || trigger == "resume"
                                || trigger == "speech_end"
                            {
                                if let Some(frame) = &self.live.policy.frame_id {
                                    if let Some(c) =
                                        self.session.captures.iter().find(|c| &c.id == frame)
                                    {
                                        retained = Some((
                                            c.id.clone(),
                                            c.at_ms,
                                            "reused_prior_frame".into(),
                                        ));
                                    }
                                }
                            }
                            if let Some((frame_id, at_ms, reason)) = retained {
                                if !self.session.visual_moments.iter().any(|m| {
                                    m.frame_id == frame_id
                                        && m.speech_started_at_ms == started_at_ms
                                }) {
                                    self.session.visual_moments.push(VisualMoment {
                                        frame_id,
                                        at_ms,
                                        speech_started_at_ms: started_at_ms,
                                        reason,
                                    });
                                }
                                self.session.correlate_visuals(started_at_ms);
                                self.dirty = true;
                                self.save();
                            }
                        }
                        Err(e) => {
                            self.live.tail = None;
                            self.status = format!(
                                "Screen context unavailable: {e}. Speech notes are still saved."
                            );
                        }
                    }
                }
                Message::TargetThumbnail(epoch, index, image) => {
                    self.settings.thumbnail(epoch, index, image, ctx)
                }
                Message::Hotkey => {
                    if self.flow.phase == review_flow::Phase::Active {
                        self.capture(ctx);
                    }
                }
                Message::CaptureUnavailable(target, error) => {
                    // A callback from an older target must not interrupt its replacement.
                    if !self.paused
                        && !self.drawing
                        && !self.hold_mode
                        && review_target::load() == target
                    {
                        self.capture_unavailable(ctx, error);
                    }
                }
                Message::HoldStart => {
                    if self.flow.phase == review_flow::Phase::Active
                        && !self.capturing
                        && !self.drawing
                        && self.session.ended_at_ms.is_none()
                        && self.ending.is_none()
                    {
                        self.live.in_flight = None;
                        self.hold_mode = true;
                        self.hold_pressed = true;
                        self.capture(ctx);
                    }
                }
                Message::HoldEnd => {
                    self.hold_pressed = false;
                    if self.hold_mode && self.drawing {
                        self.finish_hold(ctx, false);
                    }
                }
                #[cfg(target_os = "macos")]
                Message::MicrophonePermission(granted) => {
                    if self.flow.phase == review_flow::Phase::Active
                        && self.session.ended_at_ms.is_none()
                        && self.ending.is_none()
                    {
                        if granted {
                            self.paused = false;
                            self.partner.speech_error = None;
                            self.status = "Microphone allowed; starting speech…".into();
                            self.listen(ctx);
                        } else {
                            let error = "Allow Pulse microphone access in System Settings, then resume the review. No audio has been recorded.".to_owned();
                            self.paused = true;
                            self.partner.speech_error = Some(error.clone());
                            self.status = error;
                        }
                    }
                }
                Message::BufferSelection(selection) => {
                    if self.drawing || self.hold_mode || self.capturing {
                        let _ = self.tx.send(Message::BufferSelection(selection));
                        break;
                    }
                    if !self.buffer.complete(selection.id) {
                        continue;
                    }
                    for p in selection.frames {
                        let id = p.capture.id.clone();
                        if let Some(c) = self.session.captures.iter_mut().find(|c| c.id == id) {
                            c.observed_until_ms = p.capture.observed_until_ms;
                        } else {
                            self.session.captures.push(p.capture);
                            let texture = ctx.load_texture(
                                format!("buffer-receipt-{id}"),
                                p.thumbnail,
                                egui::TextureOptions::LINEAR,
                            );
                            self.dock.thumbnails.insert(id.clone(), texture.clone());
                            if p.new {
                                self.dock.received(id, texture, false, None);
                            }
                        }
                    }
                    for (note_id, frames) in selection.links {
                        if let Some(query) = selection.queries.iter().find(|q| q.id == note_id) {
                            for id in frames {
                                if let Some(c) = self.session.captures.iter().find(|c| c.id == id) {
                                    self.session.visual_moments.push(VisualMoment {
                                        frame_id: id,
                                        at_ms: c.at_ms,
                                        speech_started_at_ms: query.start,
                                        reason: "buffered_spoken_view".into(),
                                    });
                                }
                            }
                            self.session.correlate_visuals(query.start);
                            // Reusing an unchanged view does not imply the old cursor
                            // position is still the user's anchor for this utterance.
                            if let Some(note) =
                                self.session.notes.iter_mut().find(|n| n.id == note_id)
                            {
                                if self.session.captures.iter().any(|c| {
                                    Some(&c.id) == note.frame_id.as_ref()
                                        && c.buffered
                                        && query.start.saturating_sub(c.at_ms) > 1000
                                }) {
                                    note.point = None;
                                    note.element = None;
                                }
                            }
                        }
                    }
                    if let Some(error) = selection.error {
                        self.status = format!("Visual context unavailable: {error}");
                    }
                    self.dirty = true;
                }
                Message::CaptureProbe(probe) => {
                    if self.hold_mode {
                        let id = format!("frame-{}", probe.at_ms);
                        self.live.policy.retained(probe, id);
                    }
                }
                Message::CaptureHint(hint) => {
                    self.buffer.hint(hint.clone());
                    if !self.paused
                        && self.live_enabled
                        && !self.drawing
                        && !self.capturing
                        && self.dock.active.is_none()
                    {
                        self.live.signal(hint);
                    }
                }
                Message::Status(s) => self.status = s,
                Message::Capture(result) => {
                    self.capturing = false;
                    match result {
                        Ok(c) => {
                            self.selected = Some(c.id.clone());
                            self.anchor = Some([
                                ((c.cursor[0] - c.origin[0]) as f32 / c.size[0] as f32)
                                    .clamp(0., 1.),
                                ((c.cursor[1] - c.origin[1]) as f32 / c.size[1] as f32)
                                    .clamp(0., 1.),
                            ]);
                            self.status = c.accessibility_status.clone();
                            let mut starts: Vec<u64> = self
                                .session
                                .transcript
                                .iter()
                                .filter(|t| t.started_at_ms <= c.at_ms && c.at_ms <= t.ended_at_ms)
                                .map(|t| t.started_at_ms)
                                .collect();
                            if let Some(s) = &self.conversation.speech {
                                starts.push(s.started_at_ms);
                            }
                            starts.sort();
                            starts.dedup();
                            for start in &starts {
                                self.session.visual_moments.push(VisualMoment {
                                    frame_id: c.id.clone(),
                                    at_ms: c.at_ms,
                                    speech_started_at_ms: *start,
                                    reason: if self.hold_mode {
                                        "hold_draw"
                                    } else {
                                        "hotkey_capture"
                                    }
                                    .into(),
                                });
                            }
                            self.session.captures.push(c);
                            for start in starts {
                                self.session.correlate_visuals(start);
                            }
                            self.redo_strokes.clear();
                            self.drawing = true;
                            if self.hold_mode {
                                self.hold_anchor = self.selected.clone();
                                self.surface_image = None;
                                self.surface_ready = 0;
                            }
                            self.dirty = true;
                            self.save();
                            if self.hold_mode && !self.hold_pressed {
                                self.finish_hold(ctx, false);
                            }
                        }
                        Err(e) => {
                            self.hold_mode = false;
                            self.hold_pressed = false;
                            self.capture_unavailable(
                                ctx,
                                format!("Couldn’t save the screenshot: {e}"),
                            );
                        }
                    }
                }
                Message::Voice(epoch, v) => {
                    if epoch != self.voice_epoch {
                        continue;
                    }
                    if ["speech_started", "partial", "speech"]
                        .contains(&v["type"].as_str().unwrap_or(""))
                    {
                        self.organizer_activity = Instant::now();
                    }
                    match v["type"].as_str().unwrap_or("") {
                        "speech_usage" => {
                            // Keep provider-reported duration for cost comparisons; no audio is saved.
                            let path = self.folder.join(format!("speech-usage-{}.json", now()));
                            if let Err(e) = fs::create_dir_all(&self.folder).and_then(|_| {
                                fs::write(path, serde_json::to_vec_pretty(&v).unwrap())
                            }) {
                                self.status = format!("Could not save speech usage: {e}");
                            }
                        }
                        "audio_level" => {
                            if !self.paused {
                                self.dock.levels.rotate_left(1);
                                self.dock.levels[5] =
                                    (v["level"].as_f64().unwrap_or(0.) as f32 / 100.).clamp(0., 1.);
                                self.audio_updated = Instant::now();
                                if v["level"].as_f64().unwrap_or(0.) >= 4. {
                                    self.buffer.activity(now());
                                }
                            }
                        }
                        "connecting" => {
                            self.partner.speech_ready = false;
                        }
                        "partial" => {
                            if !self.paused {
                                self.buffer.activity(now());
                                self.partner.partial = v["text"]
                                    .as_str()
                                    .unwrap_or("")
                                    .chars()
                                    .take(2000)
                                    .collect();
                            }
                        }
                        "closed" => {
                            self.speech_draining = false;
                            self.partner.speech_ready = false;
                            self.partner.partial.clear();
                            self.conversation.speech = None;
                            if self.speech.is_some() {
                                if let Some(mut child) = self.speech.take() {
                                    let _ = child.wait();
                                }
                            }
                            if !self.paused
                                && self.partner.speech_error.is_none()
                                && self.ending.is_none()
                            {
                                self.partner.speech_error = Some(
                                    "Speech disconnected. Resume the microphone to reconnect."
                                        .into(),
                                );
                                self.paused = true;
                            }
                        }
                        "ready" => {
                            if self.paused {
                                continue;
                            }
                            self.partner.speech_ready = true;
                            self.partner.speech_error = None;
                            self.status =
                            "Listening. Speech and completed drawings are sent together after a pause."
                                .into()
                        }
                        "error" => {
                            self.partner.speech_ready = false;
                            self.paused = true;
                            self.partner.speech_error = Some(
                                v["message"]
                                    .as_str()
                                    .unwrap_or("Speech connection failed")
                                    .into(),
                            );
                            self.status = format!(
                                "Voice unavailable: {}",
                                v["message"].as_str().unwrap_or("unknown error")
                            );
                            self.stop_speech();
                        }
                        "speech_started" => {
                            if !self.paused {
                                self.partner.input_revision += 1;
                                self.organizer_dirty = true;
                                self.organizer_activity = Instant::now();

                                let at = v["started_at_ms"].as_u64().unwrap_or_else(now);
                                self.buffer.activity(now());
                                self.conversation.speech = Some(self.speech_anchor(at));
                                if self.live_enabled && self.speech.is_some() {
                                    self.live.start(at);
                                }
                            }
                        }
                        "speech_finished" => {
                            self.conversation.speech = None;
                            self.live.end(now());
                        }
                        "speech" => {
                            if self.paused && !self.speech_draining {
                                continue;
                            }
                            self.partner.partial.clear();
                            let text = v["text"].as_str().unwrap_or("").to_string();
                            if text.trim().is_empty() {
                                self.conversation.speech = None;
                                continue;
                            }
                            let started = v["started_at_ms"].as_u64().unwrap_or_else(now);
                            let anchor = self
                                .conversation
                                .speech
                                .take()
                                .unwrap_or_else(|| self.speech_anchor(started));
                            let question = Session::question_id(anchor.context.as_ref());
                            let frame = anchor.frame_id.clone();
                            let point = anchor.point;
                            self.session.add_note(
                                text,
                                "Idea".into(),
                                "You",
                                frame.as_deref(),
                                point,
                                v["source"]
                                    .as_str()
                                    .unwrap_or("Speech recognition; verify transcript"),
                            );
                            let note = self.session.notes.last_mut().unwrap();
                            note.in_reply_to = question.clone();
                            let note_id = note.id.clone();
                            self.session.transcript.push(Transcript {
                                words: serde_json::from_value(v["words"].clone())
                                    .unwrap_or_default(),
                                visual_frames: vec![],
                                at_ms: now(),
                                started_at_ms: anchor.started_at_ms,
                                ended_at_ms: v["ended_at_ms"].as_u64().unwrap_or_else(now),
                                in_reply_to: question,
                                note_id: Some(note_id.clone()),
                                text: v["text"].as_str().unwrap_or("").into(),
                                confidence: v["confidence"].as_f64().unwrap_or(0.) as f32,
                                frame_id: frame.clone(),
                            });
                            if self.drawing {
                                if let Some(c) = self.selected.as_ref().and_then(|id| {
                                    self.session.captures.iter().find(|c| &c.id == id)
                                }) {
                                    self.session.visual_moments.push(VisualMoment {
                                        frame_id: c.id.clone(),
                                        at_ms: c.at_ms,
                                        speech_started_at_ms: anchor.started_at_ms,
                                        reason: "frozen_review".into(),
                                    });
                                }
                            }
                            self.session.correlate_visuals(anchor.started_at_ms);
                            self.live.end(v["ended_at_ms"].as_u64().unwrap_or_else(now));
                            self.queue_note(note_id, anchor.context, frame);
                            self.status =
                                "Feedback captured. I’ll review it when you pause.".into();
                            self.dirty = true;
                            self.save();
                        }
                        _ => {}
                    }
                }
                Message::Topic(value) => {
                    if self.topic.receive(
                        value,
                        &mut self.session,
                        &self.partner.partial,
                        self.partner.input_revision,
                        self.voice_epoch,
                        self.paused && self.ending.is_none(),
                        &self.folder,
                    ) {
                        for id in self.topic.updated_questions.drain(..) {
                            self.dock.question_updated(&id);
                        }
                        self.organizer_dirty = true;
                        self.dirty = true;
                        self.save();
                    }
                    for navigation in std::mem::take(&mut self.topic.navigation_requests) {
                        self.guided_navigation(navigation);
                    }
                }
                Message::ModelPreview(id, text) => {
                    self.partner.preview(id, &text);
                }
                Message::Model(id, result) => {
                    if id != self.partner.request_id || !self.model_busy {
                        continue;
                    }
                    self.model_busy = false;
                    self.partner.running = false;
                    self.partner.preview.clear();
                    match result {
                        Ok(mut value) => {
                            if self.model_summary && value["final_report"].is_object() {
                                let report = value["summary"].as_str().unwrap_or("").to_owned();
                                if let Some(kind) = self.request_deliverable.take() {
                                    self.session.artifacts.push(Artifact {
                                        kind,
                                        at_ms: now(),
                                        text: report,
                                    });
                                } else {
                                    self.session.summary = report;
                                    self.session.quick_summary =
                                        value["recap"].as_str().unwrap_or("").into();
                                    self.session.final_report = value["final_report"].clone();
                                    self.session.cleanup_warning.clear();
                                }
                                self.pending_report = false;
                                self.tab = "Summary".into();
                                self.status = "Review report ready.".into();
                                self.dirty = true;
                                self.save();
                                continue;
                            }
                            topic::avoid_competing_question(&mut value, &self.session);
                            self.semantic_wait_for_deadline = value["semantic_wait_for_deadline"]
                                .as_bool()
                                .unwrap_or(false);
                            if value["semantic_pending"].as_bool() == Some(true) {
                                self.semantic_deadline = Some(
                                    Instant::now()
                                        + Duration::from_millis(
                                            value["flush_after_ms"]
                                                .as_u64()
                                                .unwrap_or(15000)
                                                .min(15000),
                                        ),
                                );
                            } else {
                                self.semantic_deadline = None;
                            }
                            if self.model_reconcile {
                                let applied =
                                    brief::reconcile(&mut self.session, &value["reconciliation"]);
                                if applied {
                                    self.session.cleanup_warning.clear();
                                    self.reconciled_source_count = self.request_source_count;
                                } else {
                                    self.organizer_dirty = true;
                                    self.session.cleanup_warning = "Final check could not be applied because the review changed. Collected notes are preserved.".into();
                                    self.organizer_activity = Instant::now();
                                }
                                self.organizer_dirty |= self
                                    .session
                                    .notes
                                    .iter()
                                    .filter(|n| n.author == "You")
                                    .count()
                                    != self.request_source_count;
                                self.dirty = true;
                                self.save();
                                self.model_reconcile = false;
                                if std::mem::take(&mut self.pending_report) {
                                    self.request_model_mode(true, false, ctx);
                                }
                                continue;
                            }
                            let requested_sources = self
                                .request_turn
                                .take()
                                .map(|t| t.note_ids)
                                .unwrap_or_default();
                            let current = value["semantic_batch_note_ids"]
                                .as_array()
                                .map(|ids| {
                                    ids.iter()
                                        .filter_map(|i| i.as_str().map(str::to_owned))
                                        .collect::<Vec<_>>()
                                })
                                .unwrap_or(requested_sources);
                            for question in brief::apply(&mut self.session, &value, &current) {
                                self.dock.question_updated(&question);
                            }
                            let text = value["message"].as_str().unwrap_or("").to_owned();
                            let kind = value["intervention"].as_str().unwrap_or("note");
                            if !text.trim().is_empty() && kind != "none" && kind != "question" {
                                self.session.agent_updates.push(AgentUpdate {
                                    id: format!("reply-{}", now()),
                                    at_ms: now(),
                                    text: text.clone(),
                                    kind: kind.into(),
                                    item_id: if kind == "decision" {
                                        self.session
                                            .notes
                                            .iter()
                                            .rev()
                                            .find(|n| {
                                                n.author == "Agent"
                                                    && n.kind == "Decision"
                                                    && n.source_note_ids
                                                        .iter()
                                                        .any(|id| current.contains(id))
                                            })
                                            .map(|n| n.id.clone())
                                    } else {
                                        None
                                    },
                                    frame_id: self.request_frame.clone(),
                                    confirmed: false,
                                    in_reply_to: self.request_question.clone(),
                                });
                            }
                            if !self.model_summary
                                && self.request_has_answer
                                && value["question_answered"].as_bool() == Some(true)
                                && value.get("question_answers").is_none()
                            {
                                if let Some(id) = &self.request_question {
                                    if let Some(note) =
                                        self.session.notes.iter_mut().find(|n| &n.id == id)
                                    {
                                        note.resolved = true;
                                        if note.answer_note_ids.is_empty() {
                                            note.answer_note_ids = current.clone();
                                        }
                                    }
                                }
                            }
                            if self.request_deliverable.is_none() {
                                let recap = value["recap"].as_str().unwrap_or(&text);
                                if !recap.trim().is_empty() {
                                    self.session.quick_summary = recap.into();
                                }
                            }
                            if self.model_summary {
                                let report = value["summary"].as_str().unwrap_or(&text).to_owned();
                                if let Some(kind) = self.request_deliverable.take() {
                                    self.session.artifacts.push(Artifact {
                                        kind,
                                        at_ms: now(),
                                        text: report,
                                    });
                                } else {
                                    self.session.summary = brief::export(&self.session);
                                }
                                self.tab = "Summary".into();
                            }
                            if !self.model_summary
                                && value["semantic_pending"].as_bool() != Some(true)
                            {
                                self.organizer_dirty = true;
                                self.organizer_activity = Instant::now();
                            }
                            self.status =
                                "Agent response ready. Its suggestions remain proposals.".into();
                            self.dirty = true;
                            self.save();
                            if self.speak && self.speech.is_none() && !text.is_empty() {
                                speak(&self.project, &text);
                            }
                            if self.semantic_deadline.is_none()
                                && !self.model_summary
                                && std::mem::take(&mut self.pending_report)
                            {
                                self.request_model(true, ctx);
                            }
                        }
                        Err(e) => {
                            if self.model_reconcile {
                                self.model_reconcile = false;
                                self.session.cleanup_warning = "Final check did not pass. Collected notes are preserved; review the brief before handing it off.".into();
                                self.dirty = true;
                                self.save();
                                self.status =
                                    "Brief cleanup unavailable. Your collected items are saved."
                                        .into();
                                if std::mem::take(&mut self.pending_report) {
                                    self.request_model_mode(true, false, ctx);
                                }
                                continue;
                            }
                            self.partner.model_error = Some(e.clone());
                            if let Some(turn) = self.request_turn.take() {
                                self.conversation.retry(turn);
                            }
                            self.status =
                                format!("Agent unavailable: {e}. Your local notes are saved.")
                        }
                    }
                }
            }
        }
    }
    fn texture(&mut self, ctx: &egui::Context, id: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(id) {
            return Some(t.clone());
        }
        let c = self.session.captures.iter().find(|c| c.id == id)?;
        let image = image::open(self.folder.join(&c.image)).ok()?.to_rgba8();
        let texture = ctx.load_texture(
            id,
            egui::ColorImage::from_rgba_unmultiplied(
                [image.width() as usize, image.height() as usize],
                image.as_raw(),
            ),
            egui::TextureOptions::LINEAR,
        );
        self.textures.insert(id.into(), texture.clone());
        Some(texture)
    }
    fn finish_stroke(&mut self) {
        if let Some(index) = self.active_stroke.take() {
            if let Some(stroke) = self.session.strokes.get_mut(index) {
                stroke.completed_at_ms = now();
                self.dock.thumbnails.remove(&stroke.frame_id);
                self.partner.input_revision += 1;
                self.organizer_dirty = true;
                self.organizer_activity = Instant::now();

                if !self.paused {
                    let mut turn = Turn::new(
                        self.session.current_context.clone(),
                        Some(stroke.frame_id.clone()),
                        Instant::now(),
                    );
                    turn.stroke_ids.push(stroke.id.clone());
                    self.conversation.enqueue(turn);
                }
                self.conversation.drawing_changed(Instant::now());
                self.dirty = true;
            }
        }
    }
    fn show_notes(&mut self, ctx: &egui::Context, bottom: f32) {
        let question = self
            .session
            .notes
            .iter()
            .any(|n| n.author == "Agent" && !n.archived && n.kind == "Question" && !n.resolved);
        self.dock.finishing = self.ending.is_some()
            || self.final_report_pending
            || self.model_busy && self.model_summary;
        self.dock.can_new_review = self.can_new_review();
        self.dock.activity = if self.guided.preparing || self.guided.exporting {
            partner_state::Activity::Thinking
        } else {
            self.partner.activity(self.paused, question)
        };
        if self.capture_issue.is_some() {
            self.dock.activity = partner_state::Activity::Error;
        }
        self.dock.can_retry = self.partner.model_error.is_some();
        self.dock.capture_mode = self.capture_mode;
        self.dock.automatic_capture = self.live_enabled || self.buffer.enabled;
        self.dock.activity_detail = self
            .capture_issue
            .as_ref()
            .or(self.partner.model_error.as_ref())
            .or(self.partner.speech_error.as_ref())
            .or(self.topic.error.as_ref())
            .cloned()
            .unwrap_or_else(|| self.dock.activity.label().into());
        self.dock.preview = if self.partner.input_revision == self.partner.request_revision {
            self.partner.preview.clone()
        } else {
            String::new()
        };
        if self.session.notes.iter().any(|n| {
            n.source == "Live topic clarification"
                && !n.resolved
                && !n.archived
                && now().saturating_sub(n.at_ms) < 20000
        }) {
            self.dock.preview.clear();
        }
        self.dock.topic = self.topic.bubble.clone();
        self.dock.partial = self.partner.partial.clone();
        self.dock.has_question = question;
        if self.dock.active.is_some() && !self.hold_mode && !self.drawing {
            let mut ids = Vec::new();
            for item in self
                .session
                .notes
                .iter()
                .filter(|n| n.author == "Agent" && !n.archived)
            {
                ids.extend(brief::frames(&self.session, item));
            }
            if self.dock.transcript_tab {
                ids.extend(crate::review_timeline::visible_captures(
                    &self.session,
                    self.dock.all_transcript_screens,
                ));
            }
            ids.sort();
            ids.dedup();
            let mut loaded = 0;
            for id in ids {
                if self.dock.thumbnails.contains_key(&id) {
                    continue;
                }
                if loaded >= 2 {
                    ctx.request_repaint_after(Duration::from_millis(16));
                    break;
                }
                loaded += 1;
                let Some(c) = self.session.captures.iter().find(|c| c.id == id) else {
                    continue;
                };
                if let Ok(image) = image::open(self.folder.join(&c.image)) {
                    let mut pixels = image.to_rgba8();
                    for mark in self
                        .session
                        .strokes
                        .iter()
                        .filter(|s| s.frame_id == id && s.completed_at_ms > 0)
                    {
                        evidence::paint(&mut pixels, mark);
                    }
                    let small = image::DynamicImage::ImageRgba8(pixels)
                        .thumbnail(320, 180)
                        .to_rgba8();
                    let texture = ctx.load_texture(
                        format!("brief-thumb-{id}"),
                        egui::ColorImage::from_rgba_unmultiplied(
                            [small.width() as usize, small.height() as usize],
                            small.as_raw(),
                        ),
                        egui::TextureOptions::LINEAR,
                    );
                    self.dock.thumbnails.insert(id, texture);
                }
            }
        }
        let action = self.dock.show(
            ctx,
            &mut self.session,
            self.model_busy,
            !self.paused,
            self.partner.speech_ready
                || std::env::args().any(|a| a == "--ui-preview") && !self.paused,
            bottom,
        );
        if let Some(mode) = action.capture_mode {
            self.set_capture_mode(mode);
        }
        if let Some(enabled) = action.automatic_capture {
            self.set_automatic_capture(enabled);
        }
        if action.capture {
            self.capture(ctx);
        }
        if action.toggle_pause {
            self.toggle_pause(ctx);
        }
        if action.end {
            self.end_review();
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
        }
        if action.new_review {
            if let Err(e) = self.new_review() {
                self.status = e;
            }
        }
        if action.workspace {
            self.tab = "Summary".into();
            ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
        }
        if action.settings {
            self.open_settings();
        }
        if action.changed {
            self.dirty = true;
            self.save();
        }
        if let Some(frame) = action.show_frame {
            self.viewing = Some(frame);
        }
        if action.listen && (self.paused || self.speech.is_none()) {
            self.toggle_pause(ctx);
        }
        if let Some(id) = action.reply_note {
            if let Some(note) = self.session.notes.iter().find(|n| n.id == id) {
                let frame = note.frame_id.clone();
                let context = Some(InteractionContext {
                    pane: "Questions".into(),
                    note_id: note.in_reply_to.clone(),
                    frame_id: frame.clone(),
                });
                self.queue_note(id, context, frame);
            }
        }
        if action.ask {
            self.request_model(false, ctx);
        }
    }
    fn floating_notes(&mut self, ctx: &egui::Context) {
        profiling::scope!("pulse.companion.viewport");
        self.dock.topic = self.topic.bubble.clone();
        let visible =
            self.flow.phase == review_flow::Phase::Active && !self.drawing && !self.capturing;
        if visible {
            self.dock.refresh_chat(&self.session, Instant::now());
        }
        let [left, top, right, bottom] = platform::desktop_work_area();
        let work = Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, bottom));
        let placement = companion_position::stable_layout(
            work,
            self.session.companion_anchor,
            self.dock.active.is_some(),
            self.dock.panel_height(&self.session),
        );
        let size = placement.window.size();
        let position = placement.window.min;
        self.dock.placement = Some(placement);
        let builder = egui::ViewportBuilder::default()
            .with_title("Pulse — agent notes")
            .with_visible(visible)
            .with_decorations(false)
            .with_transparent(true)
            .with_taskbar(false)
            .with_active(false)
            .with_resizable(false)
            .with_window_level(egui::WindowLevel::AlwaysOnTop)
            .with_inner_size(size)
            .with_position(position);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("agent-note-dock"),
            builder,
            |ctx, _| {
                if !visible {
                    return;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.dock.close();
                }
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |_| {});
                self.show_notes(ctx, 12.);
                platform::dock_region(&self.dock.regions);
            },
        );
    }
}
impl eframe::App for Review {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        profiling::scope!("pulse.update");
        if self.startup {
            self.startup = false;
            if std::env::args().any(|a| a == "--settings") {
                self.open_settings();
            }
            if std::env::args().any(|a| a == "--ui-preview") {
                if std::env::args().any(|a| a == "--settings-preview") {
                    self.open_settings();
                }
                let args: Vec<_> = std::env::args().collect();
                if let Some(mode) = args
                    .windows(2)
                    .find(|p| p[0] == "--activity-preview")
                    .map(|p| p[1].as_str())
                {
                    match mode {
                        "topic" => {
                            self.topic.bubble = topic::Bubble {
                                id: 1,
                                title: "Hero buttons".into(),
                                detail: "Simplifying the two competing actions.".into(),
                            };
                            self.session.add_note(
                                "Which button should stay?".into(),
                                "Question".into(),
                                "Agent",
                                None,
                                None,
                                "UI preview",
                            );
                        }
                        "thinking" => {
                            self.partner.begin();
                            self.model_busy = true;
                        }
                        "responding" => {
                            let id = self.partner.begin();
                            self.partner.preview(id,"Maybe make the Save button less prominent. I’ll keep that as an idea.");
                            self.model_busy = true;
                        }
                        "error" => {
                            self.partner.model_error = Some(
                                "Configure the model connection, then retry. Your notes are saved."
                                    .into(),
                            );
                        }
                        "answer" => {
                            self.session.agent_updates.push(AgentUpdate{id:"preview-reply".into(),item_id:None,at_ms:now(),text:"You suggested making the Save button less prominent. I’ll keep that as an idea.".into(),kind:"answer".into(),frame_id:None,confirmed:false,in_reply_to:None});
                        }
                        _ => {}
                    }
                }
            }
            if !self.paused && !std::env::args().any(|a| a == "--ui-preview") {
                self.listen(ctx);
            }
            if self.flow.phase == review_flow::Phase::Active
                && !std::env::args().any(|a| a == "--workspace" || a == "--handover")
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        {
            profiling::scope!("pulse.receive");
            self.receive(ctx);
        }
        self.guided_tick(ctx);
        {
            profiling::scope!("pulse.ending");
            self.advance_ending(ctx);
        }
        // The hold window is excluded once while hidden in hold_view. Its
        // lifetime is stable during a gesture; no maintenance scans are needed.
        if !self.hold_mode && self.last_exclusion.elapsed() >= Duration::from_secs(1) {
            let _ = platform::review_target(std::process::id());
            platform::exclude_review_windows(!std::env::args().any(|a| a == "--ui-preview"));
            self.last_exclusion = Instant::now();
        }
        if !std::env::args().any(|a| a == "--ui-preview") {
            self.buffer
                .start(&self.folder, self.tx.clone(), ctx.clone());
            self.buffer.configure(
                !self.paused && self.partner.speech_ready && self.dock.active.is_none(),
                self.drawing || self.hold_mode || self.capturing,
                self.capture_mode,
            );
        }
        if self.paused || !self.live_enabled || self.dock.active.is_some() {
            self.live.suspend();
        }
        capture_events::active(
            !self.paused
                && (self.live_enabled || self.buffer.enabled)
                && !self.drawing
                && !self.hold_mode
                && !self.capturing
                && (self.live.context().is_some() || self.buffer.active())
                && self.dock.active.is_none(),
        );
        if self.dock.active.is_none() && !std::env::args().any(|a| a == "--ui-preview") {
            profiling::scope!("pulse.sample_live");
            self.sample_live(ctx);
        }
        if self.audio_updated.elapsed() > Duration::from_millis(300) {
            self.dock.levels = [0.; 6];
        }
        if !self.paused && self.ending.is_none() && !std::env::args().any(|a| a == "--ui-preview") {
            // Preserve speech-linked evidence promptly; do not wait for the 30s organizer
            // batch, by which time the temporary visual ring may have evicted it.
            if !self.drawing && !self.hold_mode && !self.capturing {
                self.buffer.prepare(&self.session);
            }
            self.topic.tick(
                &self.session,
                &self.partner.partial,
                self.partner.input_revision,
                self.voice_epoch,
                self.conversation.speech.is_some(),
                &self.folder,
            );
            if self.topic.publish_question(
                &mut self.session,
                self.partner.partial.is_empty()
                    && self.conversation.speech.is_none()
                    && !self.drawing
                    && !self.hold_mode
                    && !self.capturing,
                self.paused,
                &self.folder,
            ) {
                self.organizer_dirty = true;
                self.dirty = true;
                self.save();
            }
        }
        if self.ending.is_none()
            && !self.model_busy
            && self.partner.model_error.is_none()
            && !self.capturing
            && !self.hold_mode
            && !self.live.blocks_dispatch()
            && !self.paused
            && self.conversation.batch_due(Instant::now())
            && self
                .conversation
                .ready(Instant::now(), self.active_stroke.is_some())
        {
            self.request_model(false, ctx);
        }
        // Full semantic cleanup runs on report/end, not during a temporary pause.
        ctx.request_repaint_after(Duration::from_millis(200));
        if let Some(reason) = self
            .semantic_flush_due()
            .filter(|_| self.session.ended_at_ms.is_none() && self.ending.is_none())
        {
            self.semantic_flush_reason = Some(reason.into());
            self.request_model_mode(false, false, ctx);
        }
        if !self.drawing {
            self.finish_stroke();
        }
        if self.dirty && !self.hold_mode && self.last_save.elapsed() > Duration::from_secs(2) {
            self.save();
        }
        if self.hold_mode && self.drawing {
            // The hidden workspace/report should not be laid out for every
            // pointer event on the drawing surface. Speech events were already
            // received above; the companion can keep displaying live status.
            self.screen_view(ctx);
            self.floating_notes(ctx);
            return;
        }
        if !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) {
            match self.flow.phase {
                review_flow::Phase::Welcome | review_flow::Phase::Selecting => {
                    self.welcome_window(ctx)
                }
                _ => self.report_window(ctx),
            }
        }
        self.screen_view(ctx);
        self.review_settings(ctx);
        self.floating_notes(ctx);
    }
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0., 0., 0., 0.]
    }
}
impl Drop for Review {
    fn drop(&mut self) {
        if let Some(mut child) = self.speech.take() {
            if let Some(mut input) = child.stdin.take() {
                let _ = input.write_all(b"{\"type\":\"stop\"}\n");
            }
            let at = Instant::now();
            while !matches!(child.try_wait(), Ok(Some(_))) {
                if at.elapsed() > Duration::from_secs(5) {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        self.save();
    }
}

fn bounded_output(mut child: Child, seconds: u64) -> Result<Vec<u8>, String> {
    let start = Instant::now();
    let output = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut bytes = vec![];
        if let Some(out) = output {
            let _ = out.take(4 * 1024 * 1024).read_to_end(&mut bytes);
        }
        bytes
    });
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let bytes = reader.join().unwrap_or_default();
                if !status.success() {
                    return Err(format!("Helper exited with {status}"));
                }
                return Ok(bytes);
            }
            Ok(None) => {}
            Err(e) => return Err(e.to_string()),
        }
        if start.elapsed() > Duration::from_secs(seconds) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Helper timed out".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
#[cfg(target_os = "windows")]
fn speak(project: &PathBuf, text: &str) {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-File"])
        .arg(project.join("feedback-app/scripts/speak.ps1"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    platform::no_console(&mut cmd);
    if let Ok(mut child) = cmd.spawn() {
        if let Some(mut input) = child.stdin.take() {
            let _ = input.write_all(text.as_bytes());
        }
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

#[cfg(test)]
mod feedback_checks {
    use super::*;
    #[test]
    fn a_new_review_requires_target_confirmation_and_stop_opens_the_report() {
        let mut r = review();
        r.paused = true;
        r.flow = review_flow::Flow::initial(&r.session, false);
        assert_eq!(r.flow.phase, review_flow::Phase::Welcome);
        r.toggle_pause(&egui::Context::default());
        assert_eq!(r.flow.phase, review_flow::Phase::Selecting);
        assert!(
            r.paused
                && r.settings.begin_review
                && r.settings.open
                && !r.session.recording_started
                && r.speech.is_none()
        );
        r.flow.phase = review_flow::Phase::Active;
        r.settings.open = false;
        r.end_review();
        assert_eq!(r.flow.phase, review_flow::Phase::Report);
        assert!(r.paused);
        let _ = fs::remove_dir_all(&r.folder);
    }
    #[test]
    fn capture_failure_pauses_and_requests_a_target_without_losing_feedback() {
        let mut r = review();
        r.session.add_note(
            "Keep the left action.".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "Fixture",
        );
        let before = serde_json::to_value(&r.session.notes).unwrap();
        r.hold_mode = true;
        r.hold_pressed = true;
        r.capturing = true;
        r.tx.send(Message::Capture(Err("Selected window was closed".into())))
            .unwrap();
        r.receive(&egui::Context::default());
        assert!(r.paused && r.settings.open && !r.hold_mode && !r.hold_pressed && !r.capturing);
        assert!(r
            .capture_issue
            .as_ref()
            .unwrap()
            .contains("Selected window was closed"));
        assert_eq!(
            r.session.agent_updates.last().unwrap().kind,
            "capture_status"
        );
        assert_eq!(serde_json::to_value(&r.session.notes).unwrap(), before);
        let _ = fs::remove_dir_all(&r.folder);
    }
    #[test]
    fn background_capture_loss_is_actionable_and_does_not_repeat_while_paused() {
        let mut r = review();
        let target = review_target::load();
        r.tx.send(Message::CaptureUnavailable(
            target.clone(),
            "The review window closed.".into(),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert!(r.paused && r.settings.open && r.capture_issue.is_some());
        let count = r.session.agent_updates.len();
        r.tx.send(Message::CaptureUnavailable(
            target,
            "The review window closed.".into(),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert_eq!(r.session.agent_updates.len(), count);
        let _ = fs::remove_dir_all(&r.folder);
    }
    #[test]
    fn explicit_capture_reference_uses_latest_past_capture_not_old_drawing_or_future_capture() {
        let mut r = review();
        r.live_enabled = false;
        r.hold_anchor = Some("old-drawing".into());
        r.session.captures = vec![
            Capture {
                id: "old-drawing".into(),
                at_ms: 100,
                ..Default::default()
            },
            Capture {
                id: "new-reference".into(),
                at_ms: 200,
                ..Default::default()
            },
            Capture {
                id: "future".into(),
                at_ms: 400,
                ..Default::default()
            },
        ];
        assert_eq!(
            r.speech_anchor(300).frame_id.as_deref(),
            Some("new-reference")
        );
        assert!(r.speech_anchor(50).frame_id.is_none());
    }
    #[test]
    fn quiet_cleanup_is_saved_without_a_chat_bubble_and_remembers_its_source_revision() {
        let mut r = review();
        r.session.add_note(
            "Bigger image".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "test",
        );
        r.model_reconcile = true;
        r.model_busy = true;
        r.request_source_count = 1;
        let id = r.partner.begin();
        r.tx.send(Message::Model(
            id,
            Ok(serde_json::json!({"reconciliation":{"groups":[],"retire":[]}})),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert_eq!(r.reconciled_source_count, 1);
        assert!(!r.model_busy && !r.organizer_dirty);
        assert!(r.session.agent_updates.is_empty());
        assert!(r.folder.join("session.json").exists());
        fs::remove_dir_all(&r.folder).unwrap();
    }

    #[test]
    fn rejected_cleanup_preserves_items_and_exposes_warning_in_brief() {
        let mut r = review();
        r.session.add_note(
            "Rename the footer button".into(),
            "Change".into(),
            "Agent",
            None,
            None,
            "test",
        );
        let before = r.session.notes.clone();
        r.model_reconcile = true;
        r.model_busy = true;
        let id = r.partner.begin();
        r.tx.send(Message::Model(
            id,
            Err("Cleanup verification did not pass".into()),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert_eq!(
            serde_json::to_value(&r.session.notes).unwrap(),
            serde_json::to_value(before).unwrap()
        );
        assert!(!r.session.cleanup_warning.is_empty());
        assert!(brief::export(&r.session).contains("Final check did not pass"));
        assert!(r
            .session
            .export_report()
            .contains("Final check did not pass"));
        let saved: Session =
            serde_json::from_slice(&fs::read(r.folder.join("session.json")).unwrap()).unwrap();
        assert_eq!(saved.cleanup_warning, r.session.cleanup_warning);
        fs::remove_dir_all(&r.folder).unwrap();
    }

    #[test]
    fn final_report_keeps_live_notes_and_questions_without_a_cleanup_round() {
        let mut r = review();
        r.session.add_note(
            "A provisional theme".into(),
            "Theme".into(),
            "Agent",
            None,
            None,
            "test",
        );
        r.session.add_note(
            "Which view?".into(),
            "Question".into(),
            "Agent",
            None,
            None,
            "test",
        );
        r.session.notes.last_mut().unwrap().answer = "The footer".into();
        let before = serde_json::to_value(&r.session.notes).unwrap();
        r.session.cleanup_warning = "Previous report failed".into();
        r.model_summary = true;
        r.model_busy = true;
        let id = r.partner.begin();
        r.tx.send(Message::Model(
            id,
            Ok(serde_json::json!({
                "final_report":{"summary":"Short","items":[]},
                "summary":"Fresh synthesis", "recap":"Short"
            })),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert_eq!(r.session.summary, "Fresh synthesis");
        assert_eq!(r.session.quick_summary, "Short");
        assert!(r.session.final_report.is_object());
        assert!(r.session.cleanup_warning.is_empty());
        assert_eq!(serde_json::to_value(&r.session.notes).unwrap(), before);
        assert!(!r.model_busy && !r.model_reconcile && !r.pending_report);
        fs::remove_dir_all(&r.folder).unwrap();
    }

    pub(crate) fn review() -> Review {
        let (tx, rx) = mpsc::channel();
        Review {
            session: Session::default(),
            folder: std::env::temp_dir().join(format!(
                "pulse-feedback-check-{}-{}-{:?}",
                std::process::id(),
                now(),
                std::thread::current().id()
            )),
            project: PathBuf::new(),
            capture_mode: CaptureMode::FullScreen,
            settings: Default::default(),
            flow: review_flow::Flow::initial(&Session::default(), true),
            guided: Default::default(),
            tx,
            rx,
            selected: None,
            textures: HashMap::new(),
            drawing: false,
            viewing: None,
            viewer: Default::default(),
            hold_mode: false,
            hold_pressed: false,
            hold_anchor: None,
            hold_surface: Default::default(),
            anchor: None,
            active_stroke: None,
            redo_strokes: vec![],
            surface_ready: 0,
            surface_image: None,
            surface_was_visible: false,
            audio_updated: Instant::now(),
            input: String::new(),
            kind: "Idea".into(),
            status: String::new(),
            capturing: false,
            capture_issue: None,
            model_busy: false,
            model_summary: false,
            model_reconcile: false,
            pending_report: false,
            organizer_dirty: false,
            semantic_deadline: None,
            semantic_wait_for_deadline: false,
            semantic_flush_reason: None,
            organizer_activity: Instant::now(),
            request_source_count: 0,
            reconciled_source_count: 0,
            partner: partner_state::Partner::default(),
            topic: topic::Tracker::default(),
            request_turn: None,
            speech_draining: false,
            speech: None,
            speak: false,
            tab: "Review".into(),
            report: Default::default(),
            dock: comment_dock::Dock::default(),
            request_frame: None,
            request_question: None,
            request_has_answer: false,
            conversation: Conversation::default(),
            voice_epoch: 3,
            live: sampling::Live::default(),
            live_enabled: true,
            buffer: visual_buffer::Buffer::default(),
            last_exclusion: Instant::now(),
            startup: false,
            ending: None,
            final_report_pending: false,
            deliverable: None,
            request_deliverable: None,
            paused: false,
            dirty: false,
            last_save: Instant::now(),
        }
    }
    #[test]
    fn finished_review_cannot_resume_or_restart_finalization() {
        let mut r = review();
        r.session.ended_at_ms = Some(123);
        r.paused = true;
        r.toggle_pause(&egui::Context::default());
        r.end_review();
        assert!(r.paused);
        assert!(r.speech.is_none());
        assert_eq!(r.session.ended_at_ms, Some(123));
        assert!(r.ending.is_none());
    }
    #[test]
    fn finish_immediately_pauses_and_preserves_the_current_document() {
        let mut r = review();
        r.session.quick_summary = "Keep this summary".into();
        r.end_review();
        let started = r.ending;
        assert!(r.paused && r.speech.is_none());
        assert_eq!(r.session.quick_summary, "Keep this summary");
        r.end_review();
        assert_eq!(r.ending, started);
        r.advance_ending(&egui::Context::default());
        assert!(r.session.ended_at_ms.is_some());
        assert!(!r.final_report_pending);
    }
    #[test]
    fn new_review_saves_previous_and_opens_empty_paused_without_model_context() {
        let mut r = review();
        r.session.ended_at_ms = Some(now());
        r.paused = true;
        r.session.add_note(
            "Keep the rename".into(),
            "Change".into(),
            "You",
            None,
            None,
            "test",
        );
        let old = r.folder.clone();
        r.partner.request_id = 19;
        r.model_busy = true;
        assert!(r.new_review().is_err());
        r.model_busy = false;
        r.new_review().unwrap();
        assert_ne!(r.folder, old);
        assert!(r.paused && r.speech.is_none());
        assert!(!report_view::has_content(&r.session));
        assert!(r.session.ended_at_ms.is_none());
        assert!(r.session.final_report.is_null());
        assert!(r.partner.request_id > 19);
        let saved: Session =
            serde_json::from_slice(&fs::read(old.join("session.json")).unwrap()).unwrap();
        assert_eq!(saved.notes[0].text, "Keep the rename");
        r.open_previous_review(old.clone()).unwrap();
        assert_eq!(r.session.notes[0].text, "Keep the rename");
        assert!(r.paused);
    }
    fn focus(id: &str) -> Option<InteractionContext> {
        Some(InteractionContext {
            pane: "Questions".into(),
            note_id: Some(id.into()),
            frame_id: Some("screen-A".into()),
        })
    }
    #[test]
    fn semantic_batches_flush_on_quiet_and_deadline_without_busy_retry_loops() {
        let mut r = review();
        r.semantic_deadline = Some(Instant::now() + Duration::from_secs(10));
        r.organizer_activity = Instant::now() - Duration::from_secs(3);
        assert_eq!(r.semantic_flush_due(), Some("silence"));
        r.semantic_wait_for_deadline = true;
        assert_eq!(r.semantic_flush_due(), None);
        r.semantic_deadline = Some(Instant::now() - Duration::from_millis(1));
        assert_eq!(r.semantic_flush_due(), Some("deadline"));
        r.drawing = true;
        assert_eq!(r.semantic_flush_due(), None);
        r.drawing = false;
        r.model_busy = true;
        assert_eq!(r.semantic_flush_due(), None);
        r.model_busy = false;
        r.partner.model_error = Some("offline".into());
        assert_eq!(r.semantic_flush_due(), None);
    }
    #[test]
    fn delayed_speech_belongs_to_question_at_start_even_while_model_is_busy() {
        let mut review = review();
        review.session.add_note(
            "Should we change the default role?".into(),
            "Question".into(),
            "Agent",
            Some("screen-A"),
            None,
            "test",
        );
        let id = review.session.notes[0].id.clone();
        review.session.set_context(focus(&id), 100);
        // Both events can be waiting on the channel when the user switches cards.
        review.session.set_context(focus("question-B"), 200);
        review.model_busy = true;
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"speech_started", "started_at_ms":150}),
            ))
            .unwrap();
        review.tx.send(Message::Voice(3, serde_json::json!({"type":"speech", "started_at_ms":150,"ended_at_ms":250,"text":"Keep Editor as the default.","confidence":0.9}))).unwrap();
        review.receive(&egui::Context::default());
        let reply = review.session.notes.last().unwrap();
        assert_eq!(reply.in_reply_to.as_deref(), Some(id.as_str()));
        assert_eq!(reply.frame_id.as_deref(), Some("screen-A"));
        assert_eq!(
            review
                .session
                .current_context
                .as_ref()
                .unwrap()
                .note_id
                .as_deref(),
            Some("question-B")
        );
        assert!(review
            .conversation
            .ready(Instant::now() + Duration::from_secs(2), false));
        let turn = review.conversation.pop().unwrap();
        assert_eq!(Session::question_id(turn.context.as_ref()), Some(id));
        assert_eq!(review.session.transcript[0].started_at_ms, 150);
        assert!(!review.session.notes[0].resolved);
        std::fs::remove_dir_all(&review.folder).unwrap();
    }
    #[test]
    fn general_thoughts_keep_screen_drawing_and_timing_without_a_question() {
        let mut review = review();
        review.drawing = true;
        review.selected = Some("design".into());
        review.anchor = Some([0.25, 0.4]);
        review.session.captures.push(Capture {
            id: "design".into(),
            cursor: [250, 320],
            size: [1000, 800],
            elements: vec![Element {
                name: "Navigation".into(),
                rect: [100., 200., 400., 400.],
                ..Default::default()
            }],
            browser: Some(serde_json::json!({"selection":"Navigation"})),
            ..Default::default()
        });
        review.session.strokes.push(Stroke {
            tool: "Pen".into(),
            id: "circle".into(),
            frame_id: "design".into(),
            started_at_ms: 110,
            completed_at_ms: 180,
            points: vec![[0.2, 0.3], [0.3, 0.4]],
        });
        let mut turn = Turn::new(None, Some("design".into()), Instant::now());
        turn.stroke_ids.push("circle".into());
        review.conversation.enqueue(turn);
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"speech_started","started_at_ms":100}),
            ))
            .unwrap();
        review.tx.send(Message::Voice(3, serde_json::json!({"type":"speech","started_at_ms":100,"ended_at_ms":200,"text":"Maybe this navigation could be simpler.","confidence":0.9}))).unwrap();
        review.receive(&egui::Context::default());
        let note = review.session.notes.last().unwrap();
        assert!(note.in_reply_to.is_none());
        assert_eq!(note.frame_id.as_deref(), Some("design"));
        assert_eq!(note.point, Some([0.25, 0.4]));
        assert_eq!(note.element.as_ref().unwrap().name, "Navigation");
        let transcript = &review.session.transcript[0];
        assert_eq!(
            (transcript.started_at_ms, transcript.ended_at_ms),
            (100, 200)
        );
        let turn = review.conversation.pop().unwrap();
        assert!(turn.context.is_none());
        assert_eq!(turn.stroke_ids, ["circle"]);
        assert_eq!(turn.note_ids, [note.id.clone()]);
        assert_eq!(review.session.captures[0].cursor, [250, 320]);
        assert!(review.session.captures[0].browser.is_some());
        fs::remove_dir_all(&review.folder).unwrap();
    }
    #[test]
    fn a_focused_observation_supplies_context_without_becoming_a_question() {
        let mut review = review();
        review.session.add_note(
            "Try a quieter navigation".into(),
            "Idea".into(),
            "Agent",
            Some("design"),
            Some([0.3, 0.4]),
            "test",
        );
        let note_id = review.session.notes[0].id.clone();
        review.session.set_context(
            Some(InteractionContext {
                pane: "Understanding".into(),
                note_id: Some(note_id),
                frame_id: Some("design".into()),
            }),
            100,
        );
        let anchor = review.speech_anchor(150);
        assert_eq!(anchor.frame_id.as_deref(), Some("design"));
        assert_eq!(anchor.point, Some([0.3, 0.4]));
        assert!(Session::question_id(anchor.context.as_ref()).is_none());
    }
    #[test]
    fn real_audio_levels_obey_microphone_epoch_and_pause() {
        let mut review = review();
        let ctx = egui::Context::default();
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"audio_level","level":43}),
            ))
            .unwrap();
        review.receive(&ctx);
        assert!((review.dock.levels[5] - 0.43).abs() < 0.001);
        review.paused = true;
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"audio_level","level":90}),
            ))
            .unwrap();
        review.receive(&ctx);
        assert!((review.dock.levels[5] - 0.43).abs() < 0.001);
        review.paused = false;
        review
            .tx
            .send(Message::Voice(
                2,
                serde_json::json!({"type":"audio_level","level":95}),
            ))
            .unwrap();
        review.receive(&ctx);
        assert!((review.dock.levels[5] - 0.43).abs() < 0.001);
    }
    #[test]
    fn stopped_recognizer_events_are_ignored() {
        let mut review = review();
        review
            .tx
            .send(Message::Voice(
                2,
                serde_json::json!({"type":"speech", "text":"stale"}),
            ))
            .unwrap();
        review.receive(&egui::Context::default());
        assert!(review.session.notes.is_empty());
    }
    #[test]
    fn model_answer_settles_its_original_question_only() {
        let mut review = review();
        review.model_busy = true;
        for text in ["A?", "B?"] {
            review
                .session
                .add_note(text.into(), "Question".into(), "Agent", None, None, "test");
        }
        let id = review.session.notes[0].id.clone();
        review.request_question = Some(id.clone());
        review.request_has_answer = true;
        review
            .session
            .set_context(focus(&review.session.notes[1].id), 100);
        review.tx.send(Message::Model(review.partner.request_id,Ok(serde_json::json!({"message":"Understood", "question_answered":true,"observations":[]})))).unwrap();
        review.receive(&egui::Context::default());
        assert!(review.session.notes[0].resolved);
        assert!(!review.session.notes[1].resolved);
        assert_eq!(review.session.agent_updates[0].in_reply_to, Some(id));
        std::fs::remove_dir_all(&review.folder).unwrap();
    }
    #[test]
    fn streamed_drafts_do_not_commit_and_stale_results_are_ignored() {
        let mut r = review();
        let id = r.partner.begin();
        r.model_busy = true;
        r.tx.send(Message::ModelPreview(id, "A draft".into()))
            .unwrap();
        r.tx.send(Message::Model(
            id - 1,
            Ok(serde_json::json!({"message":"Stale"})),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert!(r.session.agent_updates.is_empty());
        assert_eq!(r.partner.preview, "A draft");
        assert!(r.model_busy);
    }
    #[test]
    fn pause_keeps_the_last_final_transcript_and_word_timing() {
        let mut r = review();
        r.paused = true;
        r.speech_draining = true;
        r.conversation.speech = Some(r.speech_anchor(100));
        r.tx.send(Message::Voice(r.voice_epoch,serde_json::json!({"type":"speech","text":"Keep this tentative",
            "started_at_ms":100,"ended_at_ms":400,"words":[{"text":"Keep","started_at_ms":100,"ended_at_ms":170,"confidence":0.9}]}))).unwrap();
        r.tx.send(Message::Voice(
            r.voice_epoch,
            serde_json::json!({"type":"closed"}),
        ))
        .unwrap();
        r.receive(&egui::Context::default());
        assert_eq!(r.session.transcript.len(), 1);
        assert_eq!(r.session.transcript[0].words[0].ended_at_ms, 170);
        assert_eq!(r.session.notes[0].text, "Keep this tentative");
        assert!(!r.speech_draining);
    }
    #[test]
    fn failed_turn_is_retained_for_explicit_retry() {
        let mut r = review();
        let id = r.partner.begin();
        r.model_busy = true;
        let mut turn = Turn::new(None, None, Instant::now());
        turn.note_ids.push("original".into());
        r.request_turn = Some(turn);
        r.tx.send(Message::Model(id, Err("fixture outage".into())))
            .unwrap();
        r.receive(&egui::Context::default());
        assert!(r.partner.model_error.is_some());
        assert!(!r.model_busy);
        assert_eq!(r.conversation.pop().unwrap().note_ids, ["original"]);
    }
    #[test]
    #[ignore = "live OpenRouter request using generated screen and simulated speech only"]
    fn live_spoken_answer_and_drawing_share_one_request() {
        let mut review = review();
        review.project = runtime_paths::project();
        review.folder = review
            .project
            .join(".pulse/review-feedback-check")
            .join(now().to_string());
        fs::create_dir_all(&review.folder).unwrap();
        let mut image = image::RgbaImage::from_pixel(800, 500, image::Rgba([245, 245, 245, 255]));
        for y in 200..260 {
            for x in 100..250 {
                image.put_pixel(x, y, image::Rgba([20, 116, 100, 255]));
            }
        }
        for y in 200..260 {
            for x in 450..600 {
                image.put_pixel(x, y, image::Rgba([40, 80, 180, 255]));
            }
        }
        image.save(review.folder.join("screen.png")).unwrap();
        review.session.captures.push(Capture {
            id: "screen-A".into(),
            image: "screen.png".into(),
            size: [800, 500],
            window: "Generated button layout fixture".into(),
            ..Default::default()
        });
        review.selected = Some("screen-A".into());
        review.drawing = true;
        review.session.add_note(
            "Should the left green button become wider?".into(),
            "Question".into(),
            "Agent",
            Some("screen-A"),
            Some([0.2, 0.46]),
            "generated fixture",
        );
        let question = review.session.notes[0].id.clone();
        let at = now();
        review.session.set_context(focus(&question), at);
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"speech_started", "started_at_ms":at+1}),
            ))
            .unwrap();
        review.receive(&egui::Context::default());
        let mut turn = Turn::new(focus(&question), Some("screen-A".into()), Instant::now());
        turn.stroke_ids.push("underline".into());
        review.session.strokes.push(Stroke {
            tool: "Pen".into(),
            id: "underline".into(),
            started_at_ms: at + 2,
            completed_at_ms: at + 3,
            frame_id: "screen-A".into(),
            points: vec![[0.12, 0.55], [0.32, 0.55]],
        });
        review.conversation.enqueue(turn);
        review.tx.send(Message::Voice(3, serde_json::json!({"type":"speech", "started_at_ms":at+1,"ended_at_ms":at+4,"text":"Yes, make this left green button twice as wide. Keep its color. Leave the blue button alone.","confidence":0.95}))).unwrap();
        review.receive(&egui::Context::default());
        review.request_model(false, &egui::Context::default());
        assert!(review.model_busy, "{}", review.status);
        let start = Instant::now();
        while review.model_busy && start.elapsed() < Duration::from_secs(155) {
            std::thread::sleep(Duration::from_millis(50));
            review.receive(&egui::Context::default());
        }
        assert!(!review.model_busy, "Model timed out");
        assert!(
            !review.session.agent_updates.is_empty(),
            "{}",
            review.status
        );
        assert_eq!(
            review
                .session
                .agent_updates
                .last()
                .unwrap()
                .in_reply_to
                .as_deref(),
            Some(question.as_str())
        );
        assert!(
            review.session.notes[0].resolved,
            "Expected clear answer to settle supplied question"
        );
        let requests: Vec<_> = fs::read_dir(&review.folder)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|f| {
                let n = f.file_name().to_string_lossy().into_owned();
                n.starts_with("request-") && n.ends_with(".json") && !n.contains("result")
            })
            .collect();
        assert_eq!(requests.len(), 1);
        let request: serde_json::Value =
            serde_json::from_slice(&fs::read(requests[0].path()).unwrap()).unwrap();
        assert_eq!(request["response_to"].as_str(), Some(question.as_str()));
        assert_eq!(
            request["current_turn_note_ids"].as_array().unwrap().len(),
            1
        );
        assert_eq!(request["current_turn_stroke_ids"][0], "underline");
        assert_eq!(request["visual_evidence"][0]["annotated"], true);
        let marked = image::open(
            review
                .folder
                .join(request["visual_evidence"][0]["image"].as_str().unwrap()),
        )
        .unwrap()
        .to_rgba8();
        assert_eq!(marked.get_pixel(170, 275).0, [224, 78, 77, 255]);
        println!(
            "Generated live review evidence: {}",
            review.folder.display()
        );
        println!(
            "Agent: {}",
            review.session.agent_updates.last().unwrap().text
        );
    }
    #[test]
    fn screenshots_arriving_late_are_linked_by_speech_time_in_chronological_order() {
        let mut review = review();
        review.session.add_note(
            "This changed while I was speaking".into(),
            "Idea".into(),
            "You",
            None,
            None,
            "synthetic speech",
        );
        let note = review.session.notes[0].id.clone();
        review.session.transcript.push(Transcript {
            at_ms: 500,
            words: vec![],
            started_at_ms: 100,
            ended_at_ms: 400,
            visual_frames: vec![],
            in_reply_to: None,
            note_id: Some(note.clone()),
            text: "This changed while I was speaking".into(),
            confidence: 0.9,
            frame_id: None,
        });
        for (id, at) in [("later", 300), ("earlier", 110)] {
            review.session.captures.push(Capture {
                id: id.into(),
                at_ms: at,
                size: [100, 100],
                cursor: [25, 40],
                ..Default::default()
            });
            review.session.visual_moments.push(VisualMoment {
                frame_id: id.into(),
                at_ms: at,
                speech_started_at_ms: 100,
                reason: "visual_change".into(),
            });
            review.session.correlate_visuals(100);
        }
        assert_eq!(
            review.session.transcript[0].visual_frames,
            ["earlier", "later"]
        );
        assert_eq!(review.session.notes[0].frame_id.as_deref(), Some("earlier"));
        assert!(review.session.notes[0].in_reply_to.is_none());
        assert_eq!(review.session.transcript[0].ended_at_ms, 400);
    }
    #[test]
    fn frozen_drawing_keeps_its_anchor_when_a_speech_timeline_is_attached() {
        let mut review = review();
        review.drawing = true;
        review.selected = Some("frozen".into());
        review.anchor = Some([0.7, 0.8]);
        review.session.captures.push(Capture {
            id: "frozen".into(),
            at_ms: 50,
            size: [100, 100],
            cursor: [10, 10],
            ..Default::default()
        });
        review
            .tx
            .send(Message::Voice(
                3,
                serde_json::json!({"type":"speech_started","started_at_ms":100}),
            ))
            .unwrap();
        review.tx.send(Message::Voice(3,serde_json::json!({"type":"speech","started_at_ms":100,"ended_at_ms":200,"text":"Move the part I am circling","confidence":0.9}))).unwrap();
        review.receive(&egui::Context::default());
        assert_eq!(review.session.notes[0].point, Some([0.7, 0.8]));
        assert_eq!(review.session.transcript[0].visual_frames, ["frozen"]);
        assert_eq!(review.session.visual_moments[0].at_ms, 50);
        assert_eq!(review.session.visual_moments[0].speech_started_at_ms, 100);
        fs::remove_dir_all(&review.folder).unwrap();
    }
}

#[cfg(target_os = "macos")]
fn speak(_project: &PathBuf, text: &str) {
    // An argument, never shell syntax. No Terminal process or stored audio.
    let _ = Command::new("/usr/bin/say").arg(text).spawn();
}
