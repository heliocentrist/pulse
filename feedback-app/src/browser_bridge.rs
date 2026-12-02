//! Local Chrome/Edge native messaging. Captures are request-driven and target-bound.
use crate::{model::now, review_target};
use std::{
    fs,
    io::{Read, Write},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
pub fn serve() {
    let root = review_target::root();
    let _ = fs::create_dir_all(&root);
    let closed = Arc::new(AtomicBool::new(false));
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let done = closed.clone();
    let writer = out.clone();
    let dir = root.clone();
    let identity = Arc::new(Mutex::new(String::new()));
    let connection = identity.clone();
    let pump = std::thread::spawn(move || {
        let mut last = 0;
        while !done.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(50));
            let Some(v) = fs::read(dir.join("review-tab-request.json"))
                .ok()
                .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            else {
                continue;
            };
            let at = v["at_ms"].as_u64().unwrap_or(0);
            if at <= last
                || now().saturating_sub(at) > 1000
                || connection
                    .lock()
                    .map(|s| s.as_str() != v["browser_id"].as_str().unwrap_or(""))
                    .unwrap_or(true)
            {
                continue;
            }
            last = at;
            let mut packet = v;
            packet["capture"] = true.into();
            write(&writer, &packet);
        }
    });
    let mut input = std::io::stdin().lock();
    loop {
        let mut header = [0; 4];
        if input.read_exact(&mut header).is_err() {
            break;
        }
        let len = u32::from_le_bytes(header) as usize;
        if len > 24 * 1024 * 1024 {
            break;
        }
        let mut bytes = vec![0; len];
        if input.read_exact(&mut bytes).is_err() {
            break;
        }
        if let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
            if let Some(id) = value["browser_id"].as_str() {
                if let Ok(mut s) = identity.lock() {
                    *s = id.into();
                }
            }
            value["at_ms"] = now().into();
            let name = if value["type"] == "tab_frame" {
                format!(
                    "review-tab-frame-{}.json",
                    value["request_ms"].as_u64().unwrap_or(0)
                )
            } else {
                "review-browser.json".into()
            };
            let temp = root.join(format!("{name}.{}.tmp", std::process::id()));
            if fs::write(&temp, serde_json::to_vec(&value).unwrap()).is_ok() {
                let _ = fs::rename(temp, root.join(name));
            }
        }
    }
    closed.store(true, Ordering::Relaxed);
    let _ = pump.join();
}
fn write(out: &Arc<Mutex<std::io::Stdout>>, value: &serde_json::Value) {
    if let Ok(mut out) = out.lock() {
        let bytes = serde_json::to_vec(value).unwrap();
        let _ = out.write_all(&(bytes.len() as u32).to_le_bytes());
        let _ = out.write_all(&bytes);
        let _ = out.flush();
    }
}
