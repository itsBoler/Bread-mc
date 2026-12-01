//! Platform-neutral touch layout for the first playable build.
//!
//! Zones (screen fractions):
//! - left 42%: virtual movement joystick anchored at the first touch;
//! - right 58%: look drag (pointer delta accumulates until drained);
//! - bottom-right jump button (x > 78%, y > 72%).
//!
//! The layout is BREAD-defined; it is not a Bedrock parity claim. Android maps
//! its motion events onto these calls; tests exercise the same API headlessly.

/// Touch state for one screen size.
pub struct TouchInput {
    width: u32,
    height: u32,
    move_pointer: Option<MoveTouch>,
    look_pointer: Option<LookTouch>,
    jump_pointer: Option<i32>,
    movement: [f32; 2],
    look: [f32; 2],
    jump: bool,
    pending_break: bool,
    pending_place: bool,
    pending_slot: Option<usize>,
    break_pointer: Option<i32>,
    break_held: bool,
    craft_mode: bool,
    craft_tap: Option<(f32, f32)>,
    toggle_pending: bool,
}

#[derive(Clone, Copy, Debug)]
struct MoveTouch {
    id: i32,
    anchor: [f32; 2],
}

#[derive(Clone, Copy, Debug)]
struct LookTouch {
    id: i32,
    last: [f32; 2],
}

impl TouchInput {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            move_pointer: None,
            look_pointer: None,
            jump_pointer: None,
            movement: [0.0; 2],
            look: [0.0; 2],
            jump: false,
            pending_break: false,
            pending_place: false,
            pending_slot: None,
            break_pointer: None,
            break_held: false,
            craft_mode: false,
            craft_tap: None,
            toggle_pending: false,
        }
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn movement(&self) -> [f32; 2] {
        self.movement
    }

    pub fn jump(&self) -> bool {
        self.jump
    }

    /// Take accumulated look delta in pixels and reset it.
    pub fn take_look_delta(&mut self) -> [f32; 2] {
        std::mem::take(&mut self.look)
    }

    /// One-shot break action from a button press.
    pub fn take_break(&mut self) -> bool {
        std::mem::take(&mut self.pending_break)
    }

    /// Whether the break button is currently held (for break timing).
    pub fn break_held(&self) -> bool {
        self.break_held
    }

    /// One-shot place action from a button press.
    pub fn take_place(&mut self) -> bool {
        std::mem::take(&mut self.pending_place)
    }

    /// One-shot hotbar slot selection.
    pub fn take_slot(&mut self) -> Option<usize> {
        self.pending_slot.take()
    }

    fn jump_zone(&self, x: f32, y: f32) -> bool {
        x > self.width as f32 * 0.85 && y > self.height as f32 * 0.88
    }

    fn break_zone(&self, x: f32, y: f32) -> bool {
        x > self.width as f32 * 0.85
            && y > self.height as f32 * 0.78
            && y <= self.height as f32 * 0.87
    }

    fn place_zone(&self, x: f32, y: f32) -> bool {
        x > self.width as f32 * 0.85
            && y > self.height as f32 * 0.68
            && y <= self.height as f32 * 0.78
    }

    fn hotbar_slot(&self, x: f32, y: f32) -> Option<usize> {
        if y < self.height as f32 * 0.92 || y > self.height as f32 * 0.985 {
            return None;
        }
        let start = self.width as f32 * 0.25;
        let slot = (self.width as f32 * 0.056).max(1.0);
        let offset = x - start;
        if offset < 0.0 || offset >= slot * 9.0 {
            return None;
        }
        Some((offset / slot) as usize)
    }

    fn move_zone(&self, x: f32) -> bool {
        x < self.width as f32 * 0.42
    }

    pub fn set_craft_mode(&mut self, enabled: bool) {
        self.craft_mode = enabled;
        if !enabled {
            self.craft_tap = None;
        }
    }

    pub fn take_craft_toggle(&mut self) -> bool {
        std::mem::take(&mut self.toggle_pending)
    }

    pub fn take_craft_tap(&mut self) -> Option<(f32, f32)> {
        self.craft_tap.take()
    }

    pub fn down(&mut self, id: i32, x: f32, y: f32) {
        if !self.craft_mode && x > self.width as f32 * 0.90 && y < self.height as f32 * 0.10 {
            self.toggle_pending = true;
            return;
        }
        if self.craft_mode {
            self.craft_tap = Some((x / self.width as f32, y / self.height as f32));
            return;
        }
        if self.jump_zone(x, y) {
            self.jump_pointer = Some(id);
            self.jump = true;
        } else if self.break_zone(x, y) {
            self.pending_break = true;
            self.break_pointer = Some(id);
            self.break_held = true;
        } else if self.place_zone(x, y) {
            self.pending_place = true;
        } else if let Some(slot) = self.hotbar_slot(x, y) {
            self.pending_slot = Some(slot);
        } else if self.move_zone(x) {
            self.move_pointer = Some(MoveTouch { id, anchor: [x, y] });
            self.movement = [0.0; 2];
        } else {
            self.look_pointer = Some(LookTouch { id, last: [x, y] });
        }
    }

    pub fn move_pointer(&mut self, id: i32, x: f32, y: f32) {
        if let Some(mv) = self.move_pointer.as_mut().filter(|m| m.id == id) {
            let radius_x = (self.width as f32 * 0.12).max(1.0);
            let radius_y = (self.height as f32 * 0.12).max(1.0);
            let mut v = [(x - mv.anchor[0]) / radius_x, (mv.anchor[1] - y) / radius_y];
            let len = (v[0] * v[0] + v[1] * v[1]).sqrt();
            if len > 1.0 {
                v[0] /= len;
                v[1] /= len;
            }
            self.movement = v;
        }
        if let Some(look) = self.look_pointer.as_mut().filter(|l| l.id == id) {
            self.look[0] += x - look.last[0];
            self.look[1] += y - look.last[1];
            look.last = [x, y];
        }
    }

    pub fn up(&mut self, id: i32) {
        if self.jump_pointer == Some(id) {
            self.jump_pointer = None;
            self.jump = false;
        }
        if self.break_pointer == Some(id) {
            self.break_pointer = None;
            self.break_held = false;
        }
        if self.move_pointer.is_some_and(|m| m.id == id) {
            self.move_pointer = None;
            self.movement = [0.0; 2];
        }
        if self.look_pointer.is_some_and(|l| l.id == id) {
            self.look_pointer = None;
        }
    }

    pub fn cancel(&mut self) {
        *self = Self::new(self.width, self.height);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn left_zone_drives_movement_joystick() {
        let mut t = TouchInput::new(1000, 500);
        t.down(1, 100.0, 400.0);
        t.move_pointer(1, 100.0, 340.0);
        let m = t.movement();
        assert!(m[0].abs() < 1e-6, "vertical drag has no strafe");
        assert!((m[1] - 1.0).abs() < 1e-6, "upward drag moves forward");
        assert!(!t.jump());
    }

    #[test]
    fn right_zone_accumulates_look_until_drained() {
        let mut t = TouchInput::new(1000, 500);
        t.down(2, 700.0, 250.0);
        t.move_pointer(2, 730.0, 270.0);
        t.move_pointer(2, 740.0, 280.0);
        let delta = t.take_look_delta();
        assert!((delta[0] - 40.0).abs() < 1e-6);
        assert!((delta[1] - 30.0).abs() < 1e-6);
        assert_eq!(t.take_look_delta(), [0.0, 0.0]);
    }

    #[test]
    fn jump_button_press_and_release() {
        let mut t = TouchInput::new(1000, 500);
        t.down(3, 900.0, 450.0);
        assert!(t.jump());
        t.up(3);
        assert!(!t.jump());
    }

    #[test]
    fn action_buttons_and_hotbar_are_one_shot() {
        let mut t = TouchInput::new(1000, 500);
        t.down(4, 900.0, 410.0); // break marker
        assert!(t.take_break());
        assert!(!t.take_break());
        t.down(5, 900.0, 365.0); // place marker
        assert!(t.take_place());
        assert!(!t.take_place());
        t.up(4);
        assert!(!t.break_held(), "released break button");
        t.down(6, 484.0, 480.0); // fifth hotbar slot
        assert_eq!(t.take_slot(), Some(4));
        assert_eq!(t.take_slot(), None);
        assert!(!t.jump(), "action taps must not jump");
    }

    #[test]
    fn craft_toggle_and_panel_tap() {
        let mut t = TouchInput::new(1000, 500);
        t.down(8, 950.0, 20.0);
        assert!(t.take_craft_toggle());
        t.set_craft_mode(true);
        t.down(9, 400.0, 200.0);
        let (x, y) = t.take_craft_tap().unwrap();
        assert!((x - 0.4).abs() < 1e-6);
        assert!((y - 0.4).abs() < 1e-6);
        assert_eq!(t.movement(), [0.0, 0.0], "craft mode blocks movement");
    }

    #[test]
    fn break_button_tracks_hold_until_pointer_release() {
        let mut t = TouchInput::new(1000, 500);
        t.down(7, 900.0, 410.0);
        assert!(t.break_held());
        assert!(t.take_break());
        t.move_pointer(7, 900.0, 410.0);
        assert!(t.break_held());
        t.up(7);
        assert!(!t.break_held());
    }

    #[test]
    fn multi_touch_moves_and_looks_together() {
        let mut t = TouchInput::new(1000, 500);
        t.down(1, 100.0, 400.0);
        t.down(2, 700.0, 200.0);
        t.move_pointer(1, 100.0, 340.0);
        t.move_pointer(2, 720.0, 210.0);
        assert!((t.movement()[1] - 1.0).abs() < 1e-6);
        assert_eq!(t.take_look_delta(), [20.0, 10.0]);
        assert!(!t.jump());
    }

    #[test]
    fn releasing_a_pointer_clears_only_that_role() {
        let mut t = TouchInput::new(1000, 500);
        t.down(1, 100.0, 400.0);
        t.down(2, 700.0, 200.0);
        t.move_pointer(1, 50.0, 400.0);
        assert!(t.movement()[0] < 0.0);
        t.up(1);
        assert_eq!(t.movement(), [0.0, 0.0]);
        t.move_pointer(2, 750.0, 200.0);
        assert_eq!(t.take_look_delta(), [50.0, 0.0]);
    }

    #[test]
    fn cancel_clears_all_state() {
        let mut t = TouchInput::new(1000, 500);
        t.down(1, 100.0, 400.0);
        t.down(3, 900.0, 450.0);
        t.cancel();
        assert_eq!(t.movement(), [0.0, 0.0]);
        assert!(!t.jump());
        assert_eq!(t.take_look_delta(), [0.0, 0.0]);
    }
}
