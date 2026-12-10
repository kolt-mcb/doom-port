//! Keyboard input: doomgeneric's `I_GetEvent` (i_input.c), the event queue
//! of d_event.c, the key part of `G_Responder` and `G_BuildTiccmd`
//! (g_game.c) with the default key bindings of m_controls.c.

use crate::world::{TicCmd, BT_ATTACK, BT_CHANGE, BT_SPECIAL, BT_USE, BT_WEAPONSHIFT};

pub const EV_KEYDOWN: i32 = 0;
pub const EV_KEYUP: i32 = 1;

pub const KEY_RIGHTARROW: i32 = 0xae;
pub const KEY_LEFTARROW: i32 = 0xac;
pub const KEY_UPARROW: i32 = 0xad;
pub const KEY_DOWNARROW: i32 = 0xaf;
pub const KEY_STRAFE_L: i32 = 0xa0;
pub const KEY_STRAFE_R: i32 = 0xa1;
pub const KEY_USE: i32 = 0xa2;
pub const KEY_FIRE: i32 = 0xa3;
pub const KEY_ESCAPE: i32 = 27;
pub const KEY_ENTER: i32 = 13;
pub const KEY_TAB: i32 = 9;
pub const KEY_BACKSPACE: i32 = 0x7f;
pub const KEY_PAUSE: i32 = 0xff;
pub const KEY_EQUALS: i32 = 0x3d;
pub const KEY_MINUS: i32 = 0x2d;
pub const KEY_RSHIFT: i32 = 0x80 + 0x36;
pub const KEY_RALT: i32 = 0x80 + 0x38;
pub const KEY_F1: i32 = 0x80 + 0x3b;
pub const KEY_F12: i32 = 0x80 + 0x58;

pub const BTS_PAUSE: u8 = 1;
pub const BTS_SAVEGAME: u8 = 2;
pub const BTS_SAVESHIFT: u8 = 2;

const MAXEVENTS: usize = 64;
const SLOWTURNTICS: i32 = 6;
const FORWARDMOVE: [i32; 2] = [0x19, 0x32];
const SIDEMOVE: [i32; 2] = [0x18, 0x28];
const ANGLETURN: [i32; 3] = [640, 1280, 320];
const MAXPLMOVE: i32 = FORWARDMOVE[1];
const WEAPON_KEYS: [i32; 8] =
    [b'1' as i32, b'2' as i32, b'3' as i32, b'4' as i32, b'5' as i32, b'6' as i32, b'7' as i32, b'8' as i32];

/// `shiftxform` of i_input.c.
const SHIFTXFORM: [u8; 128] = *b"\0\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f !\"#$%&\"()*+<_>?)!@#$%^&*(::<+>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[!]\"_'ABCDEFGHIJKLMNOPQRSTUVWXYZ{|}~\x7f";

/// `event_t` (keyboard events only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Event {
    pub kind: i32,
    pub data1: i32,
    pub data2: i32,
}

/// The input state.
#[derive(Clone, Debug)]
pub struct Input {
    /// `shiftdown` of i_input.c.
    shiftdown: i32,
    /// d_event.c's queue.
    events: [Event; MAXEVENTS],
    eventhead: usize,
    eventtail: usize,
    /// `gamekeydown`.
    pub gamekeydown: [bool; 256],
    turnheld: i32,
    /// `sendpause`.
    pub sendpause: bool,
    /// `sendsave` and `savegameslot`.
    pub sendsave: bool,
    pub savegameslot: i32,
}

impl Default for Input {
    fn default() -> Self {
        Input {
            shiftdown: 0,
            events: [Event::default(); MAXEVENTS],
            eventhead: 0,
            eventtail: 0,
            gamekeydown: [false; 256],
            turnheld: 0,
            sendpause: false,
            sendsave: false,
            savegameslot: 0,
        }
    }
}

impl Input {
    /// `GetTypedChar`.
    fn typed_char(&self, key: u8) -> i32 {
        if self.shiftdown > 0 {
            i32::from(SHIFTXFORM.get(key as usize).copied().unwrap_or(0))
        } else {
            i32::from(key)
        }
    }

    /// `D_PostEvent`.
    pub fn post_event(&mut self, ev: Event) {
        self.events[self.eventhead] = ev;
        self.eventhead = (self.eventhead + 1) % MAXEVENTS;
    }

    /// `D_PopEvent`.
    pub fn pop_event(&mut self) -> Option<Event> {
        if self.eventtail == self.eventhead {
            return None;
        }
        let ev = self.events[self.eventtail];
        self.eventtail = (self.eventtail + 1) % MAXEVENTS;
        Some(ev)
    }

    /// `I_GetEvent`: posts the keys `next_key` gives, up to and including
    /// the first key release.
    pub fn get_event(&mut self, mut next_key: impl FnMut() -> Option<(bool, u8)>) {
        while let Some((pressed, key)) = next_key() {
            // UpdateShiftStatus
            if i32::from(key) == KEY_RSHIFT {
                self.shiftdown += if pressed { 1 } else { -1 };
            }
            if pressed {
                let ev = Event { kind: EV_KEYDOWN, data1: i32::from(key), data2: self.typed_char(key) };
                if ev.data1 != 0 {
                    self.post_event(ev);
                }
            } else {
                let ev = Event { kind: EV_KEYUP, data1: i32::from(key), data2: 0 };
                if ev.data1 != 0 {
                    self.post_event(ev);
                }
                break;
            }
        }
    }

    /// The end of `G_Responder` for a key event: returns whether it ate it.
    pub fn game_key(&mut self, ev: &Event) -> bool {
        match ev.kind {
            EV_KEYDOWN => {
                if ev.data1 == KEY_PAUSE {
                    self.sendpause = true;
                } else if (0..256).contains(&ev.data1) {
                    self.gamekeydown[ev.data1 as usize] = true;
                }
                true // eat key down events
            }
            EV_KEYUP => {
                if (0..256).contains(&ev.data1) {
                    self.gamekeydown[ev.data1 as usize] = false;
                }
                false // always let key up events filter down
            }
            _ => false,
        }
    }

    /// `G_BuildTiccmd` (keyboard only, no mouse or joystick events).
    pub fn build_ticcmd(&mut self) -> TicCmd {
        let mut cmd = TicCmd::default();
        let down = |k: i32| self.gamekeydown[k as usize];
        let strafe = down(KEY_RALT);
        let speed = usize::from(down(KEY_RSHIFT));
        let mut forward = 0;
        let mut side = 0;
        // use two stage accelerative turning on the keyboard and joystick
        if down(KEY_RIGHTARROW) || down(KEY_LEFTARROW) {
            self.turnheld += 1;
        } else {
            self.turnheld = 0;
        }
        let tspeed = if self.turnheld < SLOWTURNTICS { 2 } else { speed };
        let mut angleturn: i32 = 0;
        if strafe {
            if down(KEY_RIGHTARROW) {
                side += SIDEMOVE[speed];
            }
            if down(KEY_LEFTARROW) {
                side -= SIDEMOVE[speed];
            }
        } else {
            if down(KEY_RIGHTARROW) {
                angleturn -= ANGLETURN[tspeed];
            }
            if down(KEY_LEFTARROW) {
                angleturn += ANGLETURN[tspeed];
            }
        }
        if down(KEY_UPARROW) {
            forward += FORWARDMOVE[speed];
        }
        if down(KEY_DOWNARROW) {
            forward -= FORWARDMOVE[speed];
        }
        if down(KEY_STRAFE_L) {
            side -= SIDEMOVE[speed];
        }
        if down(KEY_STRAFE_R) {
            side += SIDEMOVE[speed];
        }
        // buttons
        if down(KEY_FIRE) {
            cmd.buttons |= BT_ATTACK;
        }
        if down(KEY_USE) {
            cmd.buttons |= BT_USE;
        }
        for (i, &k) in WEAPON_KEYS.iter().enumerate() {
            if down(k) {
                cmd.buttons |= BT_CHANGE;
                cmd.buttons |= (i as u8) << BT_WEAPONSHIFT;
                break;
            }
        }
        forward = forward.clamp(-MAXPLMOVE, MAXPLMOVE);
        side = side.clamp(-MAXPLMOVE, MAXPLMOVE);
        cmd.forwardmove = forward as i8;
        cmd.sidemove = side as i8;
        cmd.angleturn = angleturn as i16;
        if self.sendpause {
            self.sendpause = false;
            cmd.buttons = BT_SPECIAL | BTS_PAUSE;
        }
        if self.sendsave {
            self.sendsave = false;
            cmd.buttons = BT_SPECIAL | BTS_SAVEGAME | ((self.savegameslot as u8) << BTS_SAVESHIFT);
        }
        cmd
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_table() {
        assert_eq!(SHIFTXFORM[b'1' as usize], b'!');
        assert_eq!(SHIFTXFORM[b'a' as usize], b'A');
        assert_eq!(SHIFTXFORM[b'=' as usize], b'+');
        assert_eq!(SHIFTXFORM[127], 127);
    }

    #[test]
    fn keyup_ends_a_poll() {
        let mut inp = Input::default();
        let mut keys = vec![(true, b'a'), (false, b'a'), (true, b'b')].into_iter();
        inp.get_event(|| keys.next());
        assert_eq!(inp.pop_event().map(|e| e.data1), Some(i32::from(b'a')));
        assert_eq!(inp.pop_event().map(|e| e.kind), Some(EV_KEYUP));
        assert_eq!(inp.pop_event(), None);
    }
}
