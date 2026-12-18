use gpu_terminal_engine::{Mods, MouseAction, MouseButton, keys};
use serde::Deserialize;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MousePayload {
    pub(crate) terminal_id: String,
    pub(crate) action: String,
    pub(crate) button: Option<u8>,
    pub(crate) click_count: Option<u8>,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) shift: bool,
    pub(crate) control: bool,
    pub(crate) option: bool,
    pub(crate) command: bool,
    pub(crate) delta_y: Option<f64>,
    pub(crate) precise: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    Begin {
        x: f32,
        y: f32,
        clicks: isize,
    },
    Extend {
        x: f32,
        y: f32,
    },
    End,
    Forward {
        action: MouseAction,
        button: Option<MouseButton>,
        x: f32,
        y: f32,
    },
    Scroll(i32),
}

pub(crate) struct Plan {
    pub(crate) pointer: Option<(f64, f64)>,
    pub(crate) mods: Mods,
    pub(crate) steps: Vec<Step>,
}

const WHEEL_NOTCH_CAP: i32 = 60;

fn button_of(code: Option<u8>) -> Option<MouseButton> {
    match code? {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        3 => Some(MouseButton::Four),
        4 => Some(MouseButton::Five),
        _ => None,
    }
}

fn mods_of(mouse: &MousePayload) -> Mods {
    let mut mods: Mods = 0;
    for (down, bit) in [
        (mouse.shift, keys::GHOSTTY_MODS_SHIFT),
        (mouse.control, keys::GHOSTTY_MODS_CTRL),
        (mouse.option, keys::GHOSTTY_MODS_ALT),
        (mouse.command, keys::GHOSTTY_MODS_SUPER),
    ] {
        if down {
            mods |= bit;
        }
    }
    mods
}

fn wheel_lines(mouse: &MousePayload, cell_height_css: f64) -> i32 {
    let delta = mouse.delta_y.unwrap_or(0.0);
    if !delta.is_finite() || delta == 0.0 {
        return 0;
    }
    let lines = if mouse.precise.unwrap_or(false) {
        delta / cell_height_css.max(1.0)
    } else {
        delta
    };
    let magnitude = lines.abs().round().clamp(1.0, f64::from(WHEEL_NOTCH_CAP)) as i32;
    if delta > 0.0 { magnitude } else { -magnitude }
}

pub(crate) fn plan(mouse: &MousePayload, tracking: bool, cell_height_css: f64, dpr: f64) -> Plan {
    let x = (mouse.x * dpr) as f32;
    let y = (mouse.y * dpr) as f32;
    let button = button_of(mouse.button);
    let left = button == Some(MouseButton::Left);
    let mut steps = Vec::new();
    let mut pointer = None;
    match mouse.action.as_str() {
        "down" => {
            pointer = Some((mouse.x, mouse.y));
            if !tracking && left {
                let clicks = isize::from(mouse.click_count.unwrap_or(1).max(1));
                steps.push(Step::Begin { x, y, clicks });
            }
            steps.push(Step::Forward {
                action: MouseAction::Press,
                button,
                x,
                y,
            });
        }
        "move" => {
            if tracking {
                steps.push(Step::Forward {
                    action: MouseAction::Motion,
                    button,
                    x,
                    y,
                });
            } else if left {
                steps.push(Step::Extend { x, y });
            }
        }
        "up" => {
            if !tracking && left {
                steps.push(Step::End);
            }
            steps.push(Step::Forward {
                action: MouseAction::Release,
                button,
                x,
                y,
            });
        }
        "scroll" => {
            let lines = wheel_lines(mouse, cell_height_css);
            if tracking {
                let wheel = if lines < 0 {
                    MouseButton::Four
                } else {
                    MouseButton::Five
                };
                for _ in 0..lines.unsigned_abs() {
                    steps.push(Step::Forward {
                        action: MouseAction::Press,
                        button: Some(wheel),
                        x,
                        y,
                    });
                }
            } else if lines != 0 {
                steps.push(Step::Scroll(lines));
            }
        }
        _ => {}
    }
    Plan {
        pointer,
        mods: mods_of(mouse),
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mouse(action: &str, button: Option<u8>) -> MousePayload {
        MousePayload {
            terminal_id: "t".to_owned(),
            action: action.to_owned(),
            button,
            click_count: Some(1),
            x: 10.0,
            y: 20.0,
            shift: false,
            control: false,
            option: false,
            command: false,
            delta_y: None,
            precise: None,
        }
    }

    #[test]
    fn gt4_a_press_on_a_plain_terminal_selects_and_hands_the_pointer_to_the_surface() {
        let plan = plan(&mouse("down", Some(0)), false, 16.0, 2.0);
        assert_eq!(plan.pointer, Some((10.0, 20.0)));
        assert_eq!(
            plan.steps,
            vec![
                Step::Begin {
                    x: 20.0,
                    y: 40.0,
                    clicks: 1
                },
                Step::Forward {
                    action: MouseAction::Press,
                    button: Some(MouseButton::Left),
                    x: 20.0,
                    y: 40.0
                },
            ]
        );
    }

    #[test]
    fn gt4_b_a_mouse_tracking_program_gets_the_report_and_no_selection() {
        let drag = plan(&mouse("move", Some(0)), true, 16.0, 1.0);
        assert_eq!(
            drag.steps,
            vec![Step::Forward {
                action: MouseAction::Motion,
                button: Some(MouseButton::Left),
                x: 10.0,
                y: 20.0
            }]
        );
        assert!(
            !plan(&mouse("down", Some(0)), true, 16.0, 1.0)
                .steps
                .iter()
                .any(|s| matches!(s, Step::Begin { .. }))
        );
        assert!(
            plan(&mouse("move", None), false, 16.0, 1.0)
                .steps
                .is_empty()
        );
    }

    #[test]
    fn gt4_c_a_precise_wheel_scrolls_by_cells_and_tracking_gets_wheel_buttons() {
        let mut wheel = mouse("scroll", None);
        wheel.delta_y = Some(-48.0);
        wheel.precise = Some(true);
        assert_eq!(plan(&wheel, false, 16.0, 1.0).steps, vec![Step::Scroll(-3)]);
        let tracked = plan(&wheel, true, 16.0, 1.0).steps;
        assert_eq!(tracked.len(), 3);
        assert!(tracked.iter().all(|s| matches!(
            s,
            Step::Forward {
                button: Some(MouseButton::Four),
                ..
            }
        )));
    }

    #[test]
    fn gt4_d_modifier_flags_map_to_the_encoder_bits() {
        let mut press = mouse("down", Some(2));
        press.shift = true;
        press.command = true;
        assert_eq!(
            plan(&press, true, 16.0, 1.0).mods,
            keys::GHOSTTY_MODS_SHIFT | keys::GHOSTTY_MODS_SUPER
        );
    }
}
