//! Windows accessibility notifications are local hints. The speech gate and
//! pixel verification decide whether an image is acquired or retained.
use crate::{model::now, sampling::Hint, Message};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
};
use windows::Win32::{
    Foundation::*,
    UI::{Accessibility::*, WindowsAndMessaging::*},
};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static TARGET: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
pub fn target(mode:crate::capture_settings::CaptureMode){
    let hwnd=match mode{
        crate::capture_settings::CaptureMode::SelectedWindow=>crate::review_target::load().map(|t|t.hwnd).unwrap_or(-1),
        crate::capture_settings::CaptureMode::BrowserTab=>-1,
        _=>0,
    };TARGET.store(hwnd,Ordering::Relaxed);
}
pub fn active(value: bool) {
    ACTIVE.store(value, Ordering::Relaxed);
}
struct Sink {
    tx: Sender<Message>,
    ctx: eframe::egui::Context,
    last_ms: u64,
}
thread_local! { static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) }; }

unsafe extern "system" fn event(
    _hook: HWINEVENTHOOK,
    kind: u32,
    hwnd: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    if !ACTIVE.load(Ordering::Relaxed) || hwnd.is_invalid() {
        return;
    }
    let locked=TARGET.load(Ordering::Relaxed);
    if locked==-1 || (locked!=0 && unsafe{GetAncestor(hwnd,GA_ROOTOWNER)}.0 as i64!=locked){return}
    let foreground = unsafe { GetForegroundWindow() };
    let (mut pid, mut source_pid) = (0, 0);
    unsafe {
        GetWindowThreadProcessId(foreground, Some(&mut pid));
        GetWindowThreadProcessId(hwnd, Some(&mut source_pid));
    }
    if pid == std::process::id() || source_pid == std::process::id() {
        return;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    if root != foreground {
        let popup = matches!(
            kind,
            EVENT_SYSTEM_MENUPOPUPSTART
                | EVENT_SYSTEM_MENUSTART
                | EVENT_SYSTEM_DIALOGSTART
                | EVENT_OBJECT_SHOW
        );
        if source_pid != pid || !popup {
            return;
        }
    }
    let signal = match kind {
        EVENT_SYSTEM_MENUPOPUPSTART | EVENT_SYSTEM_MENUSTART => "menu_open",
        EVENT_SYSTEM_DIALOGSTART => "window_open",
        EVENT_SYSTEM_FOREGROUND => "foreground",
        EVENT_OBJECT_SHOW => "element_show",
        EVENT_OBJECT_HIDE => "element_hide",
        EVENT_OBJECT_REORDER => "structure",
        EVENT_OBJECT_VALUECHANGE => "value",
        EVENT_OBJECT_NAMECHANGE | EVENT_OBJECT_STATECHANGE => "property",
        EVENT_OBJECT_FOCUS => "focus",
        _ => return,
    };
    let at = now();
    SINK.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(sink) = slot.as_mut() else {
            return;
        };
        let urgent = matches!(signal, "menu_open" | "window_open");
        if at.saturating_sub(sink.last_ms) < if urgent { 40 } else { 120 } {
            return;
        }
        sink.last_ms = at;
        let hint = Hint {
            at_ms: at,
            window_id: foreground.0 as i64,
            kind: signal.into(),
            rect: None,
        };
        // Keep callbacks fast; provider/tree inspection happens only after selection.
        let _ = (object, child);
        let _ = sink.tx.send(Message::CaptureHint(hint));
        sink.ctx.request_repaint();
    });
}

pub fn watch(tx: Sender<Message>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || unsafe {
        SINK.with(|slot| {
            *slot.borrow_mut() = Some(Sink {
                tx,
                ctx,
                last_ms: 0,
            })
        });
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        let hooks = [
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(event),
                0,
                0,
                flags,
            ),
            SetWinEventHook(
                EVENT_SYSTEM_MENUSTART,
                EVENT_SYSTEM_MENUPOPUPSTART,
                None,
                Some(event),
                0,
                0,
                flags,
            ),
            SetWinEventHook(
                EVENT_SYSTEM_DIALOGSTART,
                EVENT_SYSTEM_DIALOGSTART,
                None,
                Some(event),
                0,
                0,
                flags,
            ),
            SetWinEventHook(
                EVENT_OBJECT_SHOW,
                EVENT_OBJECT_VALUECHANGE,
                None,
                Some(event),
                0,
                0,
                flags,
            ),
        ];
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        for hook in hooks {
            if !hook.is_invalid() {
                let _ = UnhookWinEvent(hook);
            }
        }
    });
}
