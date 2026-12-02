//! 入力。キーボード・マウス（kargui の Surface から）とゲームパッド（gilrs）をまとめ、
//! ゲームが使う「行動」に直す。どちらで遊んでも同じように動く。
//!
//! パッドのデッドゾーンは「スケール付き放射状」（Josh Sutphin）: 半径 0.18 以下は 0、
//! それより外は 0..1 に引き延ばす。斜めでも速さが変わらず、ゆっくり倒すと細かく動ける。

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Replay, Ticks};
use gilrs::{Axis, Button, EventType, Gilrs};
use kargui::{Key, PointerButton, SurfaceEvent};

const DEADZONE: f32 = 0.18;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    Keyboard,
    Pad,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct PadState {
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub lt: f32,
    pub rt: f32,
}

pub struct Input {
    pub keys: HashSet<Key>,
    pub pressed: Vec<Key>,
    pub typed: Vec<String>,
    pub mouse: (f32, f32),
    pub mouse_down: [bool; 3],
    pub mouse_pressed: [bool; 3],
    pub mouse_released: [bool; 3],
    pub wheel: f32,
    pub shift: bool,
    pub gilrs: Option<Gilrs>,
    pub pad: Option<gilrs::GamepadId>,
    pub pad_state: PadState,
    pub pad_down: HashSet<Button>,
    pub pad_pressed: Vec<Button>,
    pub device: Device,
    effects: Vec<(gilrs::ff::Effect, Instant)>,
    pub rumble_on: bool,
    pub focused: bool,
}

/// 放射状のデッドゾーン。
pub fn radial(x: f32, y: f32, d: f32) -> (f32, f32) {
    let m = (x * x + y * y).sqrt();
    if m < d {
        return (0.0, 0.0);
    }
    let k = ((m - d) / (1.0 - d)).min(1.0) / m;
    (x * k, y * k)
}

impl Input {
    pub fn new() -> Input {
        let gilrs = Gilrs::new().map_err(|e| eprintln!("ゲームパッドが使えない: {e}")).ok();
        let pad = gilrs.as_ref().and_then(|g| g.gamepads().next().map(|(id, _)| id));
        Input {
            keys: HashSet::new(),
            pressed: Vec::new(),
            typed: Vec::new(),
            mouse: (320.0, 180.0),
            mouse_down: [false; 3],
            mouse_pressed: [false; 3],
            mouse_released: [false; 3],
            wheel: 0.0,
            shift: false,
            gilrs,
            pad,
            pad_state: PadState::default(),
            pad_down: HashSet::new(),
            pad_pressed: Vec::new(),
            device: Device::Keyboard,
            effects: Vec::new(),
            rumble_on: true,
            focused: true,
        }
    }

    /// フレームの始めに呼ぶ。`to_canvas` は窓の座標 → 640×360 の座標。
    pub fn begin(&mut self, events: &[SurfaceEvent], to_canvas: impl Fn(f32, f32) -> (f32, f32)) {
        self.pressed.clear();
        self.typed.clear();
        self.mouse_pressed = [false; 3];
        self.mouse_released = [false; 3];
        self.wheel = 0.0;
        self.pad_pressed.clear();
        for e in events {
            match e {
                SurfaceEvent::KeyDown { key, text, repeat, mods, .. } => {
                    self.shift = mods.shift;
                    if let Some(k) = key {
                        if !repeat {
                            self.pressed.push(*k);
                        }
                        self.keys.insert(*k);
                    }
                    if !text.is_empty() {
                        self.typed.push(text.clone());
                    }
                    self.device = Device::Keyboard;
                }
                SurfaceEvent::KeyUp { key, mods, .. } => {
                    self.shift = mods.shift;
                    if let Some(k) = key {
                        self.keys.remove(k);
                    }
                }
                SurfaceEvent::PointerMove { x, y, .. } => {
                    self.mouse = to_canvas(*x, *y);
                    self.device = Device::Keyboard;
                }
                SurfaceEvent::PointerDown { x, y, button, .. } => {
                    self.mouse = to_canvas(*x, *y);
                    if let Some(i) = btn(*button) {
                        self.mouse_down[i] = true;
                        self.mouse_pressed[i] = true;
                    }
                    self.device = Device::Keyboard;
                }
                SurfaceEvent::PointerUp { x, y, button, .. } => {
                    self.mouse = to_canvas(*x, *y);
                    if let Some(i) = btn(*button) {
                        self.mouse_down[i] = false;
                        self.mouse_released[i] = true;
                    }
                }
                SurfaceEvent::Wheel { dy, notches, .. } => {
                    self.wheel += notches.map(|n| n.1).unwrap_or(dy / 40.0);
                }
                SurfaceEvent::FocusOut => {
                    // 焦点を失ったら押しっぱなしを解く（キーが戻らない事故を防ぐ）
                    self.keys.clear();
                    self.mouse_down = [false; 3];
                    self.focused = false;
                }
                SurfaceEvent::FocusIn => self.focused = true,
                SurfaceEvent::ImeCommit { text } => self.typed.push(text.clone()),
                _ => {}
            }
        }
        self.poll_pad();
        self.effects.retain(|(_, t)| *t > Instant::now());
    }

    fn poll_pad(&mut self) {
        let Some(g) = self.gilrs.as_mut() else { return };
        while let Some(ev) = g.next_event() {
            match ev.event {
                EventType::Connected => {
                    if self.pad.is_none() {
                        self.pad = Some(ev.id);
                    }
                }
                EventType::Disconnected => {
                    if self.pad == Some(ev.id) {
                        self.pad = g.gamepads().map(|(id, _)| id).find(|id| *id != ev.id);
                        self.pad_down.clear();
                    }
                }
                EventType::ButtonPressed(b, _) => {
                    self.pad = Some(ev.id);
                    self.pad_down.insert(b);
                    self.pad_pressed.push(b);
                    self.device = Device::Pad;
                }
                EventType::ButtonReleased(b, _) => {
                    self.pad_down.remove(&b);
                }
                EventType::AxisChanged(_, v, _) => {
                    if v.abs() > 0.5 {
                        self.pad = Some(ev.id);
                        self.device = Device::Pad;
                    }
                }
                _ => {}
            }
        }
        if let Some(id) = self.pad
            && let Some(gp) = g.connected_gamepad(id)
        {
            let (lx, ly) = radial(gp.value(Axis::LeftStickX), -gp.value(Axis::LeftStickY), DEADZONE);
            let (rx, ry) = radial(gp.value(Axis::RightStickX), -gp.value(Axis::RightStickY), DEADZONE);
            let trig = |b: Button| gp.button_data(b).map(|d| d.value()).unwrap_or(0.0);
            self.pad_state = PadState { lx, ly, rx, ry, lt: trig(Button::LeftTrigger2), rt: trig(Button::RightTrigger2) };
            // D パッドが軸で来るパッドもある
            let (dx, dy) = (gp.value(Axis::DPadX), gp.value(Axis::DPadY));
            for (cond, b) in [(dx > 0.5, Button::DPadRight), (dx < -0.5, Button::DPadLeft), (dy > 0.5, Button::DPadUp), (dy < -0.5, Button::DPadDown)] {
                if cond && !self.pad_down.contains(&b) {
                    self.pad_down.insert(b);
                    self.pad_pressed.push(b);
                } else if !cond && self.pad_down.contains(&b) && gp.button_data(b).is_none_or(|d| d.value() < 0.5) {
                    self.pad_down.remove(&b);
                }
            }
        } else {
            self.pad_state = PadState::default();
        }
    }

    pub fn key(&self, k: Key) -> bool {
        self.keys.contains(&k)
    }
    pub fn key_pressed(&self, k: Key) -> bool {
        self.pressed.contains(&k)
    }
    pub fn pad(&self, b: Button) -> bool {
        self.pad_down.contains(&b)
    }
    pub fn pad_pressed(&self, b: Button) -> bool {
        self.pad_pressed.contains(&b)
    }

    /// 振動。`strong` は低い音のモーター（重い）、`weak` は高い音のモーター（軽い）。0..1。
    pub fn rumble(&mut self, strong: f32, weak: f32, ms: u32) {
        if !self.rumble_on {
            return;
        }
        let (Some(g), Some(id)) = (self.gilrs.as_mut(), self.pad) else { return };
        if !g.connected_gamepad(id).is_some_and(|p| p.is_ff_supported()) {
            return;
        }
        let mut b = EffectBuilder::new();
        let replay = Replay { play_for: Ticks::from_ms(ms), ..Default::default() };
        if strong > 0.0 {
            b.add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: (strong.min(1.0) * 65535.0) as u16 }, scheduling: replay, envelope: Default::default() });
        }
        if weak > 0.0 {
            b.add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: (weak.min(1.0) * 65535.0) as u16 }, scheduling: replay, envelope: Default::default() });
        }
        if let Ok(e) = b.gamepads(&[id]).finish(g) {
            let _ = e.play();
            self.effects.push((e, Instant::now() + Duration::from_millis(ms as u64 + 50)));
        }
    }

}

fn btn(b: PointerButton) -> Option<usize> {
    match b {
        PointerButton::Left => Some(0),
        PointerButton::Right => Some(1),
        PointerButton::Middle => Some(2),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::radial;

    #[test]
    fn radial_deadzone_is_zero_inside_and_full_at_edge() {
        assert_eq!(radial(0.1, 0.1, 0.18), (0.0, 0.0));
        let (x, y) = radial(1.0, 0.0, 0.18);
        assert!((x - 1.0).abs() < 1e-5 && y == 0.0);
        // 斜めに倒しても長さは 1 を超えない
        let (x, y) = radial(0.9, 0.9, 0.18);
        assert!((x * x + y * y).sqrt() <= 1.0001);
    }
}
