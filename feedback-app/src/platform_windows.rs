use crate::capture_settings::CaptureMode;
use crate::model::{now, Capture, Element};
use crate::sampling::{Hint, Policy, Probe};
use std::sync::atomic::{AtomicI64, Ordering};
use std::{fs, path::Path};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::Com::*,
    UI::{Accessibility::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, Default)]
pub struct CaptureOptions {
    pub mode: CaptureMode,
    pub owner_pid: u32,
    pub target: i64,
}
static LAST_REVIEW_WINDOW: AtomicI64 = AtomicI64::new(0);
fn valid_locked_window(target:&crate::review_target::Target)->bool { unsafe {
    let hwnd=HWND(target.hwnd as *mut _);let mut pid=0;
    GetWindowThreadProcessId(hwnd,Some(&mut pid));
    target.pid!=0 && pid==target.pid && external_window(hwnd,std::process::id()) && IsWindow(Some(hwnd)).as_bool()
} }
/// Cheap boundary checks only: no capture, accessibility walk or window enumeration.
pub fn validate_target(target:&crate::review_target::Target)->Result<(),String>{
    match target.mode {
        CaptureMode::SelectedWindow if !valid_locked_window(target)=>Err(format!("The selected window ‘{}’ is closed or minimized. Choose the window you want to review.",target.title)),
        CaptureMode::FullScreen if target.display.is_empty()||selected_display(&target.display).is_none()=>Err("The selected display is unavailable. Choose a screen to review.".into()),
        CaptureMode::BrowserTab if !crate::review_target::browser().is_some_and(|v|crate::review_target::browser_matches(target,&v))=>Err("The selected browser tab is unavailable. Return to that tab or choose a new review target.".into()),
        _=>Ok(())
    }
}
pub fn validate_capture_target()->Result<(),String>{
    validate_target(&crate::review_target::load().ok_or("Choose a screen, window or browser tab before capturing.")?)
}
pub fn target_thumbnail(target:&crate::review_target::Target)->Result<eframe::egui::ColorImage,String>{
    if target.mode!=CaptureMode::SelectedWindow{return Err("Window preview requires a specific window".into());}
    validate_target(target)?;
    let (w,h,mut pixels)=crate::window_capture::pixels(HWND(target.hwnd as *mut _),96*1024*1024)?;
    validate_target(target)?;
    for p in pixels.chunks_exact_mut(4){p.swap(0,2);p[3]=255;}
    let image=image::RgbaImage::from_raw(w,h,pixels).ok_or("Invalid window preview")?;
    let small=image::DynamicImage::ImageRgba8(image).thumbnail(560,320).to_rgba8();
    Ok(eframe::egui::ColorImage::from_rgba_unmultiplied([small.width()as usize,small.height()as usize],small.as_raw()))
}
#[cfg(test)]mod target_availability_tests{
    use super::*;
    #[test]fn stale_window_and_disconnected_display_require_a_new_choice(){
        let window=crate::review_target::Target{mode:CaptureMode::SelectedWindow,title:"Old demo browser".into(),hwnd:0,pid:123,..Default::default()};
        assert!(validate_target(&window).unwrap_err().contains("Old demo browser"));
        let display=crate::review_target::Target{mode:CaptureMode::FullScreen,display:"not-an-attached-display".into(),..Default::default()};
        assert!(validate_target(&display).is_err());
    }
}
fn selected_display(name:&str)->Option<HMONITOR>{unsafe{
    struct Find<'a>{name:&'a str,found:Option<HMONITOR>}
    unsafe extern "system" fn visit(monitor:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->windows::core::BOOL{
        let state=&mut *(data.0 as *mut Find);let mut info=MONITORINFOEXW::default();info.monitorInfo.cbSize=std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor,&mut info as *mut _ as *mut MONITORINFO).as_bool(){
            let end=info.szDevice.iter().position(|c|*c==0).unwrap_or(info.szDevice.len());
            if String::from_utf16_lossy(&info.szDevice[..end])==state.name{state.found=Some(monitor);}
        }true.into()
    }
    let mut state=Find{name,found:None};let _=EnumDisplayMonitors(None,None,Some(visit),LPARAM((&mut state as *mut Find) as isize));state.found
}}
pub fn capture_targets()->Vec<crate::review_target::Target>{unsafe{
    use crate::review_target::Target;
    unsafe extern "system" fn display(monitor:HMONITOR,_:HDC,_:*mut RECT,data:LPARAM)->windows::core::BOOL{
        let list=&mut *(data.0 as *mut Vec<Target>);let mut info=MONITORINFOEXW::default();info.monitorInfo.cbSize=std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(monitor,&mut info as *mut _ as *mut MONITORINFO).as_bool(){
            let end=info.szDevice.iter().position(|c|*c==0).unwrap_or(info.szDevice.len());let r=info.monitorInfo.rcMonitor;
            list.push(Target{mode:CaptureMode::FullScreen,title:format!("Screen {} · {} × {}",list.len()+1,r.right-r.left,r.bottom-r.top),display:String::from_utf16_lossy(&info.szDevice[..end]),..Default::default()});
        }true.into()
    }
    unsafe extern "system" fn window(hwnd:HWND,data:LPARAM)->windows::core::BOOL{
        if !external_window(hwnd,std::process::id()) || GetAncestor(hwnd,GA_ROOTOWNER)!=hwnd{return true.into()}
        let ex=GetWindowLongPtrW(hwnd,GWL_EXSTYLE) as u32;
        if ex&WS_EX_TOOLWINDOW.0!=0&&ex&WS_EX_APPWINDOW.0==0{return true.into()}
        let mut title=[0u16;512];let len=GetWindowTextW(hwnd,&mut title);if len==0{return true.into()}
        let mut pid=0;GetWindowThreadProcessId(hwnd,Some(&mut pid));
        (&mut *(data.0 as *mut Vec<Target>)).push(Target{mode:CaptureMode::SelectedWindow,title:String::from_utf16_lossy(&title[..len as usize]),hwnd:hwnd.0 as i64,pid,..Default::default()});true.into()
    }
    let mut list=Vec::<Target>::new();let data=LPARAM((&mut list as *mut Vec<Target>) as isize);
    let _=EnumDisplayMonitors(None,None,Some(display),data);let _=EnumWindows(Some(window),data);
    if let Some(v)=crate::review_target::browser(){
        list.push(Target{mode:CaptureMode::BrowserTab,title:v["title"].as_str().unwrap_or("Browser tab").into(),
            tab_id:v["tab_id"].as_i64().unwrap_or(0),browser_id:v["browser_id"].as_str().unwrap_or("").into(),..Default::default()});
    }list
}}

fn grab_tab(max_bytes:usize,rgba:bool)->Result<Screen,String>{
    use base64::Engine;
    let frame=crate::review_target::request_tab()?;
    let url=frame["image"].as_str().ok_or("Tab screenshot missing")?;
    let data=url.strip_prefix("data:image/png;base64,").ok_or("Unexpected tab image format")?;
    if data.len()>24*1024*1024{return Err("Tab screenshot exceeds memory budget".into())}
    let bytes=base64::engine::general_purpose::STANDARD.decode(data).map_err(|_|"Invalid tab image")?;
    let mut reader=image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().map_err(|e|e.to_string())?;
    let mut limits=image::Limits::default();limits.max_alloc=Some(max_bytes as u64);limits.max_image_width=Some(16384);limits.max_image_height=Some(16384);reader.limits(limits);
    let image=reader.decode().map_err(|e|e.to_string())?.to_rgba8();
    let [w,h]=[image.width(),image.height()];if (w as usize)*(h as usize)*4>max_bytes{return Err("Tab screenshot exceeds memory budget".into())}
    let mut pixels=image.into_raw();if !rgba{for pixel in pixels.chunks_exact_mut(4){pixel.swap(0,2);}}
    let at=frame["captured_at_ms"].as_u64().unwrap_or(0);
    if now().saturating_sub(at)>1500{return Err("Tab screenshot expired".into())}
    let context=frame["context"].clone();let pointer=&context["pointer"];
    let viewport=&context["viewport"];let sx=w as f64/viewport[0].as_f64().unwrap_or(w as f64).max(1.);let sy=h as f64/viewport[1].as_f64().unwrap_or(h as f64).max(1.);
    Ok(Screen{capture:Capture{id:format!("frame-{at}"),at_ms:at,image:format!("frame-{at}.png"),capture_mode:CaptureMode::BrowserTab,
        origin:[0,0],size:[w,h],cursor:[(pointer["x"].as_f64().unwrap_or(0.)*sx) as i32,(pointer["y"].as_f64().unwrap_or(0.)*sy) as i32],
        window:context["title"].as_str().unwrap_or("Browser tab").into(),browser:Some(context),accessibility_status:"Selected tab DOM only; native window tree excluded".into(),..Default::default()},pixels,hwnd:HWND::default()})
}
fn grab_locked(max_bytes:usize,rgba:bool)->Result<Screen,String>{unsafe{
    let target=crate::review_target::load().filter(|t|t.mode==CaptureMode::SelectedWindow&&valid_locked_window(t)).ok_or("Selected window is closed or minimized. Capture is paused; choose a review target.")?;
    let hwnd=HWND(target.hwnd as *mut _);
    let bounds=visible_bounds(hwnd).ok_or("Selected window has no visible bounds")?;
    let (w,h,mut pixels)=crate::window_capture::pixels(hwnd,max_bytes)?;
    if !valid_locked_window(&target){return Err("Selected window became unavailable during capture".into())}
    for p in pixels.chunks_exact_mut(4){if rgba{p.swap(0,2);}p[3]=255;}
    let mut title=[0u16;512];let len=GetWindowTextW(hwnd,&mut title);let at=now();let mut pointer=POINT::default();let _=GetCursorPos(&mut pointer);
    Ok(Screen{capture:Capture{id:format!("frame-{at}"),at_ms:at,image:format!("frame-{at}.png"),capture_mode:CaptureMode::SelectedWindow,origin:[bounds.left,bounds.top],size:[w,h],cursor:[pointer.x,pointer.y],window:String::from_utf16_lossy(&title[..len as usize]),..Default::default()},pixels,hwnd})
}}
unsafe fn external_window(hwnd: HWND, owner: u32) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    !hwnd.is_invalid()
        && pid != 0
        && pid != owner
        && IsWindowVisible(hwnd).as_bool()
        && !IsIconic(hwnd).as_bool()
        && hwnd != GetDesktopWindow()
        && hwnd != GetShellWindow()
}
pub fn review_target(owner: u32) -> i64 {
    unsafe {
        let foreground = GetForegroundWindow();
        if external_window(foreground, owner) {
            let root = GetAncestor(foreground, GA_ROOTOWNER);
            let target = if external_window(root, owner) {
                root
            } else {
                foreground
            };
            LAST_REVIEW_WINDOW.store(target.0 as i64, Ordering::Relaxed);
            return target.0 as i64;
        }
        let cached = LAST_REVIEW_WINDOW.load(Ordering::Relaxed);
        if external_window(HWND(cached as *mut _), owner) {
            cached
        } else {
            0
        }
    }
}
unsafe fn resolve_window(options: CaptureOptions, point: POINT) -> HWND {
    if options.mode == CaptureMode::SelectedWindow {
        return crate::review_target::load().filter(|t|t.mode==options.mode)
            .filter(valid_locked_window).map(|t|HWND(t.hwnd as *mut _)).unwrap_or_default();
    }
    let foreground = GetForegroundWindow();
    let hint = HWND(options.target as *mut _);
    let pointed = GetAncestor(WindowFromPoint(point), GA_ROOT);
    for hwnd in [foreground, hint, pointed] {
        if external_window(hwnd, options.owner_pid) {
            if options.mode == CaptureMode::FullScreen
                && MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST)
                    != MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
            {
                continue;
            }
            let root = GetAncestor(hwnd, GA_ROOTOWNER);
            return if external_window(root, options.owner_pid) {
                root
            } else {
                hwnd
            };
        }
    }
    HWND::default()
}
fn clipped_rect(rect: RECT, desktop: RECT) -> Option<RECT> {
    let r = RECT {
        left: rect.left.max(desktop.left),
        top: rect.top.max(desktop.top),
        right: rect.right.min(desktop.right),
        bottom: rect.bottom.min(desktop.bottom),
    };
    (r.right > r.left && r.bottom > r.top && r.right - r.left <= 16384 && r.bottom - r.top <= 16384)
        .then_some(r)
}
unsafe fn visible_bounds(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    if windows::Win32::Graphics::Dwm::DwmGetWindowAttribute(
        hwnd,
        windows::Win32::Graphics::Dwm::DWMWA_EXTENDED_FRAME_BOUNDS,
        (&mut rect as *mut RECT).cast(),
        std::mem::size_of::<RECT>() as u32,
    )
    .is_err()
    {
        GetWindowRect(hwnd, &mut rect).ok()?;
    }
    (rect.right > rect.left && rect.bottom > rect.top).then_some(rect)
}
unsafe fn active_bounds(hwnd: HWND) -> Result<RECT, String> {
    let bounds = visible_bounds(hwnd).ok_or("Active window is not available")?;
    struct Owned {
        root: HWND,
        rect: RECT,
        count: usize,
    }
    unsafe extern "system" fn include(hwnd: HWND, data: LPARAM) -> windows::core::BOOL {
        let state = &mut *(data.0 as *mut Owned);
        state.count += 1;
        if state.count > 64 {
            return false.into();
        }
        if IsWindowVisible(hwnd).as_bool()
            && !IsIconic(hwnd).as_bool()
            && GetAncestor(hwnd, GA_ROOTOWNER) == state.root
        {
            if let Some(r) = visible_bounds(hwnd) {
                state.rect.left = state.rect.left.min(r.left);
                state.rect.top = state.rect.top.min(r.top);
                state.rect.right = state.rect.right.max(r.right);
                state.rect.bottom = state.rect.bottom.max(r.bottom);
            }
        }
        true.into()
    }
    let mut state = Owned {
        root: hwnd,
        rect: bounds,
        count: 0,
    };
    let thread = GetWindowThreadProcessId(hwnd, None);
    let _ = EnumThreadWindows(
        thread,
        Some(include),
        LPARAM((&mut state as *mut Owned) as isize),
    );
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    clipped_rect(
        state.rect,
        RECT {
            left: x,
            top: y,
            right: x + GetSystemMetrics(SM_CXVIRTUALSCREEN),
            bottom: y + GetSystemMetrics(SM_CYVIRTUALSCREEN),
        },
    )
    .ok_or("Active window has no visible capture area".into())
}
struct Screen {
    capture: Capture,
    pixels: Vec<u8>,
    hwnd: HWND,
}
struct CaptureDpi(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT);
impl Drop for CaptureDpi {
    fn drop(&mut self){unsafe{windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(self.0);}}
}
fn grab(options: CaptureOptions) -> Result<Screen, String> {
    grab_limited(options, usize::MAX, true)
}
fn grab_limited(options: CaptureOptions, max_bytes: usize, rgba: bool) -> Result<Screen, String> {
    let _scope_dpi=CaptureDpi(unsafe{windows::Win32::UI::HiDpi::SetThreadDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)});
    let boundary=crate::review_target::load().ok_or("Choose a review target before capturing. No desktop fallback was used.")?;
    if boundary.mode!=options.mode{return Err("Review target changed. Choose it again before capturing.".into())}
    if options.mode == CaptureMode::BrowserTab { return grab_tab(max_bytes,rgba); }
    if options.mode == CaptureMode::SelectedWindow { return grab_locked(max_bytes,rgba); }
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point).map_err(|e| e.to_string())?;
        let monitor = if options.mode==CaptureMode::FullScreen {
            if let Some(target)=crate::review_target::load().filter(|t|t.mode==CaptureMode::FullScreen && !t.display.is_empty()) {
                selected_display(&target.display).ok_or("Selected display is disconnected. Choose a review target.")?
            } else { return Err("Choose a screen before capturing".into()); }
        } else { MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST) };
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err("Could not inspect the display".into());
        }
        let mut metadata_point=point;
        if options.mode==CaptureMode::FullScreen && (point.x<info.rcMonitor.left || point.x>=info.rcMonitor.right || point.y<info.rcMonitor.top || point.y>=info.rcMonitor.bottom){
            metadata_point=POINT{x:(info.rcMonitor.left+info.rcMonitor.right)/2,y:(info.rcMonitor.top+info.rcMonitor.bottom)/2};
        }
        let hwnd = resolve_window(options, metadata_point);
        let r = if options.mode == CaptureMode::ActiveWindow {
            if hwnd.is_invalid() {
                return Err("Focus the window you want to review, then capture again".into());
            }
            active_bounds(hwnd)?
        } else {
            info.rcMonitor
        };
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        if w <= 0 || h <= 0 || w > 16384 || h > 16384 {
            return Err("Unsupported display dimensions".into());
        }
        if (w as usize).saturating_mul(h as usize).saturating_mul(4) > max_bytes {
            return Err("Review buffer capture exceeds its memory budget".into());
        }
        let dc = GetDC(None);
        if dc.is_invalid() {
            return Err("Could not capture desktop".into());
        }
        let mem = CreateCompatibleDC(Some(dc));
        let bitmap = CreateCompatibleBitmap(dc, w, h);
        let old = SelectObject(mem, bitmap.into());
        // The timestamp describes the pixel acquisition, before PNG encoding / UIA work.
        let at_ms = now();
        let copied = BitBlt(
            mem,
            0,
            0,
            w,
            h,
            Some(dc),
            r.left,
            r.top,
            SRCCOPY | CAPTUREBLT,
        );
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        SelectObject(mem, old);
        let rows = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut bi,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, dc);
        copied.map_err(|e|e.to_string())?;
        if rows == 0 {
            return Err("Could not read display pixels".into());
        }
        if rgba {
            for p in pixels.chunks_exact_mut(4) {
                p.swap(0, 2);
                p[3] = 255;
            }
        }
        let mut title = [0u16; 512];
        let count = GetWindowTextW(hwnd, &mut title);
        Ok(Screen {
            capture: Capture {
                id: format!("frame-{at_ms}"),
                at_ms,
                image: format!("frame-{at_ms}.png"),
                capture_mode: options.mode,
                origin: [r.left, r.top],
                size: [w as u32, h as u32],
                cursor: [point.x, point.y],
                window: String::from_utf16_lossy(&title[..count as usize]),
                ..Default::default()
            },
            pixels,
            hwnd,
        })
    }
}
fn signature(screen: &Screen) -> Probe {
    let [w, h] = screen.capture.size;
    let mut bounds = RECT::default();
    let bounded = screen.capture.capture_mode == CaptureMode::FullScreen
        && unsafe { GetWindowRect(screen.hwnd, &mut bounds).is_ok() };
    // A finer grid preserves small overlays; the policy compares overlapping regions.
    let mut colors = Vec::with_capacity(96 * 54);
    for gy in 0..54u32 {
        for gx in 0..96u32 {
            let center = [
                screen.capture.origin[0] + ((gx * 2 + 1) * w / 192) as i32,
                screen.capture.origin[1] + ((gy * 2 + 1) * h / 108) as i32,
            ];
            if bounded
                && (center[0] < bounds.left
                    || center[0] >= bounds.right
                    || center[1] < bounds.top
                    || center[1] >= bounds.bottom)
            {
                colors.push([0; 3]);
                continue;
            }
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
        window_id: screen.hwnd.0 as i64,
        colors,
        grid: [96, 54],
    }
}
fn retain(mut screen: Screen, folder: &Path) -> Result<Capture, String> {
    fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    screen.capture.accessibility_at_ms = Some(now());
    if screen.capture.capture_mode != CaptureMode::BrowserTab { unsafe {
        let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        screen.capture.accessibility_status = if screen.hwnd.is_invalid() {
            "No external window under review; screenshot only".into()
        } else {
            match inspect(screen.hwnd) {
                Ok(elements) => {
                    screen.capture.elements = elements;
                    let [x,y]=screen.capture.origin;let [w,h]=screen.capture.size;
                    screen.capture.elements.retain_mut(|e|{
                        e.rect[0]=e.rect[0].max(x as f32);e.rect[1]=e.rect[1].max(y as f32);
                        e.rect[2]=e.rect[2].min(x as f32+w as f32);e.rect[3]=e.rect[3].min(y as f32+h as f32);
                        e.rect[2]>e.rect[0]&&e.rect[3]>e.rect[1]
                    });
                    format!(
                        "{} accessible elements captured",
                        screen.capture.elements.len()
                    )
                }
                Err(e) => format!("Accessibility unavailable: {e}"),
            }
        };
        if initialized {
            CoUninitialize();
        }
    } }
    screen.capture.accessibility_completed_at_ms = Some(now());
    if !matches!(screen.capture.capture_mode,CaptureMode::SelectedWindow|CaptureMode::BrowserTab) { if let Some(pulse) = folder
        .ancestors()
        .find(|p| p.file_name().map(|n| n == ".pulse").unwrap_or(false))
    {
        if let Ok(bytes) = fs::read(pulse.join("review-browser.json")) {
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                let name = value["title"].as_str().unwrap_or("");
                if now().saturating_sub(value["at_ms"].as_u64().unwrap_or(0)) < 10_000
                    && !name.is_empty()
                    && screen.capture.window.contains(name)
                    && value["active"].as_bool() == Some(true)
                {
                    screen.capture.browser = Some(value);
                }
            }
        }
    }
    }
    // Fixed filtering avoids expensive adaptive PNG analysis on the interaction path.
    use image::ImageEncoder;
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
pub fn capture(folder: &Path, options: CaptureOptions) -> Result<Capture, String> {
    retain(grab(options)?, folder)
}
/// Local speculative pixels only. No UIA traversal, PNG encoding, or remote call.
pub fn buffer_pixels(
    folder: &Path,
    options: CaptureOptions,
) -> Result<(Capture, Vec<u8>, Probe, Option<Hint>), String> {
    profiling::scope!("pulse.buffer.acquire");
    // Keep GDI's native BGRX layout until a frame is selected. Color-distance
    // comparisons are channel-order invariant; discarded probes need no conversion.
    let screen = grab_limited(options, 96 * 1024 * 1024, false)?;
    if screen.hwnd.is_invalid() && options.mode!=CaptureMode::BrowserTab {
        return Err("No external review window".into());
    }
    let probe = signature(&screen);
    let hint = browser_signal(folder, &screen);
    let mut capture = screen.capture;
    capture.id = format!("buffer-{}", capture.id);
    capture.image = format!("{}.png", capture.id);
    capture.buffered = true;
    capture.observed_until_ms = Some(capture.at_ms);
    capture.accessibility_status = "Temporary visual buffer; no accessibility tree scan".into();
    // Only a contemporaneous active-tab snapshot; never inspect the current DOM at retrieval time.
    if !matches!(capture.capture_mode,CaptureMode::SelectedWindow|CaptureMode::BrowserTab) { if let Some(root) = folder
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == ".pulse"))
    {
        if let Ok(bytes) = fs::read(root.join("review-browser.json")) {
            if bytes.len() <= 512 * 1024 {
                if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    let at = v["at_ms"].as_u64().unwrap_or(0);
                    let title = v["title"].as_str().unwrap_or("");
                    if at <= capture.at_ms
                        && capture.at_ms - at <= 1500
                        && !title.is_empty()
                        && capture.window.contains(title)
                        && v["active"].as_bool() == Some(true)
                    {
                        capture.browser = Some(v);
                    }
                }
            }
        }
    }
    }
    Ok((capture, screen.pixels, probe, hint))
}
pub fn background_priority() {
    unsafe {
        use windows::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
        };
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}
pub fn hold_capture(folder: &Path, options: CaptureOptions) -> Result<serde_json::Value, String> {
    let screen = grab(options)?;
    let probe = signature(&screen);
    Ok(serde_json::json!({"capture":retain(screen,folder)?,"probe":probe}))
}
pub fn sample(
    folder: &Path,
    mut policy: Policy,
    trigger: &str,
    options: CaptureOptions,
    until_ms: u64,
    hint: Option<Hint>,
) -> Result<serde_json::Value, String> {
    if now() >= until_ms || !matches!(trigger, "speech_start" | "resume" | "during" | "speech_end")
    {
        // A silent/idle probe must not even acquire desktop pixels.
        return Ok(serde_json::json!({"policy":policy,"capture":null,"reason":null}));
    }
    let screen = grab(options)?;
    if screen.hwnd.is_invalid() && options.mode!=CaptureMode::BrowserTab {
        return Ok(serde_json::json!({"policy":policy,"capture":null,"reason":null}));
    }
    let probe = signature(&screen);
    // The lease is rechecked in this process before any pixels are persisted.
    let probed_at_ms = probe.at_ms;
    if probe.at_ms >= until_ms {
        return Ok(serde_json::json!({"policy":policy,"capture":null,"reason":null}));
    }
    let browser_hint = browser_signal(folder, &screen);
    let hint = hint
        .filter(|h| h.window_id == 0 || h.window_id == probe.window_id)
        .or(browser_hint);
    let change = policy
        .baseline
        .as_ref()
        .map(|b| crate::sampling::changes(b, &probe));
    let reason = policy
        .consider_with_hint(&probe, trigger, hint.as_ref())
        .map(str::to_owned);
    let capture = if reason.is_some() {
        let capture = retain(screen, folder)?;
        policy.retained(probe, capture.id.clone());
        Some(capture)
    } else {
        None
    };
    Ok(
        serde_json::json!({"policy":policy,"capture":capture,"reason":reason,
        "diagnostic":{"at_ms":probed_at_ms,"hint":hint,"changed_cells":change.as_ref().map(|c|c.changed_cells),
        "fraction":change.as_ref().map(|c|c.fraction),"regional":change.as_ref().map(|c|c.regional)}}),
    )
}
fn browser_signal(folder: &Path, screen: &Screen) -> Option<Hint> {
    if screen.capture.capture_mode==CaptureMode::SelectedWindow{return None}
    if screen.capture.capture_mode==CaptureMode::BrowserTab{
        let v=screen.capture.browser.as_ref()?;let at=v["signal"]["at_ms"].as_u64()?;
        if screen.capture.at_ms.saturating_sub(at)>1500{return None}
        return Some(Hint{at_ms:at,window_id:0,kind:if v["signal"]["kind"]=="overlay"{"dom_overlay"}else{"dom_change"}.into(),rect:None})
    }
    let pulse = folder
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == ".pulse"))?;
    let v: serde_json::Value =
        serde_json::from_slice(&fs::read(pulse.join("review-browser.json")).ok()?).ok()?;
    let at = v["signal"]["at_ms"].as_u64()?;
    let title = v["title"].as_str()?;
    if v["active"].as_bool() != Some(true)
        || title.is_empty()
        || !screen.capture.window.contains(title)
        || screen.capture.at_ms.saturating_sub(at) > 1500
    {
        return None;
    }
    let kind = v["signal"]["kind"].as_str()?;
    Some(Hint {
        at_ms: at,
        window_id: screen.hwnd.0 as i64,
        kind: if kind == "overlay" {
            "dom_overlay"
        } else {
            "dom_change"
        }
        .into(),
        rect: None,
    })
}

pub fn exclude_review_windows(active: bool) {
    profiling::scope!("pulse.capture_affinity");
    unsafe extern "system" fn exclude(hwnd: HWND, active: LPARAM) -> windows::core::BOOL {
        profiling::scope!("pulse.affinity.window");
        let mut pid = 0;
        {
            profiling::scope!("pulse.affinity.window_pid");
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        if pid == std::process::id() {
            let mut title = [0u16; 128];
            let len = {
                profiling::scope!("pulse.affinity.window_title");
                GetWindowTextW(hwnd, &mut title)
            };
            let name = String::from_utf16_lossy(&title[..len as usize]);
            if name == "Pulse Review — POC"
                || name == "Pulse — Review settings"
                || name == "Pulse — agent notes"
                || name == "Pulse — frozen review surface"
                || name == "Pulse — screenshot viewer"
                || name == "Pulse — hold to draw"
            {
                let desired = if active.0 != 0 {
                    WDA_EXCLUDEFROMCAPTURE
                } else {
                    WDA_NONE
                };
                // Changing affinity involves the desktop compositor. Reapplying
                // it at every paint can stall both rendering and the cursor.
                let mut current = 0;
                let already_set = {
                    profiling::scope!("pulse.get_capture_affinity");
                    GetWindowDisplayAffinity(hwnd, &mut current).is_ok() && current == desired.0
                };
                if already_set {
                    return windows::core::BOOL(1);
                }
                profiling::scope!("pulse.set_capture_affinity");
                let _ = SetWindowDisplayAffinity(hwnd, desired);
            }
        }
        windows::core::BOOL(1)
    }
    unsafe {
        // GetWindowTextW sends WM_GETTEXT for our own process's windows.
        // Enumerating the whole process also reaches accessibility/IME helper
        // windows on other threads; those can block ~100ms per title lookup.
        // All eframe viewports belong to this UI thread, so inspect only them.
        let _ = EnumThreadWindows(
            windows::Win32::System::Threading::GetCurrentThreadId(),
            Some(exclude),
            LPARAM(active as isize),
        );
    }
}

/// Only the visible instrument/panel intercepts input; the rest of its transparent
/// Win32 window belongs to the app underneath it. Windows owns a successful region.
pub fn dock_region(rects: &[eframe::egui::Rect]) {
    use std::cell::RefCell;
    thread_local! {static PREVIOUS:RefCell<(isize,Vec<[i32;4]>)>=const{RefCell::new((0,Vec::new()))};}
    unsafe {
        let Ok(hwnd) = FindWindowW(None, windows::core::w!("Pulse — agent notes")) else {
            return;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid != std::process::id() {
            return;
        }
        let scale = windows::Win32::UI::HiDpi::GetDpiForWindow(hwnd).max(96) as f32 / 96.;
        let bounds: Vec<_> = rects
            .iter()
            .map(|r| {
                [
                    (r.left() * scale).floor() as i32,
                    (r.top() * scale).floor() as i32,
                    (r.right() * scale).ceil() as i32,
                    (r.bottom() * scale).ceil() as i32,
                ]
            })
            .collect();
        if PREVIOUS.with(|old| *old.borrow() == (hwnd.0 as isize, bounds.clone())) {
            return;
        }
        let region = CreateRectRgn(0, 0, 0, 0);
        if region.is_invalid() {
            return;
        }
        for [l, t, r, b] in &bounds {
            let part = CreateRoundRectRgn(*l, *t, *r, *b, 8, 8);
            CombineRgn(Some(region), Some(region), Some(part), RGN_OR);
            let _ = DeleteObject(part.into());
        }
        if SetWindowRgn(hwnd, Some(region), false) == 0 {
            let _ = DeleteObject(region.into());
        } else {
            PREVIOUS.with(|old| *old.borrow_mut() = (hwnd.0 as isize, bounds));
        }
    }
}

unsafe fn inspect(hwnd: HWND) -> Result<Vec<Element>, String> {
    let automation: IUIAutomation =
        CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map_err(|e| e.to_string())?;
    let root = automation
        .ElementFromHandle(hwnd)
        .map_err(|e| e.to_string())?;
    let walker = automation.ControlViewWalker().map_err(|e| e.to_string())?;
    let mut pending = vec![(root, 0, None)];
    // Browser chrome can exhaust the bounded traversal before reaching page
    // content. Inspect the document first, while keeping root/sibling popups too.
    if let Ok(condition) = automation.CreatePropertyCondition(
        UIA_ControlTypePropertyId,
        &windows::Win32::System::Variant::VARIANT::from(UIA_DocumentControlTypeId.0),
    ) {
        if let Ok(document) = pending[0].0.FindFirst(TreeScope_Descendants, &condition) {
            pending.push((document, 0, None));
        }
    }
    let mut result = vec![];
    while let Some((el, depth, parent_index)) = pending.pop() {
        let mut ancestor = parent_index;
        if result.len() >= 160 {
            break;
        }
        if el.CurrentIsPassword().map(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        if let Ok(bounds) = el.CurrentBoundingRectangle() {
            if bounds.right > bounds.left
                && bounds.bottom > bounds.top
                && !el
                    .CurrentIsOffscreen()
                    .map(|v| v.as_bool())
                    .unwrap_or(false)
            {
                result.push(Element {
                    parent_index,
                    name: el
                        .CurrentName()
                        .map(|v| v.to_string())
                        .unwrap_or_default()
                        .chars()
                        .take(250)
                        .collect(),
                    role: el
                        .CurrentLocalizedControlType()
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    automation_id: el
                        .CurrentAutomationId()
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    rect: [
                        bounds.left as f32,
                        bounds.top as f32,
                        bounds.right as f32,
                        bounds.bottom as f32,
                    ],
                });
                ancestor = Some(result.len() - 1);
            }
        }
        if depth < 8 {
            if let Ok(first) = walker.GetFirstChildElement(&el) {
                let mut child = Some(first);
                let mut siblings = vec![];
                while let Some(c) = child.take() {
                    if siblings.len() >= 40 {
                        break;
                    }
                    child = walker.GetNextSiblingElement(&c).ok();
                    siblings.push((c, depth + 1, ancestor));
                }
                pending.extend(siblings.into_iter().rev());
            }
        }
    }
    Ok(result)
}

pub fn capture_hotkey(send: std::sync::mpsc::Sender<crate::Message>, ctx: eframe::egui::Context) {
    std::thread::spawn(move || unsafe {
        if RegisterHotKey(
            None,
            1,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        )
        .is_err()
        {
            let _ = send.send(crate::Message::Status(
                "Capture shortcut unavailable; use the Capture button".into(),
            ));
        }
        let draw_ok = RegisterHotKey(None, 2, MOD_NOREPEAT, VK_F8.0 as u32).is_ok();
        if !draw_ok {
            let _ = send.send(crate::Message::Status(
                "F8 is already in use; the screenshot editor shortcut is still available".into(),
            ));
        }
        let mut held = false;
        loop {
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT {
                    return;
                }
                if message.message == WM_HOTKEY {
                    let event = if message.wParam.0 == 2 {
                        held = true;
                        crate::Message::HoldStart
                    } else {
                        crate::Message::Hotkey
                    };
                    if send.send(event).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            }
            if held && GetAsyncKeyState(VK_F8.0 as i32) >= 0 {
                held = false;
                if send.send(crate::Message::HoldEnd).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    });
}
pub fn display_scale(origin: [i32; 2]) -> f32 {
    profiling::scope!("pulse.display_scale");
    unsafe {
        let monitor = MonitorFromPoint(
            POINT {
                x: origin[0] + 1,
                y: origin[1] + 1,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let (mut x, mut y) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(
            monitor,
            windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI,
            &mut x,
            &mut y,
        );
        x.max(96) as f32 / 96.
    }
}

pub fn no_console(command: &mut std::process::Command) {
    command.env("PULSE_GUIDED_REVIEW",if cfg!(feature="guided-review"){"1"}else{"0"});
    use std::os::windows::process::CommandExt;
    command.creation_flags(0x08000000);
}

pub fn reduce_motion() -> bool {
    unsafe {
        let mut enabled = windows::core::BOOL(1);
        let result = SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&mut enabled as *mut windows::core::BOOL).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        );
        result.is_ok() && !enabled.as_bool()
    }
}
/// Global coordinates avoid feedback from the moving companion viewport.
pub fn cursor_in_points(pixels_per_point: f32) -> Option<eframe::egui::Pos2> {
    let mut point = POINT::default();
    unsafe {
        GetCursorPos(&mut point).ok()?;
    }
    let scale = pixels_per_point.max(0.1);
    Some(eframe::egui::Pos2::new(
        point.x as f32 / scale,
        point.y as f32 / scale,
    ))
}

pub fn desktop_work_area() -> [f32; 4] {
    profiling::scope!("pulse.work_area");
    unsafe {
        let mut area = RECT::default();
        if SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut area as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_err()
        {
            return [0., 0., 1280., 720.];
        }
        let scale = windows::Win32::UI::HiDpi::GetDpiForSystem().max(96) as f32 / 96.;
        [
            area.left as f32 / scale,
            area.top as f32 / scale,
            area.right as f32 / scale,
            area.bottom as f32 / scale,
        ]
    }
}

// A system popup can extend beyond the compact window's click-through region.
pub fn dock_menu(_mode: CaptureMode, automatic_capture: bool) -> i32 {
    unsafe {
        let Ok(hwnd) = FindWindowW(None, windows::core::w!("Pulse — agent notes")) else {
            return 0;
        };
        let Ok(menu) = CreatePopupMenu() else {
            return 0;
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            1,
            windows::core::w!("Capture screenshot   Ctrl+Shift+Space"),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            2,
            windows::core::w!("Open session workspace"),
        );
        let _ = AppendMenuW(menu, MF_STRING, 3, windows::core::w!("End review"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, windows::core::PCWSTR::null());
        let _ = AppendMenuW(menu,MF_STRING,13,windows::core::w!("Review target and AI connection…"));
        let _ = AppendMenuW(
            menu,
            MF_STRING
                | if automatic_capture {
                    MF_CHECKED
                } else {
                    MF_UNCHECKED
                },
            12,
            windows::core::w!("Remember relevant views while speaking"),
        );
        let _ = review_target(std::process::id());
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(hwnd);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        )
        .0;
        let _ = DestroyMenu(menu);
        choice
    }
}

#[cfg(test)]
mod capture_region_tests {
    use super::*;
    #[test]
    fn active_region_clips_offscreen_edges_and_keeps_negative_desktop_coordinates() {
        let desktop = RECT {
            left: -1920,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let r = clipped_rect(
            RECT {
                left: -2200,
                top: 50,
                right: -500,
                bottom: 800,
            },
            desktop,
        )
        .unwrap();
        assert_eq!([r.left, r.top, r.right, r.bottom], [-1920, 50, -500, 800]);
        assert!(clipped_rect(
            RECT {
                left: 3000,
                top: 0,
                right: 4000,
                bottom: 500
            },
            desktop
        )
        .is_none());
    }
}

pub fn release_capture() { crate::window_capture::release(); }

pub fn draw_key_label()->&'static str { "F8" }
