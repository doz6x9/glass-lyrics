//! Text drawing: Direct2D in software mode into a plain bitmap. No GPU device is
//! created, which would cost more memory than the rest of the app together.

use crate::matching::Line;
use windows::core::{w, Result};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;

struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    size: (i32, i32),
}

impl Canvas {
    fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            match CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                Ok(bitmap) => Ok(Self { dc, bitmap, old: SelectObject(dc, bitmap), size: (width, height) }),
                Err(error) => {
                    let _ = DeleteDC(dc);
                    Err(error)
                }
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

pub struct Scene<'a> {
    pub lines: &'a [Line],
    pub active: Option<usize>,
    /// Pixels the lines still have to travel up, for the slide between lines.
    pub slide: f32,
    /// Shown instead of lyrics.
    pub message: Option<&'a str>,
    pub font: f32,
    /// How dark the glass is, 0 to 1.
    pub tint: f32,
}

pub struct Painter {
    target: ID2D1DCRenderTarget,
    write: IDWriteFactory,
    canvas: Option<Canvas>,
}

impl Painter {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            })?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE); // ClearType needs an opaque background
            Ok(Self { target, write: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, canvas: None })
        }
    }

    /// Frees the bitmap while the window is hidden.
    pub fn rest(&mut self) {
        self.canvas = None;
    }

    fn layout(&self, text: &str, font: f32, width: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let (weight, style, stretch) = (DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let format = self.write.CreateTextFormat(w!("Segoe UI"), None, weight, style, stretch, font, w!(""))?;
            format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = self.write.CreateTextLayout(&wide, &format, width.max(1.0), 10_000.0)?;
            let mut metrics = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut metrics)?;
            Ok((layout, metrics.height))
        }
    }

    fn text(&self, layout: &IDWriteTextLayout, x: f32, y: f32, opacity: f32) -> Result<()> {
        unsafe {
            // A soft shadow keeps white text readable over bright windows.
            for (shift, white, a) in [(1.0, 0.0, opacity * 0.55), (0.0, 1.0, opacity)] {
                let brush = self.target.CreateSolidColorBrush(&D2D1_COLOR_F { r: white, g: white, b: white, a }, None)?;
                let at = D2D_POINT_2F { x, y: y + shift };
                self.target.DrawTextLayout(at, layout, &brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
        }
        Ok(())
    }

    /// Returns the distance from the active line to the next one.
    fn lyrics(&self, scene: &Scene, w: f32, h: f32) -> Result<f32> {
        let (margin, gap) = (scene.font, scene.font * 0.4);
        let width = w - 2.0 * margin;
        if let Some(message) = scene.message {
            let (layout, tall) = self.layout(message, scene.font * 0.7, width)?;
            self.text(&layout, margin, (h - tall) / 2.0, 0.92)?;
            return Ok(0.0);
        }
        if scene.lines.is_empty() {
            return Ok(0.0);
        }
        let words = |i: usize| if scene.lines[i].text.is_empty() { "♪" } else { scene.lines[i].text.as_str() };
        // Lines further from the middle fade out; those outside the window are never laid out.
        let fade = |y: f32, tall: f32| (1.0 - (y + tall / 2.0 - h / 2.0).abs() / (h / 2.0)).clamp(0.0, 1.0);

        let current = scene.active.unwrap_or(0);
        let (layout, tall) = self.layout(words(current), scene.font, width)?;
        let top = (h - tall) / 2.0 + scene.slide;
        self.text(&layout, margin, top, if scene.active.is_some() { 1.0 } else { 0.65 })?;

        let mut step = 0.0;
        let mut y = top + tall + gap;
        for i in current + 1..scene.lines.len() {
            if y > h {
                break;
            }
            let (layout, next) = self.layout(words(i), scene.font * 0.8, width)?;
            if i == current + 1 {
                step = (tall + next) / 2.0 + gap;
            }
            self.text(&layout, margin, y, 1.1 * fade(y, next))?;
            y += next + gap;
        }
        let mut y = top - gap;
        for i in (0..current).rev() {
            if y < 0.0 {
                break;
            }
            let (layout, previous) = self.layout(words(i), scene.font * 0.8, width)?;
            y -= previous;
            self.text(&layout, margin, y, 0.9 * fade(y, previous))?;
            y -= gap;
        }
        Ok(step)
    }

    /// Draws into the window and returns the distance from the active line to the next one.
    pub fn paint(&mut self, to: HDC, width: i32, height: i32, scene: &Scene) -> Result<f32> {
        if !self.canvas.as_ref().is_some_and(|canvas| canvas.size == (width, height)) {
            self.canvas = None;
            self.canvas = Some(Canvas::new(width, height)?);
        }
        let Some(canvas) = &self.canvas else { return Ok(0.0) };
        unsafe {
            self.target.BindDC(canvas.dc, &RECT { left: 0, top: 0, right: width, bottom: height })?;
            self.target.BeginDraw();
            self.target.Clear(Some(&D2D1_COLOR_F { r: 0.04, g: 0.045, b: 0.07, a: scene.tint }));
            let step = self.lyrics(scene, width as f32, height as f32);
            self.target.EndDraw(None, None)?;
            BitBlt(to, 0, 0, width, height, canvas.dc, 0, 0, SRCCOPY)?;
            step
        }
    }
}
