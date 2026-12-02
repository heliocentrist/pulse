//! Windows Graphics Capture: obtain pixels from the chosen HWND, never the desktop.
use std::{
    cell::RefCell,
    time::{Duration, Instant},
};
use windows::{
    core::{factory, Interface},
    Graphics::{
        Capture::*,
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
    },
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::{Common::DXGI_SAMPLE_DESC, IDXGIDevice},
        },
        System::{
            Com::*,
            WinRT::{
                Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
                Graphics::Capture::IGraphicsCaptureItemInterop,
            },
        },
    },
};
struct Apartment(bool);
impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}
struct Source {
    hwnd: i64,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    last_pixels: RefCell<Option<(u32,u32,Vec<u8>)>>,
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}
thread_local! {
    // Keep COM alive across source resets. Closing one WGC session must not tear
    // down the worker's apartment while WinRT still has thread-local state.
    static APARTMENT:Apartment=Apartment(unsafe{CoInitializeEx(None,COINIT_MULTITHREADED).is_ok()});
    static SOURCE:RefCell<Option<Source>>=const{RefCell::new(None)};
}
pub fn release() {
    SOURCE.with(|s| *s.borrow_mut() = None);
}
impl Source {
    fn new(hwnd: HWND) -> windows::core::Result<Self> {
        unsafe {
            // Capture workers own their COM apartment; already-initialized MTA is fine.
            let interop: IGraphicsCaptureItemInterop =
                factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = interop.CreateForWindow(hwnd)?;
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device = device.unwrap();
            let dxgi: IDXGIDevice = device.cast()?;
            let direct: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
                &direct,
                DirectXPixelFormat::B8G8R8A8UIntNormalized,
                2,
                item.Size()?,
            )?;
            let session = pool.CreateCaptureSession(&item)?;
            session.SetIsCursorCaptureEnabled(false)?;
            session.StartCapture()?;
            Ok(Self {
                hwnd: hwnd.0 as i64,
                device,
                context: context.unwrap(),
                pool,
                session,
                last_pixels: RefCell::new(None),
            })
        }
    }
    fn pixels(&self, max: usize) -> Result<(u32, u32, Vec<u8>), String> {
        unsafe {
            // Drain to the newest available frame; wait only when the pool is empty.
            let start = Instant::now();
            let mut frame = None;
            while let Ok(next) = self.pool.TryGetNextFrame() {
                if let Some(old) = frame.replace(next) {
                    let _ = old.Close();
                }
            }
            // WGC is change-driven: an unchanged window can legitimately have no
            // queued frame. Reuse its last pixels; never read another surface.
            if frame.is_none(){
                if let Some((w,h,pixels))=self.last_pixels.borrow().as_ref().filter(|(_,_,p)|p.len()<=max){
                    return Ok((*w,*h,pixels.clone()));
                }
            }
            while frame.is_none() && start.elapsed() < Duration::from_millis(650) {
                frame = self.pool.TryGetNextFrame().ok();
                if frame.is_none() {
                    std::thread::sleep(Duration::from_millis(8));
                }
            }
            let frame = frame
                .ok_or("Selected window did not produce a frame. No desktop fallback was used.")?;
            let size = frame.ContentSize().map_err(|e| e.to_string())?;
            let (w, h) = (size.Width.max(0) as u32, size.Height.max(0) as u32);
            if w == 0 || h == 0 || w > 16384 || h > 16384 || (w as usize) * (h as usize) * 4 > max {
                let _ = frame.Close();
                return Err("Selected window exceeds capture memory budget".into());
            }
            let access: IDirect3DDxgiInterfaceAccess = frame
                .Surface()
                .map_err(|e| e.to_string())?
                .cast()
                .map_err(|e| e.to_string())?;
            let texture: ID3D11Texture2D = access.GetInterface().map_err(|e| e.to_string())?;
            let mut desc = D3D11_TEXTURE2D_DESC::default();
            texture.GetDesc(&mut desc);
            desc.Usage = D3D11_USAGE_STAGING;
            desc.BindFlags = 0;
            desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
            desc.MiscFlags = 0;
            desc.SampleDesc = DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            };
            if w > desc.Width || h > desc.Height {
                let _ = frame.Close();
                return Err("Window is resizing; try the screenshot again".into());
            }
            let mut staging = None;
            self.device
                .CreateTexture2D(&desc, None, Some(&mut staging))
                .map_err(|e| e.to_string())?;
            let staging = staging.unwrap();
            self.context.CopyResource(&staging, &texture);
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context
                .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .map_err(|e| e.to_string())?;
            let mut bytes = vec![0; w as usize * h as usize * 4];
            for y in 0..h as usize {
                let row = std::slice::from_raw_parts(
                    (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                    w as usize * 4,
                );
                bytes[y * w as usize * 4..(y + 1) * w as usize * 4].copy_from_slice(row);
            }
            self.context.Unmap(&staging, 0);
            let _ = frame.Close();
            self.last_pixels.replace(Some((w,h,bytes.clone())));
            Ok((w, h, bytes))
        }
    }
}
pub fn pixels(hwnd: HWND, max: usize) -> Result<(u32, u32, Vec<u8>), String> {
    APARTMENT.with(|_|SOURCE.with(|slot| {
        let mut source = slot.borrow_mut();
        if source.as_ref().is_none_or(|s| s.hwnd != hwnd.0 as i64) {
            *source = Some(Source::new(hwnd).map_err(|_| {
                "Windows cannot capture the selected window. No desktop fallback was used."
            })?);
        }
        let result = source.as_ref().unwrap().pixels(max);
        if result.is_err() {
            *source = None;
        }
        result
    }))
}
