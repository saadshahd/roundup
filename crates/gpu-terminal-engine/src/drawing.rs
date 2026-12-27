use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use gpu_renderer::{CellMetrics, FontConfig, FrameStats, GpuTerminalRenderer, SharedGpu};
use gpu_terminal_host::contract::{Size, SurfaceRect, ThemePalette};

use crate::EngineError;
use crate::events::TerminalEngineEvent;
use crate::session::{FrameWork, GpuTerminalSession};

pub struct GpuTerminal {
    renderer: parking_lot::Mutex<GpuTerminalRenderer>,
    session: Mutex<GpuTerminalSession>,
}

pub struct Drawing<'a> {
    session: &'a Mutex<GpuTerminalSession>,
    renderer: parking_lot::MutexGuard<'a, GpuTerminalRenderer>,
}

fn lock(session: &Mutex<GpuTerminalSession>) -> MutexGuard<'_, GpuTerminalSession> {
    session.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(crate) fn draw_frame(
    session: &Mutex<GpuTerminalSession>,
    renderer: &mut GpuTerminalRenderer,
) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
    let (snapshot, to_surface) = match lock(session).begin_frame()? {
        FrameWork::Done(stats, events) => return Ok((stats, events)),
        FrameWork::Draw {
            snapshot,
            to_surface,
        } => (snapshot, to_surface),
    };
    let present_skipped = if to_surface {
        renderer.render_to_surface(&snapshot)?;
        renderer.last_present_skipped()
    } else {
        renderer.render_to_offscreen_async(&snapshot)?;
        false
    };
    Ok(lock(session).finish_frame(renderer.last_frame_stats(), present_skipped))
}

impl GpuTerminal {
    pub fn new_headless(
        size: Size,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        Self::new_shared(&SharedGpu::default(), size, font, theme)
    }

    pub fn new_shared(
        gpu: &SharedGpu,
        size: Size,
        font: FontConfig,
        theme: ThemePalette,
    ) -> Result<Self, EngineError> {
        let (session, renderer) = GpuTerminalSession::new_headless(gpu, size, font, theme)?;
        Ok(Self {
            renderer: parking_lot::Mutex::new(renderer),
            session: Mutex::new(session),
        })
    }

    pub fn session(&self) -> MutexGuard<'_, GpuTerminalSession> {
        lock(&self.session)
    }

    #[must_use]
    pub fn drawing(&self) -> Drawing<'_> {
        Drawing {
            session: &self.session,
            renderer: self.renderer.lock(),
        }
    }

    #[must_use]
    pub fn try_drawing_for(&self, wait: Duration) -> Option<Drawing<'_>> {
        let renderer = self.renderer.try_lock_for(wait)?;
        Some(Drawing {
            session: &self.session,
            renderer,
        })
    }
}

impl Drawing<'_> {
    pub fn set_crop(&mut self, crop: Size) {
        lock(self.session).set_crop(crop);
    }

    pub fn set_rect(
        &mut self,
        rect: SurfaceRect,
        dpr: f64,
        visible: bool,
    ) -> Result<Size, EngineError> {
        lock(self.session).set_rect(&mut self.renderer, rect, dpr, visible)
    }

    /// Configures the surface again and repaints every row, for a window whose surfaces macOS
    /// may have changed.
    pub fn reconfigure(&mut self) {
        lock(self.session).reconfigure(&mut self.renderer);
    }

    /// Bytes of the glyphs and pictures cached for drawing, which a hidden Terminal keeps.
    #[must_use]
    pub fn cached_bytes(&self) -> u64 {
        self.renderer.cached_bytes()
    }

    pub fn resize(&mut self, size: Size) -> Result<(), EngineError> {
        lock(self.session).resize(&mut self.renderer, size)
    }

    pub fn set_font(&mut self, font: FontConfig) -> Result<CellMetrics, EngineError> {
        lock(self.session).set_font(&mut self.renderer, font)
    }

    /// The families the font list names that this computer does not have.
    #[must_use]
    pub fn missing_families(&self) -> &[String] {
        self.renderer.missing_families()
    }

    pub fn attach_raw_surface(
        &mut self,
        instance: wgpu::Instance,
        surface: wgpu::Surface<'static>,
        rect: SurfaceRect,
        dpr: f64,
    ) -> Result<(), EngineError> {
        lock(self.session).attach_surface(&mut self.renderer, instance, surface, rect, dpr)
    }

    /// Leaves the surface, or a lost device, for an offscreen target on the live device.
    pub fn rebuild_headless(&mut self) -> Result<(), EngineError> {
        lock(self.session).rebuild_headless(&mut self.renderer)
    }

    pub fn release_drawables(&mut self) -> Result<(), EngineError> {
        let none = SurfaceRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
        lock(self.session).set_rect(&mut self.renderer, none, 0.0, false)?;
        Ok(())
    }

    #[cfg(debug_assertions)]
    pub fn force_device_loss(&mut self) {
        self.renderer.force_device_loss();
    }

    #[cfg(debug_assertions)]
    pub fn force_surface_loss(&mut self) {
        self.renderer.force_surface_loss();
    }

    #[must_use]
    pub fn live_target_px(&self) -> u64 {
        self.renderer.live_target_px()
    }

    pub fn render_frame(&mut self) -> Result<(FrameStats, Vec<TerminalEngineEvent>), EngineError> {
        draw_frame(self.session, &mut self.renderer)
    }

    pub fn render_rgba(&mut self) -> Result<Vec<u8>, EngineError> {
        let snapshot = lock(self.session).frame()?;
        let rgba = self.renderer.render_to_rgba(&snapshot)?;
        lock(self.session).record_stats(self.renderer.last_frame_stats());
        Ok(rgba)
    }
}
