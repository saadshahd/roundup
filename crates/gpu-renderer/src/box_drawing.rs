use crate::types::Rgba;

pub type RectInstance = [f32; 12];

pub const RECT_KIND_SOLID: f32 = 0.0;
pub const RECT_KIND_CURLY: f32 = 1.0;
pub const RECT_KIND_DOTTED: f32 = 2.0;
pub const RECT_KIND_DASHED: f32 = 3.0;
pub const RECT_KIND_HOLLOW: f32 = 4.0;
pub const RECT_KIND_PL_RIGHT_SOLID: f32 = 5.0;
pub const RECT_KIND_PL_RIGHT_LINE: f32 = 6.0;
pub const RECT_KIND_PL_LEFT_SOLID: f32 = 7.0;
pub const RECT_KIND_PL_LEFT_LINE: f32 = 8.0;

#[must_use]
pub fn solid_rect(x: f32, y: f32, w: f32, h: f32, color: Rgba) -> RectInstance {
    let c = color.to_f32_array();
    [
        x,
        y,
        w,
        h,
        c[0],
        c[1],
        c[2],
        c[3],
        RECT_KIND_SOLID,
        0.0,
        0.0,
        0.0,
    ]
}

#[must_use]
pub fn styled_rect(rect: [f32; 4], color: Rgba, params: [f32; 4]) -> RectInstance {
    let c = color.to_f32_array();
    [
        rect[0], rect[1], rect[2], rect[3], c[0], c[1], c[2], c[3], params[0], params[1],
        params[2], params[3],
    ]
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum Weight {
    None,
    Light,
    Heavy,
    Double,
}

pub fn emit_geometric_cell(
    ch: char,
    rect: [f32; 4],
    dpr: f32,
    fg: Rgba,
    out: &mut Vec<RectInstance>,
) -> bool {
    let [x, y, cell_w, cell_h] = rect;
    if emit_powerline(ch, x, y, cell_w, cell_h, dpr, fg, out) {
        return true;
    }
    if emit_block_element(ch, x, y, cell_w, cell_h, fg, out) {
        return true;
    }
    if let Some((up, right, down, left)) = box_arms(ch) {
        emit_box_arms(x, y, cell_w, cell_h, dpr, fg, up, right, down, left, out);
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn emit_powerline(
    ch: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    dpr: f32,
    fg: Rgba,
    out: &mut Vec<RectInstance>,
) -> bool {
    let kind = match ch {
        '\u{E0B0}' => RECT_KIND_PL_RIGHT_SOLID,
        '\u{E0B1}' => RECT_KIND_PL_RIGHT_LINE,
        '\u{E0B2}' => RECT_KIND_PL_LEFT_SOLID,
        '\u{E0B3}' => RECT_KIND_PL_LEFT_LINE,
        _ => return false,
    };
    let stroke = dpr.round().max(1.0);
    out.push(styled_rect([x, y, w, h], fg, [kind, stroke, 0.0, 0.0]));
    true
}

fn emit_block_element(
    ch: char,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fg: Rgba,
    out: &mut Vec<RectInstance>,
) -> bool {
    let hw = (w * 0.5).round();
    let hh = (h * 0.5).round();
    let rw = (w - hw).max(1.0);
    let bh = (h - hh).max(1.0);

    match ch {
        '▀' => out.push(solid_rect(x, y, w, hh, fg)),
        '▁' => emit_lower_fraction(x, y, w, h, 1.0 / 8.0, fg, out),
        '▂' => emit_lower_fraction(x, y, w, h, 2.0 / 8.0, fg, out),
        '▃' => emit_lower_fraction(x, y, w, h, 3.0 / 8.0, fg, out),
        '▄' => emit_lower_fraction(x, y, w, h, 4.0 / 8.0, fg, out),
        '▅' => emit_lower_fraction(x, y, w, h, 5.0 / 8.0, fg, out),
        '▆' => emit_lower_fraction(x, y, w, h, 6.0 / 8.0, fg, out),
        '▇' => emit_lower_fraction(x, y, w, h, 7.0 / 8.0, fg, out),
        '█' => out.push(solid_rect(x, y, w, h, fg)),
        '▉' => emit_left_fraction(x, y, w, h, 7.0 / 8.0, fg, out),
        '▊' => emit_left_fraction(x, y, w, h, 6.0 / 8.0, fg, out),
        '▋' => emit_left_fraction(x, y, w, h, 5.0 / 8.0, fg, out),
        '▌' => emit_left_fraction(x, y, w, h, 4.0 / 8.0, fg, out),
        '▍' => emit_left_fraction(x, y, w, h, 3.0 / 8.0, fg, out),
        '▎' => emit_left_fraction(x, y, w, h, 2.0 / 8.0, fg, out),
        '▏' => emit_left_fraction(x, y, w, h, 1.0 / 8.0, fg, out),
        '▐' => out.push(solid_rect(x + hw, y, rw, h, fg)),
        '░' => out.push(solid_rect(x, y, w, h, fg.with_alpha_scale(0.25))),
        '▒' => out.push(solid_rect(x, y, w, h, fg.with_alpha_scale(0.50))),
        '▓' => out.push(solid_rect(x, y, w, h, fg.with_alpha_scale(0.75))),
        '▔' => out.push(solid_rect(x, y, w, (h / 8.0).round().max(1.0), fg)),
        '▕' => {
            let bw = (w / 8.0).round().max(1.0);
            out.push(solid_rect(x + w - bw, y, bw, h, fg));
        }
        '▖' => out.push(solid_rect(x, y + hh, hw, bh, fg)),
        '▗' => out.push(solid_rect(x + hw, y + hh, rw, bh, fg)),
        '▘' => out.push(solid_rect(x, y, hw, hh, fg)),
        '▙' => {
            out.push(solid_rect(x, y, hw, h, fg));
            out.push(solid_rect(x + hw, y + hh, rw, bh, fg));
        }
        '▚' => {
            out.push(solid_rect(x, y, hw, hh, fg));
            out.push(solid_rect(x + hw, y + hh, rw, bh, fg));
        }
        '▛' => {
            out.push(solid_rect(x, y, w, hh, fg));
            out.push(solid_rect(x, y + hh, hw, bh, fg));
        }
        '▜' => {
            out.push(solid_rect(x, y, w, hh, fg));
            out.push(solid_rect(x + hw, y + hh, rw, bh, fg));
        }
        '▝' => out.push(solid_rect(x + hw, y, rw, hh, fg)),
        '▞' => {
            out.push(solid_rect(x + hw, y, rw, hh, fg));
            out.push(solid_rect(x, y + hh, hw, bh, fg));
        }
        '▟' => {
            out.push(solid_rect(x + hw, y, rw, hh, fg));
            out.push(solid_rect(x, y + hh, w, bh, fg));
        }
        _ => return false,
    }
    true
}

fn emit_lower_fraction(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    fg: Rgba,
    out: &mut Vec<RectInstance>,
) {
    let bh = (h * frac).round().max(1.0);
    out.push(solid_rect(x, y + h - bh, w, bh, fg));
}

fn emit_left_fraction(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    frac: f32,
    fg: Rgba,
    out: &mut Vec<RectInstance>,
) {
    let bw = (w * frac).round().max(1.0);
    out.push(solid_rect(x, y, bw, h, fg));
}

fn box_arms(ch: char) -> Option<(Weight, Weight, Weight, Weight)> {
    use Weight::{Double as D, Heavy as H, Light as L, None as N};
    let arms = match ch {
        '─' => (N, L, N, L),
        '━' => (N, H, N, H),
        '│' => (L, N, L, N),
        '┃' => (H, N, H, N),
        '┌' | '╭' => (N, L, L, N),
        '┍' => (N, H, L, N),
        '┎' => (N, L, H, N),
        '┏' => (N, H, H, N),
        '┐' | '╮' => (N, N, L, L),
        '┑' => (N, N, L, H),
        '┒' => (N, N, H, L),
        '┓' => (N, N, H, H),
        '└' | '╰' => (L, L, N, N),
        '┕' => (L, H, N, N),
        '┖' => (H, L, N, N),
        '┗' => (H, H, N, N),
        '┘' | '╯' => (L, N, N, L),
        '┙' => (L, N, N, H),
        '┚' => (H, N, N, L),
        '┛' => (H, N, N, H),
        '├' => (L, L, L, N),
        '┝' => (L, H, L, N),
        '┞' => (H, L, L, N),
        '┟' => (L, L, H, N),
        '┠' => (H, L, H, N),
        '┡' => (H, H, L, N),
        '┢' => (L, H, H, N),
        '┣' => (H, H, H, N),
        '┤' => (L, N, L, L),
        '┥' => (L, N, L, H),
        '┦' => (H, N, L, L),
        '┧' => (L, N, H, L),
        '┨' => (H, N, H, L),
        '┩' => (H, N, L, H),
        '┪' => (L, N, H, H),
        '┫' => (H, N, H, H),
        '┬' => (N, L, L, L),
        '┭' => (N, L, L, H),
        '┮' => (N, H, L, L),
        '┯' => (N, H, L, H),
        '┰' => (N, L, H, L),
        '┱' => (N, L, H, H),
        '┲' => (N, H, H, L),
        '┳' => (N, H, H, H),
        '┴' => (L, L, N, L),
        '┵' => (L, L, N, H),
        '┶' => (L, H, N, L),
        '┷' => (L, H, N, H),
        '┸' => (H, L, N, L),
        '┹' => (H, L, N, H),
        '┺' => (H, H, N, L),
        '┻' => (H, H, N, H),
        '┼' => (L, L, L, L),
        '┽' => (L, L, L, H),
        '┾' => (L, H, L, L),
        '┿' => (L, H, L, H),
        '╀' => (H, L, L, L),
        '╁' => (L, L, H, L),
        '╂' => (H, L, H, L),
        '╋' => (H, H, H, H),
        '═' => (N, D, N, D),
        '║' => (D, N, D, N),
        '╒' => (N, D, L, N),
        '╓' => (N, L, D, N),
        '╔' => (N, D, D, N),
        '╕' => (N, N, L, D),
        '╖' => (N, N, D, L),
        '╗' => (N, N, D, D),
        '╘' => (L, D, N, N),
        '╙' => (D, L, N, N),
        '╚' => (D, D, N, N),
        '╛' => (L, N, N, D),
        '╜' => (D, N, N, L),
        '╝' => (D, N, N, D),
        '╞' => (L, D, L, N),
        '╟' => (D, L, D, N),
        '╠' => (D, D, D, N),
        '╡' => (L, N, L, D),
        '╢' => (D, N, D, L),
        '╣' => (D, N, D, D),
        '╤' => (N, D, L, D),
        '╥' => (N, L, D, L),
        '╦' => (N, D, D, D),
        '╧' => (L, D, N, D),
        '╨' => (D, L, N, L),
        '╩' => (D, D, N, D),
        '╪' => (L, D, L, D),
        '╫' => (D, L, D, L),
        '╬' => (D, D, D, D),
        '╴' => (N, N, N, L),
        '╵' => (L, N, N, N),
        '╶' => (N, L, N, N),
        '╷' => (N, N, L, N),
        '╸' => (N, N, N, H),
        '╹' => (H, N, N, N),
        '╺' => (N, H, N, N),
        '╻' => (N, N, H, N),
        '╼' => (N, H, N, L),
        '╽' => (L, N, H, N),
        '╾' => (N, L, N, H),
        '╿' => (H, N, L, N),
        _ => return Option::None,
    };
    Some(arms)
}

#[allow(clippy::too_many_arguments)]
fn emit_box_arms(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    dpr: f32,
    fg: Rgba,
    up: Weight,
    right: Weight,
    down: Weight,
    left: Weight,
    out: &mut Vec<RectInstance>,
) {
    let light = dpr.round().max(1.0);
    let heavy = (light * 2.0).max(2.0);
    let double_gap = (light * 2.0).max(2.0);

    let cx = x + (w * 0.5).floor();
    let cy = y + (h * 0.5).floor();

    let stroke_for = |weight: Weight| match weight {
        Weight::None => 0.0,
        Weight::Light | Weight::Double => light,
        Weight::Heavy => heavy,
    };

    let center_v = stroke_for(up).max(stroke_for(down)).max(light);
    let center_h = stroke_for(left).max(stroke_for(right)).max(light);

    let v_half_h = (center_h * 0.5).floor();
    let h_half_v = (center_v * 0.5).floor();

    match up {
        Weight::None => {}
        Weight::Light | Weight::Heavy => {
            let t = stroke_for(up);
            let x0 = cx - (t * 0.5).floor();
            let y1 = (cy - v_half_h + center_h).min(y + h);
            out.push(solid_rect(x0, y, t, (y1 - y).max(1.0), fg));
        }
        Weight::Double => {
            let x_l = cx - double_gap * 0.5 - light;
            let x_r = cx + double_gap * 0.5;
            let len = (cy + light - y).max(1.0);
            out.push(solid_rect(x_l, y, light, len, fg));
            out.push(solid_rect(x_r, y, light, len, fg));
        }
    }

    match down {
        Weight::None => {}
        Weight::Light | Weight::Heavy => {
            let t = stroke_for(down);
            let x0 = cx - (t * 0.5).floor();
            let y0 = (cy - v_half_h).max(y);
            out.push(solid_rect(x0, y0, t, (y + h - y0).max(1.0), fg));
        }
        Weight::Double => {
            let x_l = cx - double_gap * 0.5 - light;
            let x_r = cx + double_gap * 0.5;
            let y0 = (cy - light).max(y);
            let len = (y + h - y0).max(1.0);
            out.push(solid_rect(x_l, y0, light, len, fg));
            out.push(solid_rect(x_r, y0, light, len, fg));
        }
    }

    match left {
        Weight::None => {}
        Weight::Light | Weight::Heavy => {
            let t = stroke_for(left);
            let y0 = cy - (t * 0.5).floor();
            let x1 = (cx - h_half_v + center_v).min(x + w);
            out.push(solid_rect(x, y0, (x1 - x).max(1.0), t, fg));
        }
        Weight::Double => {
            let y_t = cy - double_gap * 0.5 - light;
            let y_b = cy + double_gap * 0.5;
            let len = (cx + light - x).max(1.0);
            out.push(solid_rect(x, y_t, len, light, fg));
            out.push(solid_rect(x, y_b, len, light, fg));
        }
    }

    match right {
        Weight::None => {}
        Weight::Light | Weight::Heavy => {
            let t = stroke_for(right);
            let y0 = cy - (t * 0.5).floor();
            let x0 = (cx - h_half_v).max(x);
            out.push(solid_rect(x0, y0, (x + w - x0).max(1.0), t, fg));
        }
        Weight::Double => {
            let y_t = cy - double_gap * 0.5 - light;
            let y_b = cy + double_gap * 0.5;
            let x0 = (cx - light).max(x);
            let len = (x + w - x0).max(1.0);
            out.push(solid_rect(x0, y_t, len, light, fg));
            out.push(solid_rect(x0, y_b, len, light, fg));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gt2_powerline_and_box_drawing_emit_geometric_instances() {
        let cases = [
            ('\u{E0B0}', RECT_KIND_PL_RIGHT_SOLID),
            ('\u{E0B1}', RECT_KIND_PL_RIGHT_LINE),
            ('\u{E0B2}', RECT_KIND_PL_LEFT_SOLID),
            ('\u{E0B3}', RECT_KIND_PL_LEFT_LINE),
        ];
        for (ch, expected_kind) in cases {
            let mut out = Vec::new();
            assert!(emit_geometric_cell(
                ch,
                [10.0, 20.0, 16.0, 34.0],
                2.0,
                Rgba::WHITE,
                &mut out
            ));
            assert_eq!(out.len(), 1);
            let inst = out.first().copied();
            assert_eq!(inst.and_then(|r| r.get(8).copied()), Some(expected_kind));
            assert_eq!(inst.and_then(|r| r.get(9).copied()), Some(2.0));
        }
        for box_ch in ['─', '│', '┌', '┘'] {
            let mut box_out = Vec::new();
            assert!(emit_geometric_cell(
                box_ch,
                [0.0, 0.0, 16.0, 34.0],
                2.0,
                Rgba::WHITE,
                &mut box_out
            ));
            assert!(!box_out.is_empty());
        }
        let mut plain = Vec::new();
        assert!(!emit_geometric_cell(
            'A',
            [0.0, 0.0, 16.0, 34.0],
            2.0,
            Rgba::WHITE,
            &mut plain
        ));
        assert!(plain.is_empty());
    }
}
