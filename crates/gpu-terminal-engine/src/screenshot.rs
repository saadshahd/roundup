use crate::{EngineError, GpuTerminalSession};

pub fn screenshot_png(session: &mut GpuTerminalSession) -> Result<Vec<u8>, EngineError> {
    let rgba = session.render_rgba()?;
    let (width, height) = session.viewport_px();
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut writer| writer.write_image_data(&rgba))
        .map_err(|e| EngineError::Encode(e.to_string()))?;
    Ok(out)
}
