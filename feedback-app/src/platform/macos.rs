//! ScreenCaptureKit and AppKit implementation. AX enrichment is explicitly deferred.
use crate::{
    capture_settings::CaptureMode,
    model::{now, Capture},
    review_target::{NativeTarget, Target},
    sampling::{Hint, Policy, Probe},
};
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    fs,
    path::Path,
    sync::{mpsc::Sender, OnceLock},
};

#[repr(C)]
struct Frame {
    pixels: *mut u8,
    width: u32,
    height: u32,
    x: f64,
    y: f64,
    scale: f64,
    cursor_x: f64,
    cursor_y: f64,
    at_ms: u64,
    error: [c_char; 512],
}
unsafe extern "C" {
    #[cfg(test)]
    fn pulse_frame_size() -> usize;
    #[cfg(test)]
    fn pulse_fixture_pixels(out: *mut Frame) -> c_int;
    fn pulse_targets() -> *mut c_char;
    fn pulse_free(ptr: *mut c_void);
    fn pulse_screen_permission(request: c_int) -> c_int;
    fn pulse_validate(mode: c_int, ident: u32, pid: u32) -> c_int;
    fn pulse_capture(mode: c_int, ident: u32, pid: u32, max: usize, out: *mut Frame) -> c_int;
    fn pulse_display_scale(x: f64, y: f64) -> f64;
    fn pulse_cursor(x: *mut f64, y: *mut f64);
    fn pulse_work_area(rect: *mut f64);
    fn pulse_dock_regions(rects: *const f64, count: usize);
    fn pulse_configure_windows();
    fn pulse_restore_target(pid: u32);
    fn pulse_reduce_motion() -> c_int;
    fn pulse_hotkeys(callback: extern "C" fn(c_int), key: u32, mods: u32) -> c_int;
    fn pulse_dock_menu(automatic: c_int) -> c_int;
    fn pulse_permissions(request_microphone: c_int) -> *mut c_char;
    fn pulse_request_microphone(callback: extern "C" fn(c_int)) -> c_int;
}
unsafe fn owned_json(ptr: *mut c_char) -> serde_json::Value {
    if ptr.is_null() {
        return serde_json::Value::Null;
    }
    let value = serde_json::from_slice(CStr::from_ptr(ptr).to_bytes()).unwrap_or_default();
    pulse_free(ptr.cast());
    value
}
pub fn permissions() -> serde_json::Value {
    unsafe { owned_json(pulse_permissions(0)) }
}
pub enum MicPermission {
    Ready,
    Prompting,
    Denied(String),
}
static MIC_CALLBACK: OnceLock<(Sender<crate::Message>, eframe::egui::Context)> = OnceLock::new();
extern "C" fn mic_permission_result(granted: c_int) {
    if let Some((tx, ctx)) = MIC_CALLBACK.get() {
        let _ = tx.send(crate::Message::MicrophonePermission(granted != 0));
        ctx.request_repaint();
    }
}
pub fn prepare_microphone(
    tx: Sender<crate::Message>,
    ctx: eframe::egui::Context,
) -> MicPermission {
    let _ = MIC_CALLBACK.set((tx, ctx));
    match unsafe { pulse_request_microphone(mic_permission_result) } {
        3 => MicPermission::Ready,
        0 => MicPermission::Prompting,
        _ => MicPermission::Denied(
            "Allow Pulse microphone access in System Settings, then resume the review. No audio has been recorded."
                .into(),
        ),
    }
}
#[derive(Clone, Copy, Default)]
#[allow(dead_code)] // Fields retained for shared cross-platform CaptureOptions signature.
pub struct CaptureOptions {
    pub mode: CaptureMode,
    pub owner_pid: u32,
    pub target: i64,
}
fn identity(target: &Target) -> Result<(c_int, u32), String> {
    match (&target.native,target.mode){
        (Some(NativeTarget::MacosWindow{window_id}),CaptureMode::SelectedWindow) if *window_id>0&&target.pid>0=>Ok((1,*window_id)),
        (Some(NativeTarget::MacosDisplay{display_id}),CaptureMode::FullScreen) if *display_id>0=>Ok((2,*display_id)),
        _=>Err("Choose a window or screen on this Mac. Tab capture and following the active window are not enabled in the Mac prototype.".into()),
    }
}
pub fn validate_target(target: &Target) -> Result<(), String> {
    let (mode, id) = identity(target)?;
    if unsafe { pulse_screen_permission(1) } == 0 {
        return Err(
            "Allow Pulse screen recording in System Settings, then refresh your review target."
                .into(),
        );
    }
    if unsafe { pulse_validate(mode, id, target.pid) } == 0 {
        return Err(format!("The selected source ‘{}’ is unavailable. Choose it again. Capture scope was not widened.",target.title));
    }
    Ok(())
}
pub fn validate_capture_target() -> Result<(), String> {
    let target = crate::review_target::load().ok_or("Choose a window or screen first.")?;
    let (mode, id) = identity(&target)?;
    // Background validation must not open consent dialogs.
    if unsafe { pulse_screen_permission(0) } == 0 {
        return Err(
            "Screen recording permission is missing. Open review target settings to retry.".into(),
        );
    }
    if unsafe { pulse_validate(mode, id, target.pid) } == 0 {
        return Err("Selected source is closed or minimized. Choose a new review target.".into());
    }
    Ok(())
}
pub fn capture_targets() -> Vec<Target> {
    unsafe {
        pulse_screen_permission(1);
        serde_json::from_value(owned_json(pulse_targets())).unwrap_or_default()
    }
}
pub fn review_target(_owner: u32) -> i64 {
    crate::review_target::load()
        .and_then(|t| identity(&t).ok())
        .map(|(_, id)| id as i64)
        .unwrap_or(0)
}
struct Screen {
    capture: Capture,
    pixels: Vec<u8>,
    source: i64,
}
fn acquire_target(target: &Target, max: usize) -> Result<Screen, String> {
    let (mode, id) = identity(target)?;
    let mut frame: Frame = unsafe { std::mem::zeroed() };
    let result = unsafe { pulse_capture(mode, id, target.pid, max, &mut frame) };
    if result == 0 {
        return Err(unsafe { CStr::from_ptr(frame.error.as_ptr()) }
            .to_string_lossy()
            .into_owned());
    }
    struct Pixels(*mut u8);
    impl Drop for Pixels {
        fn drop(&mut self) {
            unsafe { pulse_free(self.0.cast()) }
        }
    }
    let _guard = Pixels(frame.pixels);
    let len = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .and_then(|n| n.checked_mul(4))
        .filter(|n| *n <= max)
        .ok_or("Screenshot exceeds memory budget")?;
    if frame.pixels.is_null() || len == 0 || !frame.scale.is_finite() || frame.scale <= 0. {
        return Err("Invalid native screenshot".into());
    }
    let pixels = unsafe { std::slice::from_raw_parts(frame.pixels, len) }.to_vec();
    let at = frame.at_ms;
    Ok(Screen{source:id as i64,pixels,capture:Capture{
        id:format!("frame-{at}"),image:format!("frame-{at}.png"),at_ms:at,capture_mode:target.mode,
        origin:[(frame.x*frame.scale).round()as i32,(frame.y*frame.scale).round()as i32],size:[frame.width,frame.height],
        cursor:[(frame.cursor_x*frame.scale).round()as i32,(frame.cursor_y*frame.scale).round()as i32],window:target.title.clone(),
        accessibility_status:"Native macOS accessibility enrichment is not implemented; screenshot and speech context only".into(),..Default::default()
    }})
}
fn acquire(options: CaptureOptions) -> Result<Screen, String> {
    let target = crate::review_target::load()
        .ok_or("Choose a review target before capturing. No desktop fallback was used.")?;
    if target.mode != options.mode {
        return Err("Review target changed. Retry capture.".into());
    }
    let result = acquire_target(&target, 96 * 1024 * 1024)?;
    if crate::review_target::load().as_ref() != Some(&target) {
        return Err("Review target changed during capture; discarded the old image.".into());
    }
    Ok(result)
}
fn probe(screen: &Screen) -> Probe {
    let [w, h] = screen.capture.size;
    let mut colors = Vec::with_capacity(96 * 54);
    for gy in 0..54u32 {
        for gx in 0..96u32 {
            let mut sum = [0u32; 3];
            for sy in 0..4u32 {
                for sx in 0..4u32 {
                    let x = ((gx * 8 + sx * 2 + 1) * w / (96 * 8)).min(w - 1);
                    let y = ((gy * 8 + sy * 2 + 1) * h / (54 * 8)).min(h - 1);
                    let i = ((y * w + x) * 4) as usize;
                    for c in 0..3 {
                        sum[c] += screen.pixels[i + c] as u32;
                    }
                }
            }
            colors.push([
                (sum[0] / 16) as u8,
                (sum[1] / 16) as u8,
                (sum[2] / 16) as u8,
            ]);
        }
    }
    Probe {
        at_ms: screen.capture.at_ms,
        origin: screen.capture.origin,
        size: screen.capture.size,
        window_id: screen.source,
        colors,
        grid: [96, 54],
    }
}
fn retain(screen: Screen, folder: &Path) -> Result<Capture, String> {
    use image::ImageEncoder;
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let file = fs::File::create(folder.join(&screen.capture.image)).map_err(|e| e.to_string())?;
    image::codecs::png::PngEncoder::new_with_quality(
        file,
        image::codecs::png::CompressionType::Fast,
        image::codecs::png::FilterType::Sub,
    )
    .write_image(
        &screen.pixels,
        screen.capture.size[0],
        screen.capture.size[1],
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| e.to_string())?;
    Ok(screen.capture)
}
pub fn target_thumbnail(target: &Target) -> Result<eframe::egui::ColorImage, String> {
    let s = acquire_target(target, 96 * 1024 * 1024)?;
    let image = image::RgbaImage::from_raw(s.capture.size[0], s.capture.size[1], s.pixels)
        .ok_or("Invalid screenshot preview")?;
    let small = image::DynamicImage::ImageRgba8(image)
        .thumbnail(560, 320)
        .to_rgba8();
    Ok(eframe::egui::ColorImage::from_rgba_unmultiplied(
        [small.width() as usize, small.height() as usize],
        small.as_raw(),
    ))
}
pub fn capture(folder: &Path, options: CaptureOptions) -> Result<Capture, String> {
    retain(acquire(options)?, folder)
}
pub fn hold_capture(folder: &Path, options: CaptureOptions) -> Result<serde_json::Value, String> {
    let screen = acquire(options)?;
    let signature = probe(&screen);
    Ok(serde_json::json!({"capture":retain(screen,folder)?,"probe":signature}))
}
pub fn buffer_pixels(
    _folder: &Path,
    options: CaptureOptions,
) -> Result<(Capture, Vec<u8>, Probe, Option<Hint>), String> {
    let mut screen = acquire(options)?;
    let signature = probe(&screen);
    // Shared ring stores BGRX; screenshots/receipts are converted only when selected.
    for p in screen.pixels.chunks_exact_mut(4) {
        p.swap(0, 2);
    }
    // Probe and later probes must use the same channel order.
    let mut signature = signature;
    for c in &mut signature.colors {
        c.swap(0, 2);
    }
    screen.capture.buffered = true;
    screen.capture.observed_until_ms = Some(screen.capture.at_ms);
    screen.capture.id = format!("buffer-{}", screen.capture.id);
    screen.capture.image = format!("{}.png", screen.capture.id);
    Ok((screen.capture, screen.pixels, signature, None))
}
pub fn sample(
    folder: &Path,
    mut policy: Policy,
    trigger: &str,
    options: CaptureOptions,
    until: u64,
    hint: Option<Hint>,
) -> Result<serde_json::Value, String> {
    if now() >= until || !matches!(trigger, "speech_start" | "resume" | "during" | "speech_end") {
        return Ok(serde_json::json!({"policy":policy,"capture":null,"reason":null}));
    }
    let screen = acquire(options)?;
    let signature = probe(&screen);
    if signature.at_ms >= until {
        return Ok(serde_json::json!({"policy":policy,"capture":null,"reason":null}));
    }
    let reason = policy
        .consider_with_hint(&signature, trigger, hint.as_ref())
        .map(str::to_owned);
    let capture = if reason.is_some() {
        let c = retain(screen, folder)?;
        policy.retained(signature, c.id.clone());
        Some(c)
    } else {
        None
    };
    Ok(serde_json::json!({"policy":policy,"capture":capture,"reason":reason}))
}
pub fn background_priority() {} // Optional scheduling hint; never changes capture semantics.
pub fn no_console(cmd: &mut std::process::Command) {
    cmd.env(
        "PULSE_GUIDED_REVIEW",
        if cfg!(feature = "guided-review") {
            "1"
        } else {
            "0"
        },
    );
}
pub fn reduce_motion() -> bool {
    unsafe { pulse_reduce_motion() != 0 }
}
pub fn cursor_in_points(_scale: f32) -> Option<eframe::egui::Pos2> {
    let (mut x, mut y) = (0., 0.);
    unsafe { pulse_cursor(&mut x, &mut y) }
    Some(eframe::egui::pos2(x as f32, y as f32))
}
pub fn desktop_work_area() -> [f32; 4] {
    let mut rect = [0.; 4];
    unsafe { pulse_work_area(rect.as_mut_ptr()) };
    rect.map(|v| v as f32)
}
pub fn display_scale(origin: [i32; 2]) -> f32 {
    let primary = unsafe { pulse_display_scale(0., 0.) }.max(1.);
    (unsafe { pulse_display_scale(origin[0] as f64 / primary, origin[1] as f64 / primary) }) as f32
}
pub fn dock_region(rects: &[eframe::egui::Rect]) {
    let rects: Vec<f64> = rects
        .iter()
        .flat_map(|r| {
            [
                r.left() as f64,
                r.top() as f64,
                r.right() as f64,
                r.bottom() as f64,
            ]
        })
        .collect();
    unsafe { pulse_dock_regions(rects.as_ptr(), rects.len() / 4) }
}
pub fn exclude_review_windows(_active: bool) {
    unsafe { pulse_configure_windows() }
} // SCK filters always exclude this process for display capture.
pub fn dock_menu(_mode: CaptureMode, automatic: bool) -> i32 {
    unsafe { pulse_dock_menu(automatic as i32) }
}
pub fn restore_review_focus() {
    if let Some(t) = crate::review_target::load() {
        unsafe { pulse_restore_target(t.pid) }
    }
}
static HOTKEYS: OnceLock<(Sender<crate::Message>, eframe::egui::Context)> = OnceLock::new();
extern "C" fn hotkey(event: c_int) {
    if let Some((tx, ctx)) = HOTKEYS.get() {
        let message = match event {
            1 => crate::Message::Hotkey,
            2 => crate::Message::HoldStart,
            3 => crate::Message::HoldEnd,
            _ => return,
        };
        let _ = tx.send(message);
        ctx.request_repaint();
    }
}
pub fn capture_hotkey(tx: Sender<crate::Message>, ctx: eframe::egui::Context) {
    let _ = HOTKEYS.set((tx.clone(), ctx));
    let (_, key, mods) = draw_key_spec();
    if unsafe { pulse_hotkeys(hotkey, key, mods) } != 3 {
        let _=tx.send(crate::Message::Status("A review shortcut is unavailable. Check macOS keyboard shortcuts or restart with --draw-key Option+Space, --draw-key F7, --draw-key F8, or --draw-key F9.".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_frame_abi_and_rgba_row_order_match_rust() {
        unsafe {
            assert_eq!(pulse_frame_size(), std::mem::size_of::<Frame>());
            let mut frame: Frame = std::mem::zeroed();
            assert_eq!(pulse_fixture_pixels(&mut frame), 1);
            let actual = std::slice::from_raw_parts(frame.pixels, 16).to_vec();
            pulse_free(frame.pixels.cast());
            assert_eq!(
                actual,
                [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]
            );
        }
    }
    #[test]
    fn cross_platform_target_ids_fail_closed() {
        assert!(identity(&Target {
            mode: CaptureMode::SelectedWindow,
            hwnd: 123,
            pid: 1,
            ..Default::default()
        })
        .is_err());
    }
    #[test]
    fn native_id_cannot_be_used_with_a_different_mode() {
        assert!(identity(&Target {
            mode: CaptureMode::FullScreen,
            native: Some(NativeTarget::MacosWindow { window_id: 3 }),
            pid: 1,
            ..Default::default()
        })
        .is_err());
    }
    #[test]
    fn silent_sampling_does_not_invoke_native_capture() {
        let value = sample(
            Path::new("unused"),
            Policy::default(),
            "idle",
            CaptureOptions::default(),
            u64::MAX,
            None,
        )
        .unwrap();
        assert!(value["capture"].is_null());
    }
    #[test]
    fn draw_key_defaults_to_section_and_supports_overrides() {
        assert_eq!(parse_draw_key(None), ("§", 0x0A, 0));
        assert_eq!(parse_draw_key(Some("§")), ("§", 0x0A, 0));
        assert_eq!(parse_draw_key(Some("Option+Space")), ("⌥Space", 0x31, 2048));
        assert_eq!(parse_draw_key(Some("`")), ("`", 0x32, 0));
        assert_eq!(parse_draw_key(Some("F8")), ("F8", 100, 0));
    }
}

// Screenshot requests own their buffers; there is no persistent capture session.
pub fn release_capture() {}

fn parse_draw_key(raw: Option<&str>) -> (&'static str, u32, u32) {
    // Carbon virtual key codes & modifiers: kVK_ISO_Section=0x0A, kVK_Space=0x31,
    // kVK_ANSI_Grave=0x32, kVK_F7=98, kVK_F8=100, kVK_F9=101, optionKey=2048.
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("option+space" | "opt+space" | "alt+space" | "⌥space") => ("⌥Space", 0x31, 2048),
        Some("grave" | "`") => ("`", 0x32, 0),
        Some("f7") => ("F7", 98, 0),
        Some("f8") => ("F8", 100, 0),
        Some("f9") => ("F9", 101, 0),
        Some("section" | "§") | None | Some(_) => ("§", 0x0A, 0),
    }
}
fn draw_key_spec() -> (&'static str, u32, u32) {
    static SPEC: OnceLock<(&'static str, u32, u32)> = OnceLock::new();
    *SPEC.get_or_init(|| {
        let args: Vec<_> = std::env::args().collect();
        let value = args
            .windows(2)
            .find(|p| p[0] == "--draw-key")
            .map(|p| p[1].clone())
            .or_else(|| std::env::var("PULSE_DRAW_KEY").ok());
        parse_draw_key(value.as_deref())
    })
}
/// CLI survives LaunchServices' restricted GUI environment; retain a single key.
pub fn draw_key_label() -> &'static str {
    draw_key_spec().0
}
