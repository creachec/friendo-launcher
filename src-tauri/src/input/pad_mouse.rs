//! Mouse mode (Guide + Select): the controller drives the Windows mouse.
//!
//! Left stick moves the cursor (LT held = slow and precise), right stick scrolls,
//! A = left button (held, so it drags), B = right click, X = middle click,
//! LB / RB = back / forward (browsers, Explorer).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseOut {
    Move(i32, i32),
    Wheel(i32),
    HWheel(i32),
    Button(MouseButton, bool),
    /// A virtual key tapped once.
    Key(u16),
}

/// One XInput reading.
#[derive(Debug, Clone, Copy, Default)]
pub struct PadState {
    pub buttons: u16,
    pub left_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
}

/// Fastest cursor speed, in pixels per tick (~12 ms).
const MAX_SPEED: f32 = 24.0;
/// Speed factor with LT held.
const PRECISE: f32 = 0.3;
/// Wheel units per tick with the right stick all the way (120 = one notch).
const MAX_SCROLL: f32 = 22.0;
const LEFT_DEADZONE: f32 = 0.24;
const RIGHT_DEADZONE: f32 = 0.27;

const VK_BROWSER_BACK: u16 = 0xA6;
const VK_BROWSER_FORWARD: u16 = 0xA7;

const BUTTONS: [(u16, MouseButton); 3] = [
    (0x1000, MouseButton::Left),   // A
    (0x2000, MouseButton::Right),  // B
    (0x4000, MouseButton::Middle), // X
];
const KEYS: [(u16, u16); 2] = [(0x0100, VK_BROWSER_BACK), (0x0200, VK_BROWSER_FORWARD)];

/// 0..1 past the deadzone, squared for fine control near the centre.
pub fn stick_curve(value: i16, deadzone: f32) -> f32 {
    let v = (value as f32 / 32767.0).clamp(-1.0, 1.0);
    let mag = v.abs();
    if mag <= deadzone {
        return 0.0;
    }
    let n = (mag - deadzone) / (1.0 - deadzone);
    n * n * v.signum()
}

#[derive(Debug, Default)]
pub struct PadMouse {
    acc_x: f32,
    acc_y: f32,
    acc_wheel: f32,
    acc_hwheel: f32,
    prev_buttons: u16,
}

impl PadMouse {
    /// Starts from the buttons held now, so the press that turned it on does nothing.
    pub fn new(buttons_now: u16) -> Self {
        Self { prev_buttons: buttons_now, ..Self::default() }
    }

    pub fn tick(&mut self, pad: PadState) -> Vec<MouseOut> {
        let mut out = Vec::new();
        let speed = if pad.left_trigger >= 128 { MAX_SPEED * PRECISE } else { MAX_SPEED };
        self.acc_x += stick_curve(pad.lx, LEFT_DEADZONE) * speed;
        // Stick up is positive; screen Y grows downwards.
        self.acc_y -= stick_curve(pad.ly, LEFT_DEADZONE) * speed;
        let (dx, dy) = (self.acc_x.trunc() as i32, self.acc_y.trunc() as i32);
        if dx != 0 || dy != 0 {
            self.acc_x -= dx as f32;
            self.acc_y -= dy as f32;
            out.push(MouseOut::Move(dx, dy));
        }
        self.acc_wheel += stick_curve(pad.ry, RIGHT_DEADZONE) * MAX_SCROLL;
        self.acc_hwheel += stick_curve(pad.rx, RIGHT_DEADZONE) * MAX_SCROLL;
        let wheel = self.acc_wheel.trunc() as i32;
        if wheel != 0 {
            self.acc_wheel -= wheel as f32;
            out.push(MouseOut::Wheel(wheel));
        }
        let hwheel = self.acc_hwheel.trunc() as i32;
        if hwheel != 0 {
            self.acc_hwheel -= hwheel as f32;
            out.push(MouseOut::HWheel(hwheel));
        }
        let went_down = pad.buttons & !self.prev_buttons;
        let went_up = !pad.buttons & self.prev_buttons;
        for (bit, button) in BUTTONS {
            if went_down & bit != 0 {
                out.push(MouseOut::Button(button, true));
            }
            if went_up & bit != 0 {
                out.push(MouseOut::Button(button, false));
            }
        }
        for (bit, vk) in KEYS {
            if went_down & bit != 0 {
                out.push(MouseOut::Key(vk));
            }
        }
        self.prev_buttons = pad.buttons;
        out
    }

    /// Mouse mode off: lets go of any button still down.
    pub fn release(&mut self) -> Vec<MouseOut> {
        let out = BUTTONS
            .iter()
            .filter(|(bit, _)| self.prev_buttons & bit != 0)
            .map(|(_, b)| MouseOut::Button(*b, false))
            .collect();
        self.prev_buttons = 0;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deadzone_then_squared_curve() {
        assert_eq!(stick_curve(5000, LEFT_DEADZONE), 0.0);
        assert_eq!(stick_curve(32767, LEFT_DEADZONE), 1.0);
        assert_eq!(stick_curve(-32768, LEFT_DEADZONE), -1.0);
        let half = stick_curve(20000, LEFT_DEADZONE);
        assert!(half > 0.0 && half < 0.5);
    }

    #[test]
    fn left_stick_moves_and_up_is_up() {
        let mut m = PadMouse::new(0);
        let out = m.tick(PadState { lx: 32767, ly: 32767, ..PadState::default() });
        assert_eq!(out, vec![MouseOut::Move(24, -24)]);
        // LT: precise.
        let out = m.tick(PadState { lx: 32767, left_trigger: 255, ..PadState::default() });
        assert_eq!(out, vec![MouseOut::Move(7, 0)]);
    }

    #[test]
    fn slow_moves_add_up_instead_of_being_lost() {
        let mut m = PadMouse::new(0);
        let mut total = 0;
        for _ in 0..20 {
            for o in m.tick(PadState { lx: 12000, ..PadState::default() }) {
                if let MouseOut::Move(dx, _) = o {
                    total += dx;
                }
            }
        }
        assert!(total > 0, "a small tilt still moves the cursor");
    }

    #[test]
    fn right_stick_scrolls() {
        let mut m = PadMouse::new(0);
        assert_eq!(m.tick(PadState { ry: 32767, ..PadState::default() }), vec![MouseOut::Wheel(22)]);
        assert_eq!(m.tick(PadState { rx: -32768, ..PadState::default() }), vec![MouseOut::HWheel(-22)]);
    }

    #[test]
    fn a_holds_the_left_button_and_b_x_lb_rb_click() {
        let mut m = PadMouse::new(0);
        assert_eq!(m.tick(PadState { buttons: 0x1000, ..PadState::default() }), vec![MouseOut::Button(MouseButton::Left, true)]);
        assert!(m.tick(PadState { buttons: 0x1000, ..PadState::default() }).is_empty(), "held: drag");
        assert_eq!(m.tick(PadState::default()), vec![MouseOut::Button(MouseButton::Left, false)]);
        assert_eq!(
            m.tick(PadState { buttons: 0x2000 | 0x0100, ..PadState::default() }),
            vec![MouseOut::Button(MouseButton::Right, true), MouseOut::Key(VK_BROWSER_BACK)]
        );
    }

    #[test]
    fn the_press_that_turned_it_on_does_nothing_and_off_lets_go() {
        let mut m = PadMouse::new(0x1000);
        assert!(m.tick(PadState { buttons: 0x1000, ..PadState::default() }).is_empty());
        assert_eq!(m.release(), vec![MouseOut::Button(MouseButton::Left, false)]);
    }
}
