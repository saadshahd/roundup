// Instanced terminal renderer WGSL shaders:
//   1. rect_vs / rect_fs   - cell backgrounds, selections, turn gutters, box-drawing,
//                            decorations (solid/curly/dotted/dashed underlines), cursor
//   2. glyph_vs / glyph_fs - dual atlas glyphs (R8 alpha masks + RGBA8 color emoji)
//   3. image_vs / image_fs - Kitty graphics textured quads

struct Uniforms {
    viewport_px: vec2<f32>,
    atlas_alpha_px: vec2<f32>,
    atlas_color_px: vec2<f32>,
    origin_px: vec2<f32>,
    is_srgb_target: f32,
    dpr: f32,
    _pad: vec2<f32>,
};

@group(0) @binding(0)
var<uniform> u: Uniforms;

fn unit_quad(vertex_index: u32) -> vec2<f32> {
    switch vertex_index {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(0.0, 1.0); }
        case 3u: { return vec2<f32>(0.0, 1.0); }
        case 4u: { return vec2<f32>(1.0, 0.0); }
        default: { return vec2<f32>(1.0, 1.0); }
    }
}

fn px_to_ndc(px: vec2<f32>) -> vec4<f32> {
    let safe_vp = max(u.viewport_px, vec2<f32>(1.0, 1.0));
    let shifted = px + u.origin_px;
    let ndc_x = (shifted.x / safe_vp.x) * 2.0 - 1.0;
    let ndc_y = 1.0 - (shifted.y / safe_vp.y) * 2.0;
    return vec4<f32>(ndc_x, ndc_y, 0.0, 1.0);
}

fn srgb_channel_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

fn prepare_color(c: vec4<f32>) -> vec4<f32> {
    if u.is_srgb_target > 0.5 {
        return vec4<f32>(
            srgb_channel_to_linear(c.r),
            srgb_channel_to_linear(c.g),
            srgb_channel_to_linear(c.b),
            c.a,
        );
    }
    return c;
}

// -----------------------------------------------------------------------------
// 1. Instanced Rect & Decoration Pipeline
// -----------------------------------------------------------------------------

struct RectInput {
    @location(0) pos_size: vec4<f32>, // x, y, w, h in physical px
    @location(1) color: vec4<f32>,    // sRGB RGBA 0..1
    @location(2) params: vec4<f32>,   // kind, stroke_px, phase_px, origin_x_px
};

struct RectOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) local_px: vec2<f32>,
    @location(2) size_px: vec2<f32>,
    @location(3) params: vec4<f32>,
};

@vertex
fn rect_vs(@builtin(vertex_index) vid: u32, inst: RectInput) -> RectOut {
    let q = unit_quad(vid);
    let local_px = q * inst.pos_size.zw;
    let world_px = inst.pos_size.xy + local_px;

    var out: RectOut;
    out.clip_pos = px_to_ndc(world_px);
    out.color = inst.color;
    out.local_px = local_px;
    out.size_px = inst.pos_size.zw;
    out.params = inst.params;
    return out;
}

@fragment
fn rect_fs(in: RectOut) -> @location(0) vec4<f32> {
    let kind = in.params.x;
    let stroke = max(in.params.y, 1.0);
    let phase = max(in.params.z, 2.0);
    let origin_x = in.params.w;
    var cov = 1.0;

    if kind > 0.5 && kind < 1.5 {
        // Curly underline (analytic anti-aliased sine wave)
        let amp = max(0.5 * (in.size_px.y - stroke), 0.5);
        let mid_y = 0.5 * in.size_px.y;
        let tau = 6.28318530718;
        let x = origin_x + in.local_px.x;
        let wave_y = mid_y + amp * sin((x / phase) * tau);
        let dy = abs(in.local_px.y - wave_y);
        let half_s = 0.5 * stroke;
        cov = 1.0 - smoothstep(half_s - 0.5, half_s + 0.5, dy);
    } else if kind >= 1.5 && kind < 2.5 {
        // Dotted underline
        let x = origin_x + in.local_px.x;
        let cell_pos = fract(x / phase) * phase;
        let dot_w = max(stroke, phase * 0.42);
        cov = select(0.0, 1.0, cell_pos <= dot_w);
    } else if kind >= 2.5 && kind < 3.5 {
        // Dashed underline
        let x = origin_x + in.local_px.x;
        let cell_pos = fract(x / phase) * phase;
        let dash_w = phase * 0.62;
        cov = select(0.0, 1.0, cell_pos <= dash_w);
    } else if kind >= 3.5 && kind < 4.5 {
        // Hollow rectangle outline (Hollow cursor)
        let on_left = in.local_px.x < stroke;
        let on_right = in.local_px.x >= (in.size_px.x - stroke);
        let on_top = in.local_px.y < stroke;
        let on_bottom = in.local_px.y >= (in.size_px.y - stroke);
        cov = select(0.0, 1.0, on_left || on_right || on_top || on_bottom);
    } else if kind >= 4.5 && kind < 8.5 {
        // Powerline chevrons (U+E0B0..=U+E0B3): analytic Euclidean SDF with 1px AA.
        let w = max(in.size_px.x, 1.0);
        let half_h = max(0.5 * in.size_px.y, 1.0);
        let dy = abs(in.local_px.y - half_h);
        let is_left = kind >= 6.5;
        let px = select(in.local_px.x, w - in.local_px.x, is_left);
        let norm_len = length(vec2<f32>(half_h, w));
        // Signed distance to diagonal from (0, half_h) to (w, 0): negative inside triangle.
        let sd = (px * half_h + dy * w - w * half_h) / norm_len;
        let is_line = (kind >= 5.5 && kind < 6.5) || kind >= 7.5;
        if is_line {
            let half_s = 0.5 * stroke;
            cov = 1.0 - smoothstep(half_s - 0.5, half_s + 0.5, abs(sd));
        } else {
            cov = 1.0 - smoothstep(-0.5, 0.5, sd);
        }
    }

    if cov <= 0.001 {
        discard;
    }

    let c = prepare_color(in.color);
    return vec4<f32>(c.rgb, c.a * cov);
}

// -----------------------------------------------------------------------------
// 2. Instanced Glyph Atlas Pipeline (R8 Alpha + RGBA8 Color Emoji)
// -----------------------------------------------------------------------------

@group(1) @binding(0)
var alpha_atlas: texture_2d<f32>;

@group(1) @binding(1)
var color_atlas: texture_2d<f32>;

@group(1) @binding(2)
var alpha_sampler: sampler;

@group(1) @binding(3)
var color_sampler: sampler;

struct GlyphInput {
    @location(0) pos_size: vec4<f32>,  // x, y, w, h in physical px
    @location(1) uv_texels: vec4<f32>, // u0, v0, u1, v1 in atlas texels
    @location(2) color: vec4<f32>,     // sRGB foreground RGBA
    @location(3) is_color: f32,        // 0.0 = R8 alpha mask, 1.0 = RGBA8 emoji
};

struct GlyphOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) is_color: f32,
};

@vertex
fn glyph_vs(@builtin(vertex_index) vid: u32, inst: GlyphInput) -> GlyphOut {
    let q = unit_quad(vid);
    let world_px = inst.pos_size.xy + q * inst.pos_size.zw;

    let atlas_size = select(u.atlas_alpha_px, u.atlas_color_px, inst.is_color > 0.5);
    let safe_atlas = max(atlas_size, vec2<f32>(1.0, 1.0));
    let uv0 = inst.uv_texels.xy / safe_atlas;
    let uv1 = inst.uv_texels.zw / safe_atlas;

    var out: GlyphOut;
    out.clip_pos = px_to_ndc(world_px);
    out.uv = mix(uv0, uv1, q);
    out.color = inst.color;
    out.is_color = inst.is_color;
    return out;
}

@fragment
fn glyph_fs(in: GlyphOut) -> @location(0) vec4<f32> {
    if in.is_color > 0.5 {
        let texel = textureSampleLevel(color_atlas, color_sampler, in.uv, 0.0);
        if texel.a <= 0.001 {
            discard;
        }
        let c = prepare_color(texel);
        return vec4<f32>(c.rgb, c.a * in.color.a);
    } else {
        let mask = textureSampleLevel(alpha_atlas, alpha_sampler, in.uv, 0.0).r;
        if mask <= 0.001 {
            discard;
        }
        let c = prepare_color(in.color);
        return vec4<f32>(c.rgb, c.a * mask);
    }
}

// -----------------------------------------------------------------------------
// 3. Kitty Graphics Textured Quad Pipeline
// -----------------------------------------------------------------------------

@group(1) @binding(0)
var kitty_tex: texture_2d<f32>;

@group(1) @binding(1)
var kitty_sampler: sampler;

struct ImageInput {
    @location(0) pos_size: vec4<f32>, // x, y, w, h in physical px
    @location(1) uv_rect: vec4<f32>,  // u0, v0, u1, v1 normalized 0..1
};

struct ImageOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn image_vs(@builtin(vertex_index) vid: u32, inst: ImageInput) -> ImageOut {
    let q = unit_quad(vid);
    let world_px = inst.pos_size.xy + q * inst.pos_size.zw;

    var out: ImageOut;
    out.clip_pos = px_to_ndc(world_px);
    out.uv = mix(inst.uv_rect.xy, inst.uv_rect.zw, q);
    return out;
}

@fragment
fn image_fs(in: ImageOut) -> @location(0) vec4<f32> {
    let texel = textureSample(kitty_tex, kitty_sampler, in.uv);
    if texel.a <= 0.001 {
        discard;
    }
    return prepare_color(texel);
}
