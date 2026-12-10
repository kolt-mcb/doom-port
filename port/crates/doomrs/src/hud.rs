//! The heads-up display: hu_stuff.c and hu_lib.c in single player, the
//! message line at the top of the screen. (The chat line is never on, and
//! the level title is only drawn with the automap.)

use crate::stbar::Patch;
use crate::video::SCREENWIDTH;
use crate::wad::{Wad, WadError};
use crate::world::World;

const HU_FONTSTART: u8 = b'!';
const HU_FONTEND: u8 = b'_';
const HU_MAXLINELENGTH: usize = 80;
const HU_MSGTIMEOUT: i32 = 4 * 35;

/// `mapnames` of hu_stuff.c (Doom).
const MAPNAMES: [&str; 45] = [
    "E1M1: Hangar",
    "E1M2: Nuclear Plant",
    "E1M3: Toxin Refinery",
    "E1M4: Command Control",
    "E1M5: Phobos Lab",
    "E1M6: Central Processing",
    "E1M7: Computer Station",
    "E1M8: Phobos Anomaly",
    "E1M9: Military Base",
    "E2M1: Deimos Anomaly",
    "E2M2: Containment Area",
    "E2M3: Refinery",
    "E2M4: Deimos Lab",
    "E2M5: Command Center",
    "E2M6: Halls of the Damned",
    "E2M7: Spawning Vats",
    "E2M8: Tower of Babel",
    "E2M9: Fortress of Mystery",
    "E3M1: Hell Keep",
    "E3M2: Slough of Despair",
    "E3M3: Pandemonium",
    "E3M4: House of Pain",
    "E3M5: Unholy Cathedral",
    "E3M6: Mt. Erebus",
    "E3M7: Limbo",
    "E3M8: Dis",
    "E3M9: Warrens",
    "E4M1: Hell Beneath",
    "E4M2: Perfect Hatred",
    "E4M3: Sever The Wicked",
    "E4M4: Unruly Evil",
    "E4M5: They Will Repent",
    "E4M6: Against Thee Wickedly",
    "E4M7: And Hell Followed",
    "E4M8: Unto The Cruel",
    "E4M9: Fear",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
    "NEWLEVEL",
];
/// `mapnames_commercial` (Doom II, Plutonia, TNT).
const MAPNAMES_COMMERCIAL: [&str; 96] = [
    "level 1: entryway",
    "level 2: underhalls",
    "level 3: the gantlet",
    "level 4: the focus",
    "level 5: the waste tunnels",
    "level 6: the crusher",
    "level 7: dead simple",
    "level 8: tricks and traps",
    "level 9: the pit",
    "level 10: refueling base",
    "level 11: 'o' of destruction!",
    "level 12: the factory",
    "level 13: downtown",
    "level 14: the inmost dens",
    "level 15: industrial zone",
    "level 16: suburbs",
    "level 17: tenements",
    "level 18: the courtyard",
    "level 19: the citadel",
    "level 20: gotcha!",
    "level 21: nirvana",
    "level 22: the catacombs",
    "level 23: barrels o' fun",
    "level 24: the chasm",
    "level 25: bloodfalls",
    "level 26: the abandoned mines",
    "level 27: monster condo",
    "level 28: the spirit world",
    "level 29: the living end",
    "level 30: icon of sin",
    "level 31: wolfenstein",
    "level 32: grosse",
    "level 1: congo",
    "level 2: well of souls",
    "level 3: aztec",
    "level 4: caged",
    "level 5: ghost town",
    "level 6: baron's lair",
    "level 7: caughtyard",
    "level 8: realm",
    "level 9: abattoire",
    "level 10: onslaught",
    "level 11: hunted",
    "level 12: speed",
    "level 13: the crypt",
    "level 14: genesis",
    "level 15: the twilight",
    "level 16: the omen",
    "level 17: compound",
    "level 18: neurosphere",
    "level 19: nme",
    "level 20: the death domain",
    "level 21: slayer",
    "level 22: impossible mission",
    "level 23: tombstone",
    "level 24: the final frontier",
    "level 25: the temple of darkness",
    "level 26: bunker",
    "level 27: anti-christ",
    "level 28: the sewers",
    "level 29: odyssey of noises",
    "level 30: the gateway of hell",
    "level 31: cyberden",
    "level 32: go 2 it",
    "level 1: system control",
    "level 2: human bbq",
    "level 3: power control",
    "level 4: wormhole",
    "level 5: hanger",
    "level 6: open season",
    "level 7: prison",
    "level 8: metal",
    "level 9: stronghold",
    "level 10: redemption",
    "level 11: storage facility",
    "level 12: crater",
    "level 13: nukage processing",
    "level 14: steel works",
    "level 15: dead zone",
    "level 16: deepest reaches",
    "level 17: processing area",
    "level 18: mill",
    "level 19: shipping/respawning",
    "level 20: central processing",
    "level 21: administration center",
    "level 22: habitat",
    "level 23: lunar mining project",
    "level 24: quarry",
    "level 25: baron's den",
    "level 26: ballistyx",
    "level 27: mount pain",
    "level 28: heck",
    "level 29: river styx",
    "level 30: last call",
    "level 31: pharaoh",
    "level 32: caribbean",
];

/// `hu_textline_t`.
#[derive(Clone, Debug, Default)]
struct TextLine {
    x: i32,
    y: i32,
    l: Vec<u8>,
    needsupdate: i32,
}

impl TextLine {
    /// `HUlib_clearTextLine`.
    fn clear(&mut self) {
        self.l.clear();
        self.needsupdate = 1;
    }

    /// `HUlib_addCharToTextLine`.
    fn add_char(&mut self, ch: u8) -> bool {
        if self.l.len() == HU_MAXLINELENGTH {
            false
        } else {
            self.l.push(ch);
            self.needsupdate = 4;
            true
        }
    }

    /// `HUlib_drawTextLine` without the cursor.
    fn draw(&self, screen: &mut [u8], font: &[Patch]) -> Result<(), WadError> {
        let mut x = self.x;
        for &ch in &self.l {
            let c = ch.to_ascii_uppercase();
            if c != b' ' && (HU_FONTSTART..=b'_').contains(&c) {
                let f = &font[(c - HU_FONTSTART) as usize];
                let w = f.width();
                if x + w > SCREENWIDTH as i32 {
                    break;
                }
                f.draw(screen, x, self.y)?;
                x += w;
            } else {
                x += 4;
                if x >= SCREENWIDTH as i32 {
                    break;
                }
            }
        }
        Ok(())
    }

    /// `HUlib_eraseTextLine`: `erase_rows(y, lh)` erases the line's rows
    /// around the view (it does nothing when the automap is up or the view
    /// is as wide as the screen).
    fn erase(&mut self, font: &[Patch], erase_rows: &mut dyn FnMut(i32, i32)) {
        if self.needsupdate != 0 {
            erase_rows(self.y, font[0].height() + 1);
            self.needsupdate -= 1;
        }
    }
}

/// The HUD's state.
#[derive(Clone, Debug)]
pub struct Hud {
    font: Vec<Patch>,
    /// `w_message` (one line).
    message: TextLine,
    message_laston: bool,
    /// `w_title` (drawn with the automap) and `w_chat`'s line.
    title: TextLine,
    chat: TextLine,
    chat_laston: bool,
    message_on: bool,
    message_dontfuckwithme: bool,
    message_nottobefuckedwith: bool,
    message_counter: i32,
    headsupactive: bool,
    /// `showMessages` (the default config: on).
    pub show_messages: bool,
}

impl Hud {
    /// `HU_Init`.
    pub fn init(wad: &mut Wad) -> Result<Hud, WadError> {
        let mut font = Vec::new();
        for j in HU_FONTSTART..=HU_FONTEND {
            font.push(Patch::load(wad, format!("STCFN{j:03}").as_bytes())?);
        }
        Ok(Hud {
            font,
            message: TextLine::default(),
            message_laston: true,
            title: TextLine::default(),
            chat: TextLine::default(),
            chat_laston: true,
            message_on: false,
            message_dontfuckwithme: false,
            message_nottobefuckedwith: false,
            message_counter: 0,
            headsupactive: false,
            show_messages: true,
        })
    }

    /// `message_dontfuckwithme = true` (M_ChangeMessages).
    pub fn dont_mess(&mut self) {
        self.message_dontfuckwithme = true;
    }

    /// `hu_font`.
    pub fn font(&self) -> &[Patch] {
        &self.font
    }

    /// `HU_Start`.
    pub fn start(&mut self, w: &World) {
        self.message_on = false;
        self.message_dontfuckwithme = false;
        self.message_nottobefuckedwith = false;
        // HUlib_initSText(&w_message, HU_MSGX, HU_MSGY, 1, ...)
        self.message_laston = true;
        self.message = TextLine { x: 0, y: 0, l: Vec::new(), needsupdate: 1 };
        let h = self.font[0].height();
        self.title = TextLine { x: 0, y: 167 - h, l: Vec::new(), needsupdate: 1 };
        let name = if w.gamemode == crate::world::GameMode::Commercial {
            MAPNAMES_COMMERCIAL.get((w.gamemap - 1) as usize)
        } else {
            MAPNAMES.get(((w.gameepisode - 1) * 9 + w.gamemap - 1) as usize)
        };
        for &c in name.copied().unwrap_or("").as_bytes() {
            self.title.add_char(c);
        }
        // HUlib_initIText(&w_chat, HU_INPUTX, HU_INPUTY, ...)
        self.chat = TextLine { x: 0, y: h + 1, l: Vec::new(), needsupdate: 1 };
        self.chat_laston = true;
        self.headsupactive = true;
    }

    /// `HU_Ticker`: takes the console player's message.
    pub fn ticker(&mut self, w: &mut World) {
        // tick down message counter if message is up
        if self.message_counter != 0 {
            self.message_counter -= 1;
            if self.message_counter == 0 {
                self.message_on = false;
                self.message_nottobefuckedwith = false;
            }
        }
        if self.show_messages || self.message_dontfuckwithme {
            let cp = w.consoleplayer;
            // display message if necessary
            if w.players[cp].message.is_some() && (!self.message_nottobefuckedwith || self.message_dontfuckwithme) {
                let msg = w.players[cp].message.take().unwrap_or_default();
                // HUlib_addMessageToSText: HUlib_addLineToSText, then the
                // characters.
                self.message.clear();
                self.message.needsupdate = 4;
                for &c in msg.as_bytes() {
                    self.message.add_char(c);
                }
                self.message_on = true;
                self.message_counter = HU_MSGTIMEOUT;
                self.message_nottobefuckedwith = self.message_dontfuckwithme;
                self.message_dontfuckwithme = false;
            }
        }
        if w.netgame {
            w.missing("HU_Ticker: chat in a net game");
        }
    }

    /// `HU_Erase` (the chat line and the title are never drawn here).
    pub fn erase(&mut self, erase_rows: &mut dyn FnMut(i32, i32)) {
        // HUlib_eraseSText
        if self.message_laston && !self.message_on {
            self.message.needsupdate = 4;
        }
        self.message.erase(&self.font, erase_rows);
        self.message_laston = self.message_on;
        // HUlib_eraseIText (chat is never on)
        if self.chat_laston {
            self.chat.needsupdate = 4;
        }
        self.chat.erase(&self.font, erase_rows);
        self.chat_laston = false;
        self.title.erase(&self.font, erase_rows);
    }

    /// `HU_Responder` (single player). Returns whether it ate the key.
    pub fn responder(&mut self, ev: &crate::input::Event) -> bool {
        use crate::input::{EV_KEYDOWN, KEY_ENTER, KEY_RALT, KEY_RSHIFT};
        if ev.data1 == KEY_RSHIFT || ev.data1 == KEY_RALT {
            return false;
        }
        if ev.kind != EV_KEYDOWN {
            return false;
        }
        if ev.data1 == KEY_ENTER {
            // key_message_refresh
            self.message_on = true;
            self.message_counter = HU_MSGTIMEOUT;
            return true;
        }
        false
    }

    /// `HU_Drawer`.
    pub fn drawer(&self, screen: &mut [u8], automapactive: bool) -> Result<(), WadError> {
        if self.message_on {
            self.message.draw(screen, &self.font)?;
        }
        if automapactive {
            self.title.draw(screen, &self.font)?;
        }
        Ok(())
    }
}
