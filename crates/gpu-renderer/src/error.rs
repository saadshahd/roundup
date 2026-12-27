use thiserror::Error;

#[derive(Debug, Error)]
pub enum RenderError {
    #[error("no compatible GPU adapter available: {0}")]
    AdapterUnavailable(String),

    #[error("failed to create GPU device: {0}")]
    DeviceCreation(String),

    #[error("failed to create GPU surface: {0}")]
    SurfaceCreation(String),

    #[error("renderer was initialized headless and has no presentation surface")]
    NoSurface,

    #[error("surface has no supported texture formats")]
    NoSurfaceFormat,

    #[error("the GPU surface or device was lost")]
    Lost,

    #[error("failed to acquire surface texture: {0}")]
    SurfaceAcquire(String),

    #[error("invalid render target dimensions: {width}x{height} (dpr={dpr})")]
    InvalidDimensions { width: u32, height: u32, dpr: f32 },

    #[error("invalid font configuration: size_pt={size_pt}, line_height={line_height}, dpr={dpr}")]
    InvalidFont {
        size_pt: f32,
        line_height: f32,
        dpr: f32,
    },

    #[error("a bundled font file cannot be read: {0}")]
    BundledFont(String),

    #[error("GPU buffer readback failed: {0}")]
    Readback(String),

    #[error("glyph atlas exhausted for glyph of size {width}x{height}")]
    AtlasFull { width: u32, height: u32 },
}
