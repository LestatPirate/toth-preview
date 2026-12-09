// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! As imagens de uma gravação de vídeo no Windows (Windows.Graphics.Capture): uma área de um ecrã ou uma janela
//! (mesmo tapada ou movida), sem o cursor do rato. As janelas do próprio Toth não entram (estão protegidas contra captura).
//! No Windows 10 o sistema desenha uma moldura amarela à volta do que se grava; no Windows 11 pede-se que não.
//!
//! Tudo aqui tem de ser criado e usado na mesma linha de execução.

use windows::Foundation::Metadata::ApiInformation;
use windows::Graphics::Capture::{Direct3D11CaptureFrame, Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{HMODULE, HWND, POINT};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BOX, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC, D3D11_USAGE_STAGING, D3D11CreateDevice,
    ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D,
};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::core::{HSTRING, Interface, factory};

/// O que se grava. Os identificadores são números simples para poderem passar entre linhas de execução.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// Uma área do ecrã que contém o ponto `(screen_x, screen_y)` do ambiente de trabalho; `x`, `y`, `width` e
    /// `height` em píxeis desse ecrã.
    Region { screen_x: i32, screen_y: i32, x: u32, y: u32, width: u32, height: u32 },
    /// Uma janela (o seu `HWND`).
    Window { hwnd: isize },
}

fn fail(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("Não foi possível gravar o ecrã: {what} ({e})")
}

pub struct ScreenSource {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    winrt_device: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    pool_size: SizeInt32,
    /// A área dentro da imagem capturada (`None`: a imagem toda, para uma janela).
    crop: Option<(u32, u32, u32, u32)>,
    staging: Option<(ID3D11Texture2D, u32, u32)>,
    out: (u32, u32),
    frame: Vec<u8>,
    has_frame: bool,
}

fn create_device(kind: D3D_DRIVER_TYPE) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    unsafe { D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))? };
    Ok((device.unwrap(), context.unwrap()))
}

impl ScreenSource {
    /// Começa a capturar. Devolve também o tamanho natural do que se grava, em píxeis; antes de pedir imagens é
    /// preciso dizer o tamanho do vídeo com `set_output`.
    pub fn start(target: Target) -> Result<(Self, (u32, u32)), String> {
        if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            return Err("Esta versão do Windows não permite gravar o ecrã (é preciso o Windows 10 de maio de 2019 ou mais recente).".into());
        }
        let (device, context) = create_device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| create_device(D3D_DRIVER_TYPE_WARP)).map_err(fail("placa gráfica"))?;
        let winrt_device: IDirect3DDevice = unsafe { CreateDirect3D11DeviceFromDXGIDevice(&device.cast::<IDXGIDevice>().map_err(fail("placa gráfica"))?) }
            .and_then(|d| d.cast())
            .map_err(fail("placa gráfica"))?;
        let interop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>().map_err(fail("captura do sistema"))?;
        let (item, crop): (GraphicsCaptureItem, _) = match target {
            Target::Region { screen_x, screen_y, x, y, width, height } => {
                let monitor = unsafe { MonitorFromPoint(POINT { x: screen_x, y: screen_y }, MONITOR_DEFAULTTONEAREST) };
                (unsafe { interop.CreateForMonitor(monitor) }.map_err(fail("o ecrã"))?, Some((x, y, width, height)))
            }
            Target::Window { hwnd } => (unsafe { interop.CreateForWindow(HWND(hwnd as _)) }.map_err(fail("a janela"))?, None),
        };
        let pool_size = item.Size().map_err(fail("tamanho"))?;
        let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, pool_size).map_err(fail("captura do sistema"))?;
        let session = pool.CreateCaptureSession(&item).map_err(fail("captura do sistema"))?;
        // (o rato não entra no vídeo: decisão do autor)
        let _ = session.SetIsCursorCaptureEnabled(false);
        // (só existe a partir do Windows 11: no Windows 10 a moldura amarela do sistema fica)
        if ApiInformation::IsPropertyPresent(&HSTRING::from("Windows.Graphics.Capture.GraphicsCaptureSession"), &HSTRING::from("IsBorderRequired")).unwrap_or(false) {
            let _ = session.SetIsBorderRequired(false);
        }
        session.StartCapture().map_err(fail("começar"))?;
        let natural = match crop {
            Some((_, _, w, h)) => (w, h),
            None => (pool_size.Width.max(2) as u32, pool_size.Height.max(2) as u32),
        };
        Ok((ScreenSource { device, context, winrt_device, pool, session, pool_size, crop, staging: None, out: natural, frame: Vec::new(), has_frame: false }, natural))
    }

    /// O tamanho do vídeo (par; pode ser menor do que o natural).
    pub fn set_output(&mut self, width: u32, height: u32) {
        self.out = (width, height);
        self.frame = vec![0; (width * height * 4) as usize];
        self.has_frame = false;
    }

    /// A imagem mais recente (BGRA, do tamanho do vídeo). `None` enquanto não chegou nenhuma.
    pub fn poll(&mut self) -> Option<&[u8]> {
        let mut latest: Option<Direct3D11CaptureFrame> = None;
        while let Ok(frame) = self.pool.TryGetNextFrame() {
            if let Some(old) = latest.replace(frame) {
                let _ = old.Close();
            }
        }
        if let Some(frame) = latest {
            let _ = self.read(&frame);
            let _ = frame.Close();
        }
        self.has_frame.then_some(self.frame.as_slice())
    }

    fn read(&mut self, frame: &Direct3D11CaptureFrame) -> windows::core::Result<()> {
        let content = frame.ContentSize()?;
        let texture: ID3D11Texture2D = unsafe { frame.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        unsafe { texture.GetDesc(&mut desc) };
        // a parte da imagem que interessa, sem sair do que a textura tem
        let (x, y, w, h) = self.crop.unwrap_or((0, 0, content.Width.max(0) as u32, content.Height.max(0) as u32));
        let (x, y) = (x.min(desc.Width.saturating_sub(1)), y.min(desc.Height.saturating_sub(1)));
        let (w, h) = (w.min(desc.Width - x), h.min(desc.Height - y));
        if w > 0 && h > 0 {
            if self.staging.as_ref().is_none_or(|s| (s.1, s.2) != (w, h)) {
                let staging_desc = D3D11_TEXTURE2D_DESC { Width: w, Height: h, MipLevels: 1, ArraySize: 1, Format: desc.Format, SampleDesc: desc.SampleDesc, Usage: D3D11_USAGE_STAGING, BindFlags: 0, CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32, MiscFlags: 0 };
                let mut staging = None;
                unsafe { self.device.CreateTexture2D(&staging_desc, None, Some(&mut staging))? };
                self.staging = staging.map(|t| (t, w, h));
            }
            if let Some((staging, _, _)) = &self.staging {
                let source = D3D11_BOX { left: x, top: y, front: 0, right: x + w, bottom: y + h, back: 1 };
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                unsafe {
                    self.context.CopySubresourceRegion(staging, 0, 0, 0, 0, &texture, 0, Some(&source));
                    self.context.Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
                    let pixels = std::slice::from_raw_parts(mapped.pData as *const u8, mapped.RowPitch as usize * h as usize);
                    fit(pixels, mapped.RowPitch as usize, (w, h), &mut self.frame, self.out, self.crop.is_some());
                    self.context.Unmap(staging, 0);
                }
                self.has_frame = true;
            }
        }
        // a janela mudou de tamanho: as imagens seguintes vêm com o tamanho novo
        if self.crop.is_none() && (content.Width != self.pool_size.Width || content.Height != self.pool_size.Height) && content.Width > 0 && content.Height > 0 {
            self.pool_size = content;
            self.pool.Recreate(&self.winrt_device, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, content)?;
        }
        Ok(())
    }
}

impl Drop for ScreenSource {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Põe a imagem capturada (`source`, com `pitch` bytes por linha) no fotograma do vídeo. Com `scale`, uma imagem
/// maior do que o vídeo é reduzida (áreas acima do que o H.264 aceita); senão fica encostada ao canto de cima, à
/// esquerda, cortada ou completada com preto (uma janela que mudou de tamanho a meio).
pub fn fit(source: &[u8], pitch: usize, size: (u32, u32), out: &mut [u8], out_size: (u32, u32), scale: bool) {
    let (sw, sh, ow, oh) = (size.0 as usize, size.1 as usize, out_size.0 as usize, out_size.1 as usize);
    if scale && (sw > ow + 1 || sh > oh + 1) {
        for oy in 0..oh {
            let row = &source[(oy * sh / oh) * pitch..];
            let target = &mut out[oy * ow * 4..(oy + 1) * ow * 4];
            for ox in 0..ow {
                let sx = ox * sw / ow;
                target[ox * 4..ox * 4 + 4].copy_from_slice(&row[sx * 4..sx * 4 + 4]);
            }
        }
        return;
    }
    let (cw, ch) = (sw.min(ow), sh.min(oh));
    for oy in 0..oh {
        let target = &mut out[oy * ow * 4..(oy + 1) * ow * 4];
        if oy < ch {
            target[..cw * 4].copy_from_slice(&source[oy * pitch..oy * pitch + cw * 4]);
            target[cw * 4..].fill(0);
        } else {
            target.fill(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fit;

    fn image(w: usize, h: usize, pitch: usize) -> Vec<u8> {
        let mut v = vec![9u8; pitch * h];
        for y in 0..h {
            for x in 0..w {
                v[y * pitch + x * 4..y * pitch + x * 4 + 4].copy_from_slice(&[x as u8, y as u8, 7, 255]);
            }
        }
        v
    }

    #[test]
    fn frames_are_copied_cropped_padded_or_scaled() {
        // igual (com linhas mais largas na origem)
        let src = image(4, 2, 24);
        let mut out = vec![1u8; 4 * 2 * 4];
        fit(&src, 24, (4, 2), &mut out, (4, 2), true);
        assert_eq!(&out[..8], &[0, 0, 7, 255, 1, 0, 7, 255]);
        assert_eq!(&out[16..20], &[0, 1, 7, 255]);
        // uma coluna e uma linha a mais (tamanho ímpar): corta, não reduz
        let src = image(5, 3, 20);
        let mut out = vec![1u8; 4 * 2 * 4];
        fit(&src, 20, (5, 3), &mut out, (4, 2), true);
        assert_eq!(&out[12..16], &[3, 0, 7, 255]);
        // janela que encolheu: o resto fica preto
        let src = image(2, 1, 8);
        let mut out = vec![1u8; 4 * 2 * 4];
        fit(&src, 8, (2, 1), &mut out, (4, 2), false);
        assert_eq!(&out[..16], &[0, 0, 7, 255, 1, 0, 7, 255, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(out[16..].iter().all(|b| *b == 0));
        // área maior do que o vídeo: reduz para metade
        let src = image(8, 4, 32);
        let mut out = vec![1u8; 4 * 2 * 4];
        fit(&src, 32, (8, 4), &mut out, (4, 2), true);
        assert_eq!(&out[4..8], &[2, 0, 7, 255]);
        assert_eq!(&out[16..20], &[0, 2, 7, 255]);
    }
}
