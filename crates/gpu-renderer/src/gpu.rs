use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use cosmic_text::FontSystem;

use crate::error::RenderError;
use crate::font::font_system;
use crate::pipeline::{Layouts, PipelineSet};
use crate::renderer::SURFACE_FORMAT;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
pub struct Fonts(Arc<Mutex<FontSystem>>);

impl Fonts {
    pub fn load() -> Result<Self, RenderError> {
        Ok(Self(Arc::new(Mutex::new(font_system()?))))
    }

    pub fn lock(&self) -> MutexGuard<'_, FontSystem> {
        lock(&self.0)
    }
}

pub struct Gpu {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub layouts: Layouts,
    lost: Arc<AtomicBool>,
    pipelines: Mutex<Vec<Arc<PipelineSet>>>,
}

impl Gpu {
    fn open(
        instance: wgpu::Instance,
        surface: Option<&wgpu::Surface<'static>>,
    ) -> Result<Self, RenderError> {
        let request = |power_preference, force_fallback_adapter| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface: surface,
                force_fallback_adapter,
                apply_limit_buckets: false,
            }))
        };
        let adapter = request(wgpu::PowerPreference::HighPerformance, false)
            .or_else(|_| request(wgpu::PowerPreference::LowPower, true))
            .map_err(|e| RenderError::AdapterUnavailable(e.to_string()))?;
        let (device, queue) = request_device(&adapter)?;
        let lost = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&lost);
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
        Ok(Self {
            layouts: Layouts::new(&device),
            instance,
            adapter,
            device,
            queue,
            lost,
            pipelines: Mutex::new(Vec::new()),
        })
    }

    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    fn draws_to(&self, instance: &wgpu::Instance, surface: &wgpu::Surface<'static>) -> bool {
        self.instance == *instance && self.adapter.is_surface_supported(surface)
    }

    pub fn surface_capabilities(
        &self,
        surface: &wgpu::Surface<'static>,
    ) -> wgpu::SurfaceCapabilities {
        surface.get_capabilities(&self.adapter)
    }

    pub fn pipelines(&self, format: wgpu::TextureFormat) -> Arc<PipelineSet> {
        let mut sets = lock(&self.pipelines);
        if let Some(set) = sets.iter().find(|set| set.format() == format) {
            return Arc::clone(set);
        }
        let set = Arc::new(PipelineSet::new(&self.device, &self.layouts, format));
        sets.push(Arc::clone(&set));
        set
    }
}

struct Shared {
    instance: fn() -> wgpu::Instance,
    gpu: Mutex<Option<Arc<Gpu>>>,
    fonts: Mutex<Option<Fonts>>,
}

/// The device, pipelines and font database that the Terminals of a window draw with.
/// Nothing is built before the first Terminal asks for it.
#[derive(Clone)]
pub struct SharedGpu(Arc<Shared>);

impl Default for SharedGpu {
    fn default() -> Self {
        Self::new(wgpu::Instance::default)
    }
}

impl SharedGpu {
    /// `instance` must return the instance that the Terminals' surfaces come from; a device
    /// cannot draw to a surface of another instance.
    #[must_use]
    pub fn new(instance: fn() -> wgpu::Instance) -> Self {
        Self(Arc::new(Shared {
            instance,
            gpu: Mutex::new(None),
            fonts: Mutex::new(None),
        }))
    }

    /// Loads the fonts, opens the device and compiles the pipelines that a window's surface
    /// draws with, so the first Terminal does not wait for them.
    pub fn prepare(&self) -> Result<(), RenderError> {
        std::thread::scope(|scope| {
            let fonts = scope.spawn(|| self.fonts().map(drop));
            self.live()?.pipelines(SURFACE_FORMAT);
            fonts.join().unwrap_or(Ok(()))
        })
    }

    pub(crate) fn fonts(&self) -> Result<Fonts, RenderError> {
        let mut slot = lock(&self.0.fonts);
        if let Some(fonts) = &*slot {
            return Ok(fonts.clone());
        }
        let fonts = Fonts::load()?;
        *slot = Some(fonts.clone());
        Ok(fonts)
    }

    /// The live device. The lock is held while one is built, so all Terminals that lost the
    /// same device move to one new device.
    pub(crate) fn live(&self) -> Result<Arc<Gpu>, RenderError> {
        let mut slot = lock(&self.0.gpu);
        let instance = match &*slot {
            Some(gpu) if !gpu.is_lost() => return Ok(Arc::clone(gpu)),
            Some(gpu) => gpu.instance.clone(),
            None => (self.0.instance)(),
        };
        let gpu = Arc::new(Gpu::open(instance, None)?);
        *slot = Some(Arc::clone(&gpu));
        Ok(gpu)
    }

    pub(crate) fn live_for(
        &self,
        instance: wgpu::Instance,
        surface: &wgpu::Surface<'static>,
    ) -> Result<Arc<Gpu>, RenderError> {
        let mut slot = lock(&self.0.gpu);
        if let Some(gpu) = &*slot
            && !gpu.is_lost()
            && gpu.draws_to(&instance, surface)
        {
            return Ok(Arc::clone(gpu));
        }
        let gpu = Arc::new(Gpu::open(instance, Some(surface))?);
        *slot = Some(Arc::clone(&gpu));
        Ok(gpu)
    }

    #[must_use]
    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

fn request_device(adapter: &wgpu::Adapter) -> Result<(wgpu::Device, wgpu::Queue), RenderError> {
    pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("gpu-renderer.device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        memory_hints: wgpu::MemoryHints::Performance,
        trace: wgpu::Trace::Off,
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        default_queue: wgpu::QueueDescriptor::default(),
    }))
    .map_err(|e| RenderError::DeviceCreation(e.to_string()))
}
