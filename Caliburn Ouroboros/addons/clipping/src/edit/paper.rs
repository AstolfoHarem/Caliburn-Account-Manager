//! Puts texts onto the pictures of a video. They come as finished pictures, so that they look exactly like they did in the app.
use crate::card::Card;
use windows::Win32::{Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*}, System::LibraryLoader::*};
use windows::core::*;

/// A text as a picture, where it is, and from when until when it is shown. Blue, green, red and how solid it is, already multiplied.
#[derive(Clone)]
pub struct Text { pub at: (i32, i32), pub size: (u32, u32), pub from: i64, pub until: i64, pub dots: Vec<u8> }
impl Text { pub fn shown(&self, time: i64) -> bool { self.from <= time && time < self.until } }

/// A video has one picture for the light and one of half the size for the colors, so each text is drawn twice.
const PROGRAM: &str = "
cbuffer Where : register(b0) { float4 place; float4 colors; };
Texture2D text : register(t0);
SamplerState smooth : register(s0);
void corner(uint i : SV_VertexID, out float4 spot : SV_Position, out float2 on : TEXCOORD0) { on = float2(i & 1, i >> 1); spot = float4(lerp(place.x, place.z, on.x), lerp(place.y, place.w, on.y), 0, 1); }
float4 dot_(float4 spot : SV_Position, float2 on : TEXCOORD0) : SV_Target {
    float4 c = text.Sample(smooth, on);
    float light = dot(c.rgb, float3(0.18259, 0.61423, 0.06201)) + c.a * 16.0 / 255.0;
    float blue = dot(c.rgb, float3(-0.10064, -0.33857, 0.43922)) + c.a * 128.0 / 255.0;
    float red = dot(c.rgb, float3(0.43922, -0.39894, -0.04027)) + c.a * 128.0 / 255.0;
    return colors.x > 0.5 ? float4(blue, red, 0, c.a) : float4(light, 0, 0, c.a);
}";

struct Sheet { text: Text, view: ID3D11ShaderResourceView }
pub struct Paper { device: ID3D11Device, context: ID3D11DeviceContext, size: (u32, u32), sheets: Vec<Sheet>, corner: ID3D11VertexShader, dot: ID3D11PixelShader, smooth: ID3D11SamplerState, over: ID3D11BlendState, place: ID3D11Buffer, flat: ID3D11RasterizerState }

/// Windows has the part that understands such a program. It is only loaded when there is a text.
fn build(name: PCSTR, kind: PCSTR) -> Result<ID3DBlob> {
    type Compile = unsafe extern "system" fn(*const core::ffi::c_void, usize, PCSTR, *const core::ffi::c_void, *mut core::ffi::c_void, PCSTR, PCSTR, u32, u32, *mut *mut core::ffi::c_void, *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe {
        let library = LoadLibraryExW(w!("d3dcompiler_47.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let compile = std::mem::transmute::<unsafe extern "system" fn() -> isize, Compile>(GetProcAddress(library, s!("D3DCompile")).ok_or_else(Error::from_thread)?);
        let (mut done, mut problem) = (std::ptr::null_mut(), std::ptr::null_mut());
        let result = compile(PROGRAM.as_ptr() as _, PROGRAM.len(), PCSTR::null(), std::ptr::null(), std::ptr::null_mut(), name, kind, 0, 0, &mut done, &mut problem);
        if !problem.is_null() { let problem = ID3DBlob::from_raw(problem); if result.is_err() { let text = std::slice::from_raw_parts(problem.GetBufferPointer() as *const u8, problem.GetBufferSize()); return Err(Error::new(result, String::from_utf8_lossy(text))) } }
        result.ok()?;
        Ok(ID3DBlob::from_raw(done))
    }
}

impl Paper {
    pub fn new(card: &Card, size: (u32, u32), texts: &[Text]) -> Result<Paper> {
        unsafe {
            let device = card.device.clone();
            let code = |blob: &ID3DBlob| std::slice::from_raw_parts(blob.GetBufferPointer() as *const u8, blob.GetBufferSize());
            let (corner, dot) = (build(s!("corner"), s!("vs_4_0"))?, build(s!("dot_"), s!("ps_4_0"))?);
            let (mut first, mut second, mut smooth, mut over, mut place, mut flat) = (None, None, None, None, None, None);
            device.CreateVertexShader(code(&corner), None, Some(&mut first))?;
            device.CreatePixelShader(code(&dot), None, Some(&mut second))?;
            device.CreateSamplerState(&D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: D3D11_TEXTURE_ADDRESS_CLAMP, AddressV: D3D11_TEXTURE_ADDRESS_CLAMP, AddressW: D3D11_TEXTURE_ADDRESS_CLAMP, MaxLOD: f32::MAX, ComparisonFunc: D3D11_COMPARISON_NEVER, MaxAnisotropy: 1, ..Default::default() }, Some(&mut smooth))?;
            let mut about = D3D11_BLEND_DESC::default();
            about.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC { BlendEnable: true.into(), SrcBlend: D3D11_BLEND_ONE, DestBlend: D3D11_BLEND_INV_SRC_ALPHA, BlendOp: D3D11_BLEND_OP_ADD, SrcBlendAlpha: D3D11_BLEND_ONE, DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA, BlendOpAlpha: D3D11_BLEND_OP_ADD, RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8 };
            device.CreateBlendState(&about, Some(&mut over))?;
            device.CreateBuffer(&D3D11_BUFFER_DESC { ByteWidth: 32, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() }, None, Some(&mut place))?;
            device.CreateRasterizerState(&D3D11_RASTERIZER_DESC { FillMode: D3D11_FILL_SOLID, CullMode: D3D11_CULL_NONE, DepthClipEnable: true.into(), ..Default::default() }, Some(&mut flat))?;
            let sheets = texts.iter().map(|text| {
                let about = D3D11_TEXTURE2D_DESC { Width: text.size.0, Height: text.size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, Usage: D3D11_USAGE_IMMUTABLE, BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32, ..Default::default() };
                let (mut picture, mut view) = (None, None);
                device.CreateTexture2D(&about, Some(&D3D11_SUBRESOURCE_DATA { pSysMem: text.dots.as_ptr() as _, SysMemPitch: text.size.0 * 4, SysMemSlicePitch: 0 }), Some(&mut picture))?;
                device.CreateShaderResourceView(&picture.ok_or(E_FAIL_)?, None, Some(&mut view))?;
                Ok(Sheet { text: Text { dots: vec![], ..text.clone() }, view: view.ok_or(E_FAIL_)? })
            }).collect::<Result<Vec<Sheet>>>()?;
            Ok(Paper { context: card.context.clone(), device, size, sheets, corner: first.ok_or(E_FAIL_)?, dot: second.ok_or(E_FAIL_)?, smooth: smooth.ok_or(E_FAIL_)?, over: over.ok_or(E_FAIL_)?, place: place.ok_or(E_FAIL_)?, flat: flat.ok_or(E_FAIL_)? })
        }
    }
    /// Draws every text of this moment.
    pub fn draw(&self, time: i64, target: &ID3D11Texture2D) -> Result<()> {
        if !self.sheets.iter().any(|sheet| sheet.text.shown(time)) { return Ok(()) }
        unsafe {
            let c = &self.context;
            for colors in [false, true] {
                let mut view = None;
                self.device.CreateRenderTargetView(target, Some(&D3D11_RENDER_TARGET_VIEW_DESC { Format: if colors { DXGI_FORMAT_R8G8_UNORM } else { DXGI_FORMAT_R8_UNORM }, ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D, ..Default::default() }), Some(&mut view))?;
                let by = if colors { 0.5 } else { 1.0 };
                c.OMSetRenderTargets(Some(&[view]), None);
                c.OMSetBlendState(&self.over, None, u32::MAX);
                c.RSSetState(&self.flat);
                c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: self.size.0 as f32 * by, Height: self.size.1 as f32 * by, MinDepth: 0.0, MaxDepth: 1.0 }]));
                c.IASetInputLayout(None);
                c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
                c.VSSetShader(&self.corner, None);
                c.PSSetShader(&self.dot, None);
                c.VSSetConstantBuffers(0, Some(&[Some(self.place.clone())]));
                c.PSSetConstantBuffers(0, Some(&[Some(self.place.clone())]));
                c.PSSetSamplers(0, Some(&[Some(self.smooth.clone())]));
                for Sheet { text, view } in self.sheets.iter().filter(|sheet| sheet.text.shown(time)) {
                    let spot = |x: f64, y: f64| [(x / self.size.0 as f64 * 2.0 - 1.0) as f32, (1.0 - y / self.size.1 as f64 * 2.0) as f32];
                    let (a, b) = (spot(text.at.0 as f64, text.at.1 as f64), spot((text.at.0 + text.size.0 as i32) as f64, (text.at.1 + text.size.1 as i32) as f64));
                    let about = [a[0], a[1], b[0], b[1], colors as u8 as f32, 0.0, 0.0, 0.0];
                    c.UpdateSubresource(&self.place, 0, None, about.as_ptr() as _, 0, 0);
                    c.PSSetShaderResources(0, Some(&[Some(view.clone())]));
                    c.Draw(4, 0)
                }
                c.PSSetShaderResources(0, Some(&[None]));
                c.OMSetRenderTargets(None, None)
            }
            Ok(())
        }
    }
}
const E_FAIL_: HRESULT = windows::Win32::Foundation::E_FAIL;
