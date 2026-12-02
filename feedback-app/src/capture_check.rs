//! Local QA runner: stdin start/end/stop simulates the speech gate. It never
//! opens a microphone, calls a model, or writes into a real review session.
use crate::{capture_events, model::now, platform, sampling, Message};
use std::{
    io::{BufRead, Write},
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
pub fn run(folder: &Path) {
    let (tx, rx) = mpsc::channel();
    capture_events::watch(tx.clone(), eframe::egui::Context::default());
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.len() > 100 {
                continue;
            }
            if tx
                .send(Message::Voice(0, serde_json::json!({"type":line.trim()})))
                .is_err()
            {
                break;
            }
        }
    });
    let mut live = sampling::Live::default();
    let began = Instant::now();
    println!(
        "{}",
        serde_json::json!({"ready":true,"mode":"local_capture_check","folder":folder})
    );
    let _ = std::io::stdout().flush();
    while began.elapsed() < Duration::from_secs(120) {
        while let Ok(message) = rx.try_recv() {
            match message {
                Message::Voice(_, v) => match v["type"].as_str().unwrap_or("") {
                    "start" => live.start(now()),
                    "end" => live.end(now()),
                    "stop" => {
                        capture_events::active(false);
                        return;
                    }
                    _ => {}
                },
                Message::CaptureHint(h) => {
                    println!("{}", serde_json::json!({"event":h}));
                    live.signal(h);
                }
                _ => {}
            }
        }
        capture_events::active(live.context().is_some());
        if live.ready() {
            let trigger = live.trigger.take().unwrap_or("during".into());
            if let Some(until) = live.capture_until_ms() {
                match platform::sample(
                    folder,
                    live.policy.clone(),
                    &trigger,
                    platform::CaptureOptions::default(),
                    until,
                    live.hint.take(),
                ) {
                    Ok(value) => {
                        if let Ok(policy) = serde_json::from_value(value["policy"].clone()) {
                            live.policy = policy;
                        }
                        println!(
                            "{}",
                            serde_json::json!({"at_ms":now(),"capture":value["capture"]["id"],"reason":value["reason"],"diagnostic":value["diagnostic"]})
                        );
                    }
                    Err(e) => println!("{}", serde_json::json!({"error":e})),
                }
            }
            live.next = Instant::now() + Duration::from_millis(750);
        }
        let _ = std::io::stdout().flush();
        std::thread::sleep(Duration::from_millis(30));
    }
    capture_events::active(false);
}
