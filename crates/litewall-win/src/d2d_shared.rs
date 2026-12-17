//! Shared per-thread Direct2D and DirectWrite software rendering resources.
//!
//! Sharing a single software `ID2D1DCRenderTarget`, `ID2D1Factory`, and
//! `IDWriteFactory` across UI overlays (`taskbar_hud`, `radial`, `widget_render`,
//! and widget still previews) avoids allocating duplicate WARP/D2D/DWrite
//! contexts and lets hibernation/minimize drop the render target from one place.

use std::cell::RefCell;

use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

#[derive(Default)]
struct SharedD2d {
    factory: Option<ID2D1Factory>,
    dwrite: Option<IDWriteFactory>,
    target: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    generation: u64,
}

thread_local! {
    static SHARED_D2D: RefCell<SharedD2d> = RefCell::new(SharedD2d::default());
}

impl SharedD2d {
    fn ensure_factory(&mut self) -> Option<&ID2D1Factory> {
        if self.factory.is_none() {
            self.factory =
                unsafe { D2D1CreateFactory::<ID2D1Factory>(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                    .ok();
        }
        self.factory.as_ref()
    }

    fn ensure_dwrite(&mut self) -> Option<&IDWriteFactory> {
        if self.dwrite.is_none() {
            self.dwrite =
                unsafe { DWriteCreateFactory::<IDWriteFactory>(DWRITE_FACTORY_TYPE_SHARED) }.ok();
        }
        self.dwrite.as_ref()
    }

    fn ensure_target_and_brush(&mut self) -> bool {
        if self.target.is_some() && self.brush.is_some() {
            return true;
        }
        // Always recreate target and brush together so generation tracks target lifetime.
        self.brush = None;
        self.target = None;

        let Some(factory) = self.ensure_factory().cloned() else {
            return false;
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let Ok(target) = (unsafe { factory.CreateDCRenderTarget(&props) }) else {
            return false;
        };
        let Ok(brush) = (unsafe {
            target.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 1.0,
                    g: 1.0,
                    b: 1.0,
                    a: 1.0,
                },
                None,
            )
        }) else {
            return false;
        };
        self.target = Some(target);
        self.brush = Some(brush);
        self.generation = self.generation.wrapping_add(1).max(1);
        true
    }
}

/// Acquire cloned handles to the current thread's shared Direct2D/DirectWrite
/// resources plus the current render-target generation.
pub fn acquire() -> Option<(
    ID2D1Factory,
    IDWriteFactory,
    ID2D1DCRenderTarget,
    ID2D1SolidColorBrush,
    u64,
)> {
    SHARED_D2D.with(|cell| {
        let mut state = cell.borrow_mut();
        state.ensure_factory()?;
        state.ensure_dwrite()?;
        if !state.ensure_target_and_brush() {
            return None;
        }
        Some((
            state.factory.clone()?,
            state.dwrite.clone()?,
            state.target.clone()?,
            state.brush.clone()?,
            state.generation,
        ))
    })
}

/// Return the current thread's shared DirectWrite factory (creating it if needed).
pub fn dwrite_factory() -> Option<IDWriteFactory> {
    SHARED_D2D.with(|cell| {
        let mut state = cell.borrow_mut();
        state.ensure_dwrite().cloned()
    })
}

/// Drop the shared render target and brush after a `BindDC` or `EndDraw` failure
/// so the next `acquire()` allocates a clean target with a new generation.
pub fn invalidate_target() {
    release_target();
}

/// Release the software `ID2D1DCRenderTarget` and brush on the current thread
/// while keeping the lightweight `ID2D1Factory` and `IDWriteFactory` cached.
pub fn release_target() {
    SHARED_D2D.with(|cell| {
        let mut state = cell.borrow_mut();
        state.brush = None;
        state.target = None;
    });
}

/// Release all cached Direct2D and DirectWrite objects on the current thread.
pub fn release_all() {
    SHARED_D2D.with(|cell| {
        let mut state = cell.borrow_mut();
        state.brush = None;
        state.target = None;
        state.dwrite = None;
        state.factory = None;
    });
}
