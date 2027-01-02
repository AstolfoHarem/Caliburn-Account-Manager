//! The graphics chip that makes the videos.
use crate::encoder;
use windows::Win32::{Foundation::*, Graphics::{Direct3D::*, Direct3D11::*, Dxgi::*}, Media::MediaFoundation::*};
use windows::core::*;

/// The app sets this when the recorder said that it needs the other chip.
const SWITCH: &str = "SHIM_MCCOMPAT";
const NVIDIA: u32 = 0x10DE;
const AMD: u32 = 0x1002;

pub struct Card {
    pub name: String, pub luid: LUID,
    /// In a hurry the encoders of AMD take only one picture at a time. When one takes longer than the next needs to come, every second one would be lost. Otherwise they take a few.
    pub queues: bool,
    pub device: ID3D11Device, pub context: ID3D11DeviceContext, pub manager: IMFDXGIDeviceManager,
}
pub enum Missing { OtherChip, Any(String) }

impl Card {
    fn open(adapter: &IDXGIAdapter1, about: &DXGI_ADAPTER_DESC1) -> Result<Card> {
        unsafe {
            let (mut device, mut context) = (None, None);
            D3D11CreateDevice(adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            let (device, context): (ID3D11Device, ID3D11DeviceContext) = (device.ok_or(E_FAIL)?, context.ok_or(E_FAIL)?);
            _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let (mut token, mut manager) = (0, None);
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let manager = manager.ok_or(E_FAIL)?;
            manager.ResetDevice(&device, token)?;
            Ok(Card { name: String::from_utf16_lossy(&about.Description).trim_end_matches('\0').trim().into(), luid: about.AdapterLuid, queues: about.VendorId == AMD, device, context, manager })
        }
    }
    /// Nothing is recorded anymore, so the graphics memory goes back to the games.
    pub fn rest(&self) { unsafe { self.context.ClearState(); self.context.Flush(); if let Ok(device) = self.device.cast::<IDXGIDevice3>() { device.Trim() } } }
    /// The same chip once more, for work that must not hold up the recording.
    pub fn again(luid: LUID) -> Result<Card> {
        let (adapter, about) = all().into_iter().find(|(_, about)| (about.AdapterLuid.LowPart, about.AdapterLuid.HighPart) == (luid.LowPart, luid.HighPart)).ok_or(E_FAIL)?;
        Card::open(&adapter, &about)
    }
}

/// The ones that need the least power first. That is the chip that doesn't draw the game, in PCs that have two.
fn all() -> Vec<(IDXGIAdapter1, DXGI_ADAPTER_DESC1)> {
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return vec![] };
        let list: Vec<IDXGIAdapter1> = match factory.cast::<IDXGIFactory6>() {
            Ok(factory) => (0..).map_while(|i| factory.EnumAdapterByGpuPreference(i, DXGI_GPU_PREFERENCE_MINIMUM_POWER).ok()).collect(),
            Err(_) => (0..).map_while(|i| factory.EnumAdapters1(i).ok()).collect(),
        };
        list.into_iter().filter_map(|adapter| { let about = adapter.GetDesc1().ok()?; (about.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0).then_some((adapter, about)) }).collect()
    }
}

/// The first chip that really makes a video.
pub fn pick() -> std::result::Result<Card, Missing> {
    let mut list = all();
    let switched = std::env::var_os(SWITCH).is_some();
    if switched { list.sort_by_key(|(_, about)| about.VendorId != NVIDIA) }
    let mut why = String::from("No graphics chip");
    for (adapter, about) in &list {
        match Card::open(adapter, about).and_then(|card| encoder::Encoder::new(&card, 1280, 720, 30, 4000).map(|_| card)) { Ok(card) => return Ok(card), Err(error) => why = error.message() }
    }
    // Laptops only let programs use this one that asked for it before they started.
    if !switched && list.iter().any(|(_, about)| about.VendorId == NVIDIA) { return Err(Missing::OtherChip) }
    Err(Missing::Any(why))
}
