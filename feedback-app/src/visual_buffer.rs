//! Speech-gated local visual memory. The UI sends metadata; all pixel work stays here.
use crate::{
    capture_settings::CaptureMode,
    model::{now, Capture, Session},
    platform,
    sampling::{Hint, Policy},
    Message,
};
use eframe::egui;
use image::ImageEncoder;
use std::{
    collections::{HashSet, VecDeque},
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 96 * 1024 * 1024;
const MAX_FRAMES: usize = 12;
const RETENTION_MS: u64 = 30_000;
const PROBE_MS: u64 = 450;

// Native BGRX pixels, not RGBA. Convert only the few pixels in receipts, or a selected PNG.
struct Frame {
    capture: Capture,
    pixels: Vec<u8>,
    last_seen: u64,
    transient: bool,
}
#[derive(Default)]
struct Ring {
    frames: VecDeque<Frame>,
    bytes: usize,
}
impl Ring {
    fn prune(&mut self, at: u64) {
        while self
            .frames
            .front()
            .is_some_and(|f| at.saturating_sub(f.last_seen) > RETENTION_MS)
            || self.frames.len() > MAX_FRAMES
            || self.bytes > MAX_BYTES
        {
            if let Some(f) = self.frames.pop_front() {
                self.bytes -= f.pixels.len();
            } else {
                break;
            }
        }
    }
    fn push(&mut self, frame: Frame, at: u64) {
        self.bytes += frame.pixels.len();
        self.frames.push_back(frame);
        self.prune(at);
    }
    fn choose(&self, q: &Query) -> Vec<usize> {
        let mut candidates: Vec<_> = self
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.capture.at_ms <= q.end && f.last_seen.saturating_add(PROBE_MS) >= q.start
            })
            .map(|(i, f)| {
                let overlap = f
                    .last_seen
                    .min(q.end)
                    .saturating_sub(f.capture.at_ms.max(q.start));
                (i, overlap)
            })
            .collect();
        candidates.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
        let mut ids: Vec<_> = candidates
            .first()
            .map(|(i, _)| vec![*i])
            .unwrap_or_default();
        // Keep a physical transient as the second view, irrespective of narration
        // language. Models decide whether it is actually relevant.
        let second = candidates
            .iter()
            .find(|(i, _)| !ids.contains(i) && self.frames[*i].transient)
            .or_else(|| candidates.iter().find(|(i, _)| !ids.contains(i)));
        if let Some((i, _)) = second {
            ids.push(*i);
        }
        ids.sort();
        ids
    }
}

#[derive(Clone)]
pub struct Query {
    pub id: String,
    pub start: u64,
    pub end: u64,
    pub text: String,
}
struct Request {
    id: u64,
    queries: Vec<Query>,
}
pub struct Promoted {
    pub capture: Capture,
    pub thumbnail: egui::ColorImage,
    pub new: bool,
}
pub struct Selection {
    pub id: u64,
    pub queries: Vec<Query>,
    pub links: Vec<(String, Vec<String>)>,
    pub frames: Vec<Promoted>,
    pub error: Option<String>,
}
#[derive(Default)]
struct Gate {
    until: AtomicU64,
    record: AtomicBool,
    drawing: AtomicBool,
    closed: AtomicBool,
    epoch: AtomicU64,
    mode: AtomicU8,
    hint: Mutex<Option<Hint>>,
}
impl Gate {
    fn acquire(&self, at: u64) -> bool {
        self.record.load(Ordering::Relaxed)
            && !self.drawing.load(Ordering::Relaxed)
            && at < self.until.load(Ordering::Relaxed)
    }
}
#[derive(Default)]
pub struct Buffer {
    gate: Arc<Gate>,
    worker: Option<mpsc::Sender<Request>>,
    processed: HashSet<String>,
    flight: Option<(u64, Instant)>,
    sequence: u64,
    pub enabled: bool,
}
impl Drop for Buffer {
    fn drop(&mut self) {
        self.gate.closed.store(true, Ordering::Relaxed);
    }
}
impl Buffer {
    pub fn new(enabled: bool) -> Self {
        let mut result = Self::default();
        result.sequence = crate::model::now(); // Late callbacks from a previous review cannot collide.
        result.enabled = enabled;
        result
    }
    pub fn start(&mut self, folder: &Path, tx: mpsc::Sender<Message>, ctx: egui::Context) {
        if !self.enabled || self.worker.is_some() {
            return;
        }
        let (send, recv) = mpsc::channel();
        self.worker = Some(send);
        let gate = self.gate.clone();
        let folder = folder.to_owned();
        std::thread::spawn(move || worker(folder, gate, recv, tx, ctx));
    }
    pub fn configure(&self, record: bool, drawing: bool, mode: CaptureMode) {
        if self
            .gate
            .record
            .swap(self.enabled && record, Ordering::Relaxed)
            != (self.enabled && record)
        {
            self.gate.epoch.fetch_add(1, Ordering::Relaxed);
        }
        if self.gate.drawing.swap(drawing, Ordering::Relaxed) != drawing {
            self.gate.epoch.fetch_add(1, Ordering::Relaxed);
        }
        if self.gate.mode.swap(
            mode as u8,
            Ordering::Relaxed,
        ) != mode as u8
        {
            self.gate.epoch.fetch_add(1, Ordering::Relaxed);
        }
        if !record {
            self.gate.until.store(0, Ordering::Relaxed);
        }
    }
    pub fn activity(&self, at: u64) {
        if self.enabled {
            self.gate.until.fetch_max(at + 3000, Ordering::Relaxed);
        }
    }
    pub fn active(&self) -> bool {
        self.enabled && self.gate.acquire(now())
    }
    pub fn hint(&self, hint: Hint) {
        if !self.active() {
            return;
        }
        if let Ok(mut slot) = self.gate.hint.try_lock() {
            *slot = Some(hint);
        }
    }
    pub fn busy(&self) -> bool {
        self.flight.is_some()
    }
    /// One bounded selection job. Completed ASR sources remain queued locally while it runs.
    pub fn prepare(&mut self, session: &Session) -> bool {
        if !self.enabled || self.worker.is_none() {
            return false;
        }
        if self
            .flight
            .is_some_and(|(_, began)| began.elapsed() > Duration::from_secs(5))
        {
            self.flight = None;
            return false;
        }
        if self.busy() {
            return true;
        }
        let mut queries = vec![];
        for t in &session.transcript {
            let Some(id) = &t.note_id else {
                continue;
            };
            if self.processed.contains(id) {
                continue;
            }
            let explicit =
                session.visual_moments.iter().any(|m| {
                    m.speech_started_at_ms == t.started_at_ms && m.reason == "frozen_review"
                }) || session.strokes.iter().any(|s| {
                    s.started_at_ms <= t.ended_at_ms
                        && s.completed_at_ms >= t.started_at_ms
                        && s.completed_at_ms > 0
                });
            if !explicit {
                queries.push(Query {
                    id: id.clone(),
                    start: t.started_at_ms,
                    end: t.ended_at_ms,
                    text: t.text.clone(),
                });
            }
            self.processed.insert(id.clone());
        }
        if queries.is_empty() {
            return false;
        }
        // A slow organizer mustn't cause an unbounded backlog of visual jobs.
        queries = queries.into_iter().rev().take(8).collect();
        queries.reverse();
        self.sequence += 1;
        let id = self.sequence;
        if self
            .worker
            .as_ref()
            .unwrap()
            .send(Request { id, queries })
            .is_ok()
        {
            self.flight = Some((id, Instant::now()));
            true
        } else {
            false
        }
    }
    pub fn complete(&mut self, id: u64) -> bool {
        if self.flight.is_some_and(|(current, _)| current == id) {
            self.flight = None;
            true
        } else {
            false
        }
    }
}

fn thumbnail(frame: &Frame) -> egui::ColorImage {
    let [w, h] = frame.capture.size;
    let scale = (320.0 / w as f32).min(180.0 / h as f32).min(1.0);
    let tw = (w as f32 * scale).round().max(1.0) as usize;
    let th = (h as f32 * scale).round().max(1.0) as usize;
    let mut bytes = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        for x in 0..tw {
            let source = ((y * h as usize / th) * w as usize + x * w as usize / tw) * 4;
            bytes.extend_from_slice(&[
                frame.pixels[source + 2],
                frame.pixels[source + 1],
                frame.pixels[source],
                255,
            ]);
        }
    }
    egui::ColorImage::from_rgba_unmultiplied([tw, th], &bytes)
}
fn promote(frame: &Frame, folder: &Path) -> Result<Promoted, String> {
    profiling::scope!("pulse.buffer.promote");
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let path = folder.join(&frame.capture.image);
    let new = !path.exists();
    if new {
        let mut rgba = frame.pixels.clone();
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let temporary = path.with_extension("png.tmp");
        let file = fs::File::create(&temporary).map_err(|e| e.to_string())?;
        image::codecs::png::PngEncoder::new_with_quality(
            file,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Sub,
        )
        .write_image(
            &rgba,
            frame.capture.size[0],
            frame.capture.size[1],
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|e| e.to_string())?;
        fs::rename(temporary, path).map_err(|e| e.to_string())?;
    }
    let mut capture = frame.capture.clone();
    capture.observed_until_ms = Some(frame.last_seen);
    Ok(Promoted {
        capture,
        thumbnail: thumbnail(frame),
        new,
    })
}
fn log(folder: &Path, value: serde_json::Value) {
    let _ = fs::create_dir_all(folder);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(folder.join("buffer-events.jsonl"))
    {
        let _ = writeln!(f, "{value}");
    }
}
fn worker(
    folder: PathBuf,
    gate: Arc<Gate>,
    recv: mpsc::Receiver<Request>,
    tx: mpsc::Sender<Message>,
    ctx: egui::Context,
) {
    platform::background_priority();
    let mut ring = Ring::default();
    let mut policy = Policy::default();
    let mut next = 0;
    let mut pending = None;
    let mut last_mode = 0;
    let mut last_error = String::new();
    let mut was_active = false;
    while !gate.closed.load(Ordering::Relaxed) {
        match recv.recv_timeout(Duration::from_millis(40)) {
            Ok(req) => pending = Some(req),
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
        let stamp = now();
        ring.prune(stamp);
        // No desktop access, traversal, encoding, or selection while holding F8.
        if gate.drawing.load(Ordering::Relaxed) {
            crate::platform::release_capture();
            was_active = false;
            continue;
        }
        if let Some(req) = pending.take() {
            let mut selection = Selection {
                id: req.id,
                queries: req.queries,
                links: vec![],
                frames: vec![],
                error: None,
            };
            let mut selected = HashSet::new();
            // Prefer recent speech if an unusually slow model has accumulated several turns.
            for q in selection.queries.iter().rev() {
                let mut ids = vec![];
                for i in ring.choose(q) {
                    let frame = &ring.frames[i];
                    if selected.contains(&frame.capture.id) {
                        ids.push(frame.capture.id.clone());
                        continue;
                    }
                    // At most two preserved candidates per coalesced request, independent of speech count.
                    if selected.len() >= 2 || gate.drawing.load(Ordering::Relaxed) {
                        continue;
                    }
                    match promote(frame, &folder) {
                        Ok(p) => {
                            ids.push(p.capture.id.clone());
                            selected.insert(p.capture.id.clone());
                            selection.frames.push(p);
                        }
                        Err(e) => selection.error = Some(e),
                    }
                }
                selection.links.push((q.id.clone(), ids));
            }
            log(
                &folder,
                serde_json::json!({"event":"selected","at_ms":now(),"links":selection.links,"frames":selection.frames.iter().map(|f|&f.capture.id).collect::<Vec<_>>(),"error":selection.error}),
            );
            if tx.send(Message::BufferSelection(selection)).is_err() {
                break;
            }
            ctx.request_repaint();
        }
        let active = gate.acquire(stamp);
        if !active {
            crate::platform::release_capture();
            was_active = false;
            continue;
        }
        let hint = gate.hint.lock().ok().and_then(|mut h| h.take());
        if stamp < next && hint.is_none() && was_active {
            continue;
        }
        let mode = gate.mode.load(Ordering::Relaxed);
        if mode != last_mode {
            policy = Policy::default();
            last_mode = mode;
        }
        let epoch = gate.epoch.load(Ordering::Relaxed);
        let began = Instant::now();
        let trigger = if was_active { "during" } else { "speech_start" };
        was_active = true;
        next = stamp + PROBE_MS;
        let options = platform::CaptureOptions {
            owner_pid: std::process::id(),
            mode: match mode {1=>CaptureMode::ActiveWindow,2=>CaptureMode::SelectedWindow,3=>CaptureMode::BrowserTab,_=>CaptureMode::FullScreen},
            target: 0,
        };
        let selected_target=crate::review_target::load();
        match platform::buffer_pixels(&folder, options) {
            Ok((capture, pixels, probe, browser_hint)) => {
                last_error.clear();
                if !gate.acquire(now()) || gate.epoch.load(Ordering::Relaxed) != epoch {
                    continue;
                }
                let change = policy
                    .baseline
                    .as_ref()
                    .map(|b| crate::sampling::changes(b, &probe));
                let continuous = ring
                    .frames
                    .back()
                    .is_some_and(|f| probe.at_ms.saturating_sub(f.last_seen) < PROBE_MS * 3);
                let unchanged = continuous
                    && change
                        .as_ref()
                        .is_some_and(|c| !c.regional && c.fraction < 0.01)
                    && policy.baseline.as_ref().is_some_and(|b| {
                        b.window_id == probe.window_id
                            && b.origin == probe.origin
                            && b.size == probe.size
                    });
                // An unchanged verified view can be reused for later words without another model image.
                if unchanged {
                    if let Some(f) = ring
                        .frames
                        .back_mut()
                        .filter(|f| Some(&f.capture.id) == policy.frame_id.as_ref())
                    {
                        f.last_seen = probe.at_ms;
                    }
                } else if ring.frames.is_empty()
                    || (!continuous && trigger == "speech_start")
                    || policy
                        .consider_with_hint(
                            &probe,
                            trigger,
                            hint.as_ref().or(browser_hint.as_ref()),
                        )
                        .is_some()
                {
                    let transient = hint
                        .as_ref()
                        .or(browser_hint.as_ref())
                        .is_some_and(Hint::urgent);
                    policy.retained(probe.clone(), capture.id.clone());
                    ring.push(
                        Frame {
                            last_seen: probe.at_ms,
                            capture,
                            pixels,
                            transient,
                        },
                        stamp,
                    );
                }
                log(
                    &folder,
                    serde_json::json!({"event":"probe","at_ms":probe.at_ms,"worker_ms":began.elapsed().as_millis(),"frames":ring.frames.len(),"bytes":ring.bytes,"unchanged":unchanged}),
                );
            }
            Err(error) => {
                if error!=last_error&&gate.acquire(now())&&gate.epoch.load(Ordering::Relaxed)==epoch{
                    last_error=error.clone();let _=tx.send(Message::CaptureUnavailable(selected_target,error.clone()));ctx.request_repaint();
                }
                log(&folder,serde_json::json!({"event":"error","at_ms":stamp,"error":error}));
                next=stamp+3000;
            },
        }
    }
}

/// Exercise the real capture worker locally, without a microphone or any model calls.
/// Uses an explicitly supplied isolated QA folder, never a live review.
pub fn check(folder: &Path) {
    let (tx, rx) = mpsc::channel();
    let mut buffer = Buffer::new(true);
    let mode=crate::review_target::load().map(|t|t.mode).unwrap_or_default();
    buffer.start(folder, tx, egui::Context::default());
    let silent = now();
    buffer.configure(true, false, mode);
    std::thread::sleep(Duration::from_millis(500));
    let speech_start = now();
    buffer.activity(speech_start);
    std::thread::sleep(Duration::from_millis(1800));
    let speech_end = now();
    let hold_start = now();
    buffer.configure(true, true, mode);
    // The agent's eventual request arrives six seconds after the view was discussed.
    std::thread::sleep(Duration::from_secs(6));
    let before_files = fs::read_dir(folder)
        .map(|d| {
            d.flatten()
                .filter(|e| e.path().extension().is_some_and(|s| s == "png"))
                .count()
        })
        .unwrap_or(0);
    let requested = now();
    buffer
        .worker
        .as_ref()
        .unwrap()
        .send(Request {
            id: 1,
            queries: vec![Query {
                id: "qa-speech".into(),
                start: speech_start,
                end: speech_end,
                text: "Make this button clearer".into(),
            }],
        })
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let deferred = rx.try_recv().is_err();
    let hold_end = now();
    buffer.configure(false, false, mode);
    let result = rx.recv_timeout(Duration::from_secs(5));
    let ready = now();
    let (frames,error)=match result {
        Ok(Message::BufferSelection(s))=>(s.frames.into_iter().map(|f|serde_json::json!({"id":f.capture.id,"at_ms":f.capture.at_ms,"observed_until_ms":f.capture.observed_until_ms,"image":f.capture.image})).collect::<Vec<_>>(),s.error),
        _=>(vec![],Some("No buffer selection returned".into())),
    };
    std::thread::sleep(Duration::from_millis(700));
    let events: Vec<serde_json::Value> = fs::read_to_string(folder.join("buffer-events.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|s| serde_json::from_str(s).ok())
        .collect();
    let probes: Vec<_> = events.iter().filter(|e| e["event"] == "probe").collect();
    let outside = probes
        .iter()
        .filter(|e| {
            e["at_ms"]
                .as_u64()
                .is_none_or(|t| t < speech_start || t >= hold_start)
        })
        .count();
    let errors: Vec<_> = events.iter().filter(|e| e["event"] == "error").collect();
    let passed = error.is_none()
        && errors.is_empty()
        && !frames.is_empty()
        && before_files == 0
        && deferred
        && outside == 0
        && frames.iter().all(|f| {
            f["at_ms"]
                .as_u64()
                .is_some_and(|t| t >= speech_start && t <= speech_end)
        });
    let report = serde_json::json!({"passed":passed,"silent_at_ms":silent,"speech_start":speech_start,"speech_end":speech_end,"hold_start":hold_start,"hold_end":hold_end,"requested":requested,"selection_after_release_ms":ready-hold_end,"pngs_before_retrieval":before_files,"deferred_during_hold":deferred,"probes_outside_speech":outside,"probes":probes,"frames":frames,"error":error,"capture_errors":errors});
    fs::create_dir_all(folder).unwrap();
    fs::write(
        folder.join("check.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("{report}");
    if !passed {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frame(at: u64, until: u64, bytes: usize) -> Frame {
        Frame {
            capture: Capture {
                id: format!("f{at}"),
                at_ms: at,
                ..Default::default()
            },
            pixels: vec![0; bytes],
            last_seen: until,
            transient: false,
        }
    }
    #[test]
    fn finalized_non_english_speech_can_retrieve_buffered_context() {
        let (send, recv) = mpsc::channel();
        let mut buffer = Buffer::default();
        buffer.enabled = true;
        buffer.worker = Some(send);
        let mut session = Session::default();
        session.transcript.push(crate::model::Transcript {
            note_id: Some("u".into()),
            text: "cela ne marche pas".into(),
            started_at_ms: 1000,
            ended_at_ms: 2000,
            words: vec![],
            visual_frames: vec![],
            in_reply_to: None,
            at_ms: 2000,
            confidence: 1.,
            frame_id: None,
        });
        assert!(buffer.prepare(&session));
        let request = recv.try_recv().unwrap();
        assert_eq!(request.queries.len(), 1);
        assert_eq!(request.queries[0].start, 1000);
        assert_eq!(request.queries[0].end, 2000);
    }
    #[test]
    fn ring_obeys_age_count_and_memory_bounds() {
        let mut r = Ring::default();
        for i in 0..20 {
            r.push(frame(i, i, 4), i);
        }
        assert_eq!(r.frames.len(), 12);
        assert_eq!(r.bytes, 48);
        r.prune(30020);
        assert!(r.frames.is_empty());
        assert_eq!(r.bytes, 0);
        r.push(frame(31000, 31000, MAX_BYTES), 31000);
        r.push(frame(31001, 31001, 4), 31001);
        assert_eq!(r.frames.len(), 1);
        assert_eq!(r.bytes, 4);
    }
    #[test]
    fn late_request_selects_spoken_view_never_future_view() {
        let mut r = Ring::default();
        r.push(frame(1000, 3000, 4), 3000);
        r.push(frame(4000, 6000, 4), 6000);
        let q = Query {
            id: "speech".into(),
            start: 1500,
            end: 2900,
            text: "this card".into(),
        };
        assert_eq!(r.choose(&q), vec![0]);
        let q = Query {
            start: 100,
            end: 900,
            ..q
        };
        assert!(r.choose(&q).is_empty());
    }
    #[test]
    fn unchanged_view_and_transients_are_available_without_language_keywords() {
        let mut r = Ring::default();
        r.push(frame(1000, 19000, 4), 19000);
        let q = Query {
            id: "u".into(),
            start: 18000,
            end: 20000,
            text: "this card".into(),
        };
        assert_eq!(r.choose(&q), vec![0]);
        r.push(frame(1100, 19000, 4), 19000);
        let mut menu = frame(18000, 18100, 4);
        menu.transient = true;
        r.push(menu, 19000);
        let q = Query {
            text: "cela ne marche pas".into(),
            ..q
        };
        assert!(r.choose(&q).contains(&2));
    }
    #[test]
    fn native_pixels_keep_colors_and_opaque_alpha_when_preserved() {
        let folder = std::env::temp_dir().join(format!(
            "pulse-buffer-colors-{}-{}",
            std::process::id(),
            now()
        ));
        let f = Frame {
            capture: Capture {
                id: "colors".into(),
                image: "colors.png".into(),
                size: [1, 1],
                ..Default::default()
            },
            pixels: vec![10, 20, 230, 0],
            last_seen: 123,
            transient: false,
        };
        let saved = promote(&f, &folder).unwrap();
        assert_eq!(
            saved.thumbnail.pixels[0],
            egui::Color32::from_rgb(230, 20, 10)
        );
        let decoded = image::open(folder.join("colors.png")).unwrap().to_rgba8();
        assert_eq!(decoded.get_pixel(0, 0).0, [230, 20, 10, 255]);
        assert_eq!(saved.capture.observed_until_ms, Some(123));
        assert!(!promote(&f, &folder).unwrap().new);
        fs::remove_file(folder.join("colors.png")).unwrap();
        fs::remove_dir(folder).unwrap();
    }
    #[test]
    fn silence_pause_and_f8_gate_acquisition() {
        let b = Buffer::new(true);
        b.configure(true, false, CaptureMode::ActiveWindow);
        assert!(!b.active());
        b.activity(now());
        assert!(b.active());
        b.configure(true, true, CaptureMode::ActiveWindow);
        assert!(!b.active());
        b.configure(false, false, CaptureMode::ActiveWindow);
        assert!(!b.active());
    }
}
