//! Opt-in, local-only Chrome tracing. Buffer in memory; write once on exit.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};
use tracing::{
    field::{Field, Visit},
    span, Event, Metadata, Subscriber,
};

#[derive(serde::Serialize)]
struct Sample {
    name: String,
    cat: &'static str,
    ph: &'static str,
    ts: u64,
    dur: u64,
    pid: u32,
    tid: u32,
}
struct Span {
    name: String,
    target: &'static str,
    starts: Vec<(u64, u32)>,
    refs: usize,
}
#[derive(Default)]
struct Data {
    next: u64,
    spans: HashMap<u64, Span>,
    threads: HashMap<std::thread::ThreadId, u32>,
    samples: Vec<Sample>,
    dropped: usize,
}
struct Recorder {
    start: Instant,
    data: Mutex<Data>,
}
static RECORDER: OnceLock<Arc<Recorder>> = OnceLock::new();
pub struct Dump {
    recorder: Arc<Recorder>,
    path: PathBuf,
}
#[derive(Default)]
struct Label(Option<String>);
impl Visit for Label {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.0 = Some(format!("{value:?}"));
        }
    }
}
struct Sink(Arc<Recorder>);
impl Subscriber for Sink {
    fn enabled(&self, m: &Metadata<'_>) -> bool {
        m.is_span()
            && (m.target().starts_with("pulse_review")
                || m.target().starts_with("eframe::native")
                || m.target().starts_with("egui_glow"))
    }
    fn new_span(&self, attrs: &span::Attributes<'_>) -> span::Id {
        let mut label = Label::default();
        attrs.record(&mut label);
        let mut d = self.0.data.lock().unwrap();
        d.next += 1;
        let id = d.next;
        d.spans.insert(
            id,
            Span {
                name: label
                    .0
                    .unwrap_or_else(|| attrs.metadata().name().to_owned()),
                target: attrs.metadata().target(),
                starts: vec![],
                refs: 1,
            },
        );
        span::Id::from_u64(id)
    }
    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}
    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}
    fn event(&self, _: &Event<'_>) {}
    fn enter(&self, id: &span::Id) {
        let ts = self.0.start.elapsed().as_micros() as u64;
        let mut d = self.0.data.lock().unwrap();
        let next = d.threads.len() as u32 + 1;
        let tid = *d.threads.entry(std::thread::current().id()).or_insert(next);
        if let Some(s) = d.spans.get_mut(&id.into_u64()) {
            s.starts.push((ts, tid));
        }
    }
    fn exit(&self, id: &span::Id) {
        let end = self.0.start.elapsed().as_micros() as u64;
        let mut d = self.0.data.lock().unwrap();
        let sample = d.spans.get_mut(&id.into_u64()).and_then(|s| {
            s.starts.pop().map(|(ts, tid)| Sample {
                name: s.name.clone(),
                cat: s.target,
                ph: "X",
                ts,
                dur: end.saturating_sub(ts),
                pid: std::process::id(),
                tid,
            })
        });
        if let Some(sample) = sample {
            if d.samples.len() < 500_000 {
                d.samples.push(sample);
            } else {
                d.dropped += 1;
            }
        }
    }
    fn clone_span(&self, id: &span::Id) -> span::Id {
        if let Some(s) = self.0.data.lock().unwrap().spans.get_mut(&id.into_u64()) {
            s.refs += 1;
        }
        id.clone()
    }
    fn try_close(&self, id: span::Id) -> bool {
        let mut d = self.0.data.lock().unwrap();
        if let Some(s) = d.spans.get_mut(&id.into_u64()) {
            s.refs -= 1;
            if s.refs > 0 {
                return false;
            }
        }
        d.spans.remove(&id.into_u64());
        true
    }
}
pub fn start(args: &[String]) -> Option<Dump> {
    let path = args.windows(2).find(|p| p[0] == "--profile-draw")?.get(1)?;
    let recorder = Arc::new(Recorder {
        start: Instant::now(),
        data: Default::default(),
    });
    tracing::subscriber::set_global_default(Sink(recorder.clone())).ok()?;
    RECORDER.set(recorder.clone()).ok()?;
    Some(Dump {
        recorder,
        path: PathBuf::from(path),
    })
}
impl Drop for Dump {
    fn drop(&mut self) {
        let d = self.recorder.data.lock().unwrap();
        let value = serde_json::json!({"traceEvents": d.samples,
            "displayTimeUnit": "ms", "dropped_samples": d.dropped,
            "note": "CPU wall-time spans, including GL submission/swap waits; not GPU scanout timing"});
        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec(&value) {
            let _ = std::fs::write(&self.path, bytes);
        }
    }
}

pub fn benchmark(ctx: &eframe::egui::Context) -> bool {
    static DURATION: OnceLock<Option<f64>> = OnceLock::new();
    let duration = DURATION.get_or_init(|| {
        let args: Vec<_> = std::env::args().collect();
        if !args.iter().any(|a| a == "--hold-benchmark") {
            return None;
        }
        args.windows(2)
            .find(|p| p[0] == "--profile-seconds")?
            .get(1)?
            .parse()
            .ok()
    });
    let Some(seconds) = duration else {
        return false;
    };
    let Some(recorder) = RECORDER.get() else {
        return false;
    };
    if recorder.start.elapsed().as_secs_f64() >= *seconds {
        ctx.send_viewport_cmd_to(
            eframe::egui::ViewportId::ROOT,
            eframe::egui::ViewportCommand::Close,
        );
    }
    ctx.request_repaint();
    true
}
