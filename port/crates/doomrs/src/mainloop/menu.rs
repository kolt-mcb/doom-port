//! The menus (m_menu.c): every menu, the messages and their y/n prompts,
//! save and load slots, quicksave and quickload, the function keys, gamma,
//! volume and quit.

use super::{MainLoop, GS_LEVEL};
use crate::game::Game;
use crate::input::{Event, EV_KEYDOWN, KEY_BACKSPACE, KEY_ENTER, KEY_ESCAPE, KEY_F1, KEY_PAUSE};
use crate::saveg;
use crate::sounds;
use crate::stbar::Patch;
use crate::wad::WadError;
use crate::world::{GameMode, GameVersion, SoundOrigin};

const SKULLXOFF: i32 = -32;
const LINEHEIGHT: i32 = 16;
const HU_FONTSTART: i32 = b'!' as i32;
const HU_FONTSIZE: i32 = (b'_' - b'!') as i32 + 1;
const SAVESTRINGSIZE: usize = saveg::SAVESTRINGSIZE;

const KEY_F2: i32 = KEY_F1 + 1;
const KEY_F3: i32 = KEY_F1 + 2;
const KEY_F4: i32 = KEY_F1 + 3;
const KEY_F5: i32 = KEY_F1 + 4;
const KEY_F6: i32 = KEY_F1 + 5;
const KEY_F7: i32 = KEY_F1 + 6;
const KEY_F8: i32 = KEY_F1 + 7;
const KEY_F9: i32 = KEY_F1 + 8;
const KEY_F10: i32 = KEY_F1 + 9;
const KEY_F11: i32 = 0x80 + 0x57;
const KEY_CAPSLOCK: i32 = 0x80 + 0x3a;
const KEY_NUMLOCK: i32 = 0x80 + 0x45;
const KEY_SCRLCK: i32 = 0x80 + 0x46;
const KEY_UPARROW: i32 = 0xad;
const KEY_DOWNARROW: i32 = 0xaf;
const KEY_LEFTARROW: i32 = 0xac;
const KEY_RIGHTARROW: i32 = 0xae;
const KEY_EQUALS: i32 = 0x3d;
const KEY_MINUS: i32 = 0x2d;
const CONFIRM: i32 = b'y' as i32;
const ABORT: i32 = b'n' as i32;

const PRESSKEY: &str = "press a key.";
const PRESSYN: &str = "press y or n.";
const EMPTYSTRING: &[u8] = b"empty slot";
const GAMMAMSG: [&str; 5] = [
    "Gamma correction OFF",
    "Gamma correction level 1",
    "Gamma correction level 2",
    "Gamma correction level 3",
    "Gamma correction level 4",
];
const DOOM1_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "please don't leave, there's more\ndemons to toast!",
    "let's beat it -- this is turning\ninto a bloodbath!",
    "i wouldn't leave if i were you.\ndos is much worse.",
    "you're trying to say you like dos\nbetter than me, right?",
    "don't leave yet -- there's a\ndemon around that corner!",
    "ya know, next time you come in here\ni'm gonna toast ya.",
    "go ahead and leave. see if i care.",
];
const DOOM2_ENDMSG: [&str; 8] = [
    "are you sure you want to\nquit this great game?",
    "you want to quit?\nthen, thou hast lost an eighth!",
    "don't go now, there's a \ndimensional shambler waiting\nat the dos prompt!",
    "get outta here and go back\nto your boring programs.",
    "if i were your boss, i'd \n deathmatch ya in a minute!",
    "look, bud. you leave now\nand you forfeit your body count!",
    "just leave. when you come\nback, i'll be waiting with a bat.",
    "you're lucky i don't smack\nyou for thinking about leaving.",
];
const QUITSOUNDS: [i32; 8] = [
    sounds::SFX_PLDETH,
    sounds::SFX_DMPAIN,
    sounds::SFX_POPAIN,
    sounds::SFX_SLOP,
    sounds::SFX_TELEPT,
    sounds::SFX_POSIT1,
    sounds::SFX_POSIT3,
    sounds::SFX_SGTATK,
];
const QUITSOUNDS2: [i32; 8] = [
    sounds::SFX_VILACT,
    sounds::SFX_GETPOW,
    sounds::SFX_BOSCUB,
    sounds::SFX_SLOP,
    sounds::SFX_SKESWG,
    sounds::SFX_KNTDTH,
    sounds::SFX_BSPACT,
    sounds::SFX_SGTATK,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuId {
    Main,
    Episode,
    NewGame,
    Options,
    Read1,
    Read2,
    Sound,
    Load,
    Save,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Routine {
    None,
    NewGame,
    Options,
    LoadGame,
    SaveGame,
    ReadThis,
    QuitDoom,
    Episode,
    ChooseSkill,
    EndGame,
    ChangeMessages,
    ChangeDetail,
    SizeDisplay,
    ChangeSensitivity,
    Sound,
    ReadThis2,
    FinishReadThis,
    SfxVol,
    MusicVol,
    LoadSelect,
    SaveSelect,
}

/// What `messageRoutine` points at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MsgRoutine {
    None,
    QuickSave,
    QuickLoad,
    VerifyNightmare,
    EndGame,
    Quit,
}

/// `menuitem_t`.
#[derive(Clone, Copy, Debug)]
struct Item {
    status: i16,
    name: &'static [u8],
    routine: Routine,
    alpha: u8,
}

const fn it(status: i16, name: &'static [u8], routine: Routine, alpha: u8) -> Item {
    Item { status, name, routine, alpha }
}

/// `menu_t`.
#[derive(Clone, Debug)]
struct MenuDef {
    numitems: i16,
    prev: Option<MenuId>,
    items: Vec<Item>,
    x: i16,
    y: i16,
    last_on: i16,
}

/// The menus' state (m_menu.c statics).
#[derive(Clone, Debug)]
pub struct Menu {
    defs: Vec<MenuDef>,
    /// `menuactive`.
    pub active: bool,
    current: MenuId,
    item_on: i16,
    skull_anim_counter: i16,
    which_skull: i16,
    message_to_print: bool,
    message: Vec<u8>,
    message_last_menu_active: bool,
    message_needs_input: bool,
    message_routine: MsgRoutine,
    save_string_enter: bool,
    save_slot: usize,
    save_char_index: usize,
    save_old_string: Vec<u8>,
    savegamestrings: Vec<Vec<u8>>,
    quick_save_slot: i32,
    epi: i32,
    /// `inhelpscreens`.
    pub inhelpscreens: bool,
    screen_size: i32,
    mouse_sensitivity: i32,
    /// `sfxVolume`, `musicVolume` (0..15).
    sfx_volume: i32,
    music_volume: i32,
    /// `showMessages`.
    show_messages: i32,
    /// `detailLevel`.
    detail_level: i32,
}

impl Default for Menu {
    fn default() -> Self {
        use Routine as R;
        let def = |numitems: usize, prev, items: Vec<Item>, x, y, last_on| MenuDef {
            numitems: numitems as i16,
            prev,
            items,
            x,
            y,
            last_on,
        };
        let defs = vec![
            def(
                6,
                None,
                vec![
                    it(1, b"M_NGAME", R::NewGame, b'n'),
                    it(1, b"M_OPTION", R::Options, b'o'),
                    it(1, b"M_LOADG", R::LoadGame, b'l'),
                    it(1, b"M_SAVEG", R::SaveGame, b's'),
                    it(1, b"M_RDTHIS", R::ReadThis, b'r'),
                    it(1, b"M_QUITG", R::QuitDoom, b'q'),
                ],
                97,
                64,
                0,
            ),
            def(
                4,
                Some(MenuId::Main),
                vec![
                    it(1, b"M_EPI1", R::Episode, b'k'),
                    it(1, b"M_EPI2", R::Episode, b't'),
                    it(1, b"M_EPI3", R::Episode, b'i'),
                    it(1, b"M_EPI4", R::Episode, b't'),
                ],
                48,
                63,
                0,
            ),
            def(
                5,
                Some(MenuId::Episode),
                vec![
                    it(1, b"M_JKILL", R::ChooseSkill, b'i'),
                    it(1, b"M_ROUGH", R::ChooseSkill, b'h'),
                    it(1, b"M_HURT", R::ChooseSkill, b'h'),
                    it(1, b"M_ULTRA", R::ChooseSkill, b'u'),
                    it(1, b"M_NMARE", R::ChooseSkill, b'n'),
                ],
                48,
                63,
                2,
            ),
            def(
                8,
                Some(MenuId::Main),
                vec![
                    it(1, b"M_ENDGAM", R::EndGame, b'e'),
                    it(1, b"M_MESSG", R::ChangeMessages, b'm'),
                    it(1, b"M_DETAIL", R::ChangeDetail, b'g'),
                    it(2, b"M_SCRNSZ", R::SizeDisplay, b's'),
                    it(-1, b"", R::None, 0),
                    it(2, b"M_MSENS", R::ChangeSensitivity, b'm'),
                    it(-1, b"", R::None, 0),
                    it(1, b"M_SVOL", R::Sound, b's'),
                ],
                60,
                37,
                0,
            ),
            def(1, Some(MenuId::Main), vec![it(1, b"", R::ReadThis2, 0)], 280, 185, 0),
            def(1, Some(MenuId::Read1), vec![it(1, b"", R::FinishReadThis, 0)], 330, 175, 0),
            def(
                4,
                Some(MenuId::Options),
                vec![
                    it(2, b"M_SFXVOL", R::SfxVol, b's'),
                    it(-1, b"", R::None, 0),
                    it(2, b"M_MUSVOL", R::MusicVol, b'm'),
                    it(-1, b"", R::None, 0),
                ],
                80,
                64,
                0,
            ),
            def(6, Some(MenuId::Main), (b'1'..=b'6').map(|c| it(1, b"", R::LoadSelect, c)).collect(), 80, 54, 0),
            def(6, Some(MenuId::Main), (b'1'..=b'6').map(|c| it(1, b"", R::SaveSelect, c)).collect(), 80, 54, 0),
        ];
        Menu {
            defs,
            active: false,
            current: MenuId::Main,
            item_on: 0,
            skull_anim_counter: 10,
            which_skull: 0,
            message_to_print: false,
            message: Vec::new(),
            message_last_menu_active: false,
            message_needs_input: false,
            message_routine: MsgRoutine::None,
            save_string_enter: false,
            save_slot: 0,
            save_char_index: 0,
            save_old_string: Vec::new(),
            savegamestrings: vec![Vec::new(); 10],
            quick_save_slot: -1,
            epi: 0,
            inhelpscreens: false,
            screen_size: 7,
            mouse_sensitivity: 5,
            sfx_volume: 8,
            music_volume: 8,
            show_messages: 1,
            detail_level: 0,
        }
    }
}

/// `P_SaveGameFile`.
pub(crate) fn save_game_file(slot: usize) -> String {
    format!(".savegame/doomsav{slot}.dsg")
}

impl Menu {
    fn def(&self, id: MenuId) -> &MenuDef {
        &self.defs[id as usize]
    }

    fn def_mut(&mut self, id: MenuId) -> &mut MenuDef {
        &mut self.defs[id as usize]
    }

    fn cur(&self) -> &MenuDef {
        self.def(self.current)
    }

    fn item(&self) -> Item {
        self.cur().items[self.item_on as usize]
    }

    /// `M_Init`.
    pub fn init(&mut self, gamemode: GameMode, gameversion: GameVersion, screenblocks: i32) {
        self.current = MenuId::Main;
        self.active = false;
        self.item_on = self.cur().last_on;
        self.which_skull = 0;
        self.skull_anim_counter = 10;
        self.screen_size = screenblocks - 3;
        self.message_to_print = false;
        self.message.clear();
        self.message_last_menu_active = self.active;
        self.quick_save_slot = -1;
        if gamemode == GameMode::Commercial {
            let main = self.def_mut(MenuId::Main);
            main.items[4] = main.items[5];
            main.numitems -= 1;
            main.y += 8;
            self.def_mut(MenuId::NewGame).prev = Some(MenuId::Main);
        }
        if gameversion < GameVersion::Ultimate {
            self.def_mut(MenuId::Episode).numitems -= 1;
        }
    }

    /// `M_SetupNextMenu`.
    fn setup_next_menu(&mut self, id: MenuId) {
        self.current = id;
        self.item_on = self.cur().last_on;
    }

    /// `M_StartControlPanel`.
    pub fn start_control_panel(&mut self) {
        if self.active {
            return;
        }
        self.active = true;
        self.current = MenuId::Main;
        self.item_on = self.cur().last_on;
    }

    /// `M_StartMessage`.
    fn start_message(&mut self, s: &str, routine: MsgRoutine, input: bool) {
        self.message_last_menu_active = self.active;
        self.message_to_print = true;
        self.message = s.as_bytes().to_vec();
        self.message_routine = routine;
        self.message_needs_input = input;
        self.active = true;
    }

    /// `M_ReadSaveStrings`.
    fn read_save_strings(&mut self) {
        for i in 0..6 {
            match std::fs::read(save_game_file(i)) {
                Ok(b) => {
                    self.savegamestrings[i] = saveg::description(&b);
                    self.def_mut(MenuId::Load).items[i].status = 1;
                }
                Err(_) => {
                    self.savegamestrings[i] = EMPTYSTRING.to_vec();
                    self.def_mut(MenuId::Load).items[i].status = 0;
                }
            }
        }
    }

    /// `M_Ticker`.
    pub fn ticker(&mut self) {
        self.skull_anim_counter -= 1;
        if self.skull_anim_counter <= 0 {
            self.which_skull ^= 1;
            self.skull_anim_counter = 8;
        }
    }
}

/// `M_StringWidth`.
fn string_width(s: &[u8], font: &[Patch]) -> i32 {
    let mut w = 0;
    for &ch in s {
        let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
        if !(0..HU_FONTSIZE).contains(&c) {
            w += 4;
        } else {
            w += font[c as usize].width();
        }
    }
    w
}

/// `M_StringHeight`.
fn string_height(s: &[u8], font: &[Patch]) -> i32 {
    let height = font[0].height();
    height + height * s.iter().filter(|&&c| c == b'\n').count() as i32
}

/// `M_WriteText`.
fn write_text(screen: &mut [u8], x: i32, y: i32, s: &[u8], font: &[Patch]) -> Result<(), WadError> {
    let (mut cx, mut cy) = (x, y);
    for &ch in s {
        if ch == 0 {
            break;
        }
        if ch == b'\n' {
            cx = x;
            cy += 12;
            continue;
        }
        let c = i32::from(ch.to_ascii_uppercase()) - HU_FONTSTART;
        if !(0..HU_FONTSIZE).contains(&c) {
            cx += 4;
            continue;
        }
        let f = &font[c as usize];
        let w = f.width();
        if cx + w > 320 {
            break;
        }
        f.draw(screen, cx, cy)?;
        cx += w;
    }
    Ok(())
}

fn draw(screen: &mut [u8], g: &mut Game, x: i32, y: i32, name: &[u8]) -> Result<(), WadError> {
    Patch::load(&mut g.wad, name)?.draw(screen, x, y)
}

fn sound(g: &mut Game, sfx: i32) {
    g.world.start_sound(SoundOrigin::None, sfx);
}

impl MainLoop {
    fn menu_font(&self) -> Option<&[Patch]> {
        self.video.as_deref().map(|v| v.hu.font())
    }

    /// `M_Responder`.
    pub(super) fn m_responder(&mut self, g: &mut Game, ev: &Event) -> Result<bool, WadError> {
        // (no joystick or mouse events)
        if ev.kind != EV_KEYDOWN {
            return Ok(false);
        }
        let key = ev.data1;
        let mut ch = ev.data2;
        if self.menu.save_string_enter {
            let slot = self.menu.save_slot;
            match key {
                KEY_BACKSPACE => {
                    if self.menu.save_char_index > 0 {
                        self.menu.save_char_index -= 1;
                        self.menu.savegamestrings[slot].truncate(self.menu.save_char_index);
                    }
                }
                KEY_ESCAPE => {
                    self.menu.save_string_enter = false;
                    self.menu.savegamestrings[slot] = self.menu.save_old_string.clone();
                }
                KEY_ENTER => {
                    self.menu.save_string_enter = false;
                    if !self.menu.savegamestrings[slot].is_empty() {
                        self.do_save(slot);
                    }
                }
                _ => {
                    // vanilla_keyboard_mapping
                    ch = key;
                    if (0..256).contains(&ch) {
                        ch = i32::from((ch as u8).to_ascii_uppercase());
                    }
                    if ch != i32::from(b' ') && !(0..HU_FONTSIZE).contains(&(ch - HU_FONTSTART)) {
                        return Ok(true);
                    }
                    let width = match self.menu_font() {
                        Some(f) => string_width(&self.menu.savegamestrings[slot], f),
                        None => 0,
                    };
                    if (32..=127).contains(&ch)
                        && self.menu.save_char_index < SAVESTRINGSIZE - 1
                        && width < (SAVESTRINGSIZE as i32 - 2) * 8
                    {
                        let s = &mut self.menu.savegamestrings[slot];
                        s.truncate(self.menu.save_char_index);
                        s.push(ch as u8);
                        self.menu.save_char_index += 1;
                    }
                }
            }
            return Ok(true);
        }
        if self.menu.message_to_print {
            if self.menu.message_needs_input
                && key != i32::from(b' ')
                && key != KEY_ESCAPE
                && key != CONFIRM
                && key != ABORT
            {
                return Ok(false);
            }
            self.menu.active = self.menu.message_last_menu_active;
            self.menu.message_to_print = false;
            let r = self.menu.message_routine;
            self.message_routine(g, r, key)?;
            if g.world.unimplemented.is_some() {
                return Ok(true);
            }
            self.menu.active = false;
            sound(g, sounds::SFX_SWTCHX);
            return Ok(true);
        }
        // (key_menu_screenshot is 0 and devparm is off: no screenshots)
        if !self.menu.active {
            match key {
                KEY_MINUS | KEY_EQUALS => {
                    // Screen size down / up
                    if self.automap.automapactive {
                        return Ok(false);
                    }
                    self.size_display(key == KEY_EQUALS);
                    sound(g, sounds::SFX_STNMOV);
                    return Ok(true);
                }
                KEY_F1 => {
                    // Help key
                    self.menu.start_control_panel();
                    self.menu.current = if g.world.gamemode == GameMode::Retail { MenuId::Read2 } else { MenuId::Read1 };
                    self.menu.item_on = 0;
                    sound(g, sounds::SFX_SWTCHN);
                    return Ok(true);
                }
                KEY_F2 => {
                    self.menu.start_control_panel();
                    sound(g, sounds::SFX_SWTCHN);
                    self.m_save_game();
                    return Ok(true);
                }
                KEY_F3 => {
                    self.menu.start_control_panel();
                    sound(g, sounds::SFX_SWTCHN);
                    self.m_load_game();
                    return Ok(true);
                }
                KEY_F4 => {
                    // Sound Volume
                    self.menu.start_control_panel();
                    self.menu.current = MenuId::Sound;
                    self.menu.item_on = 0;
                    sound(g, sounds::SFX_SWTCHN);
                    return Ok(true);
                }
                KEY_F5 => {
                    self.change_detail(g);
                    sound(g, sounds::SFX_SWTCHN);
                    return Ok(true);
                }
                KEY_F6 => {
                    sound(g, sounds::SFX_SWTCHN);
                    self.quick_save(g);
                    return Ok(true);
                }
                KEY_F7 => {
                    sound(g, sounds::SFX_SWTCHN);
                    self.end_game(g);
                    return Ok(true);
                }
                KEY_F8 => {
                    self.change_messages(g);
                    sound(g, sounds::SFX_SWTCHN);
                    return Ok(true);
                }
                KEY_F9 => {
                    sound(g, sounds::SFX_SWTCHN);
                    self.quick_load();
                    return Ok(true);
                }
                KEY_F10 => {
                    sound(g, sounds::SFX_SWTCHN);
                    self.quit_doom(g);
                    return Ok(true);
                }
                KEY_F11 => {
                    // gamma toggle
                    if let Some(v) = self.video.as_deref_mut() {
                        v.usegamma += 1;
                        if v.usegamma > 4 {
                            v.usegamma = 0;
                        }
                        let cp = g.world.consoleplayer;
                        g.world.players[cp].message = Some(GAMMAMSG[v.usegamma].to_string());
                        v.set_palette(0);
                    }
                    return Ok(true);
                }
                KEY_ESCAPE => {
                    self.menu.start_control_panel();
                    sound(g, sounds::SFX_SWTCHN);
                    return Ok(true);
                }
                _ => return Ok(false),
            }
        }
        let item = self.menu.item();
        match key {
            KEY_DOWNARROW => {
                loop {
                    if self.menu.item_on + 1 > self.menu.cur().numitems - 1 {
                        self.menu.item_on = 0;
                    } else {
                        self.menu.item_on += 1;
                    }
                    sound(g, sounds::SFX_PSTOP);
                    if self.menu.item().status != -1 {
                        break;
                    }
                }
                Ok(true)
            }
            KEY_UPARROW => {
                loop {
                    if self.menu.item_on == 0 {
                        self.menu.item_on = self.menu.cur().numitems - 1;
                    } else {
                        self.menu.item_on -= 1;
                    }
                    sound(g, sounds::SFX_PSTOP);
                    if self.menu.item().status != -1 {
                        break;
                    }
                }
                Ok(true)
            }
            KEY_LEFTARROW | KEY_RIGHTARROW => {
                if item.routine != Routine::None && item.status == 2 {
                    sound(g, sounds::SFX_STNMOV);
                    self.routine(g, item.routine, i32::from(key == KEY_RIGHTARROW))?;
                }
                Ok(true)
            }
            KEY_ENTER => {
                if item.routine != Routine::None && item.status != 0 {
                    let cur = self.menu.current;
                    self.menu.def_mut(cur).last_on = self.menu.item_on;
                    if item.status == 2 {
                        self.routine(g, item.routine, 1)?; // right arrow
                        sound(g, sounds::SFX_STNMOV);
                    } else {
                        let on = i32::from(self.menu.item_on);
                        self.routine(g, item.routine, on)?;
                        sound(g, sounds::SFX_PISTOL);
                    }
                }
                Ok(true)
            }
            KEY_ESCAPE => {
                let cur = self.menu.current;
                self.menu.def_mut(cur).last_on = self.menu.item_on;
                self.menu.active = false; // M_ClearMenus
                sound(g, sounds::SFX_SWTCHX);
                Ok(true)
            }
            KEY_BACKSPACE => {
                let cur = self.menu.current;
                self.menu.def_mut(cur).last_on = self.menu.item_on;
                if let Some(prev) = self.menu.cur().prev {
                    self.menu.current = prev;
                    self.menu.item_on = self.menu.cur().last_on;
                    sound(g, sounds::SFX_SWTCHN);
                }
                Ok(true)
            }
            _ => {
                let is_null = key == KEY_PAUSE || key == KEY_CAPSLOCK || key == KEY_SCRLCK || key == KEY_NUMLOCK;
                if ch != 0 || is_null {
                    let n = self.menu.cur().numitems;
                    let on = self.menu.item_on;
                    let hit = |m: &Menu, i: i16| i32::from(m.cur().items[i as usize].alpha) == ch;
                    let found = (on + 1..n).find(|&i| hit(&self.menu, i)).or_else(|| (0..=on).find(|&i| hit(&self.menu, i)));
                    if let Some(i) = found {
                        self.menu.item_on = i;
                        sound(g, sounds::SFX_PSTOP);
                        return Ok(true);
                    }
                }
                Ok(false)
            }
        }
    }

    /// A menu item's routine.
    fn routine(&mut self, g: &mut Game, r: Routine, choice: i32) -> Result<(), WadError> {
        match r {
            Routine::None => {}
            Routine::NewGame => {
                // M_NewGame
                if g.world.gamemode == GameMode::Commercial || g.world.gameversion == GameVersion::Chex {
                    self.menu.setup_next_menu(MenuId::NewGame);
                } else {
                    self.menu.setup_next_menu(MenuId::Episode);
                }
            }
            Routine::Options => self.menu.setup_next_menu(MenuId::Options),
            Routine::LoadGame => self.m_load_game(),
            Routine::SaveGame => self.m_save_game(),
            Routine::ReadThis => self.menu.setup_next_menu(MenuId::Read1),
            Routine::QuitDoom => self.quit_doom(g),
            Routine::Episode => {
                // M_Episode
                let mut choice = choice;
                if g.world.gamemode == GameMode::Shareware && choice != 0 {
                    self.menu.start_message(
                        &format!(
                            "this is the shareware version of doom.\n\nyou need to order the entire trilogy.\n\n{PRESSKEY}"
                        ),
                        MsgRoutine::None,
                        false,
                    );
                    self.menu.setup_next_menu(MenuId::Read1);
                    return Ok(());
                }
                if g.world.gamemode == GameMode::Registered && choice > 2 {
                    choice = 0;
                }
                self.menu.epi = choice;
                self.menu.setup_next_menu(MenuId::NewGame);
            }
            Routine::ChooseSkill => {
                if choice == 4 {
                    self.menu.start_message(
                        &format!("are you sure? this skill level\nisn't even remotely fair.\n\n{PRESSYN}"),
                        MsgRoutine::VerifyNightmare,
                        true,
                    );
                    return Ok(());
                }
                self.defered_init_new(g, choice, self.menu.epi + 1, 1);
                self.menu.active = false;
            }
            Routine::EndGame => self.end_game(g),
            Routine::ChangeMessages => self.change_messages(g),
            Routine::ChangeDetail => self.change_detail(g),
            Routine::SizeDisplay => self.size_display(choice == 1),
            Routine::ChangeSensitivity => match choice {
                0 if self.menu.mouse_sensitivity > 0 => self.menu.mouse_sensitivity -= 1,
                1 if self.menu.mouse_sensitivity < 9 => self.menu.mouse_sensitivity += 1,
                _ => {}
            },
            Routine::Sound => self.menu.setup_next_menu(MenuId::Sound),
            Routine::ReadThis2 => {
                if g.world.gameversion <= GameVersion::Doom19 && g.world.gamemode != GameMode::Commercial {
                    self.menu.setup_next_menu(MenuId::Read2);
                } else {
                    self.menu.setup_next_menu(MenuId::Main);
                }
            }
            Routine::FinishReadThis => self.menu.setup_next_menu(MenuId::Main),
            Routine::SfxVol => {
                match choice {
                    0 if self.menu.sfx_volume > 0 => self.menu.sfx_volume -= 1,
                    1 if self.menu.sfx_volume < 15 => self.menu.sfx_volume += 1,
                    _ => {}
                }
                g.world.snd.sfx_volume = self.menu.sfx_volume * 8;
            }
            Routine::MusicVol => {
                match choice {
                    0 if self.menu.music_volume > 0 => self.menu.music_volume -= 1,
                    1 if self.menu.music_volume < 15 => self.menu.music_volume += 1,
                    _ => {}
                }
                g.push_music(crate::game::MusicEvent::Volume(self.menu.music_volume * 8));
            }
            Routine::LoadSelect => self.load_select(g, choice as usize),
            Routine::SaveSelect => {
                // M_SaveSelect
                let slot = choice as usize;
                self.menu.save_string_enter = true;
                self.menu.save_slot = slot;
                self.menu.save_old_string = self.menu.savegamestrings[slot].clone();
                if self.menu.savegamestrings[slot] == EMPTYSTRING {
                    self.menu.savegamestrings[slot].clear();
                }
                self.menu.save_char_index = self.menu.savegamestrings[slot].len();
            }
        }
        Ok(())
    }

    /// The routine of a message that was answered.
    fn message_routine(&mut self, g: &mut Game, r: MsgRoutine, key: i32) -> Result<(), WadError> {
        match r {
            MsgRoutine::None => {}
            MsgRoutine::QuickSave => {
                if key == CONFIRM {
                    self.do_save(self.menu.quick_save_slot as usize);
                    sound(g, sounds::SFX_SWTCHX);
                }
            }
            MsgRoutine::QuickLoad => {
                if key == CONFIRM {
                    self.load_select(g, self.menu.quick_save_slot as usize);
                    sound(g, sounds::SFX_SWTCHX);
                }
            }
            MsgRoutine::VerifyNightmare => {
                if key == CONFIRM {
                    self.defered_init_new(g, 4, self.menu.epi + 1, 1);
                    self.menu.active = false;
                }
            }
            MsgRoutine::EndGame => {
                if key == CONFIRM {
                    let cur = self.menu.current;
                    self.menu.def_mut(cur).last_on = self.menu.item_on;
                    self.menu.active = false;
                    self.start_title(g);
                }
            }
            MsgRoutine::Quit => {
                if key == CONFIRM {
                    let sfx = if g.world.gamemode == GameMode::Commercial {
                        QUITSOUNDS2[((self.gametic >> 2) & 7) as usize]
                    } else {
                        QUITSOUNDS[((self.gametic >> 2) & 7) as usize]
                    };
                    sound(g, sfx);
                    // I_WaitVBL does nothing; I_Quit ends the run
                    g.world.quit();
                }
            }
        }
        Ok(())
    }

    /// `M_SizeDisplay`.
    fn size_display(&mut self, bigger: bool) {
        if !bigger && self.menu.screen_size > 0 {
            self.menu.screen_size -= 1;
        } else if bigger && self.menu.screen_size < 8 {
            self.menu.screen_size += 1;
        }
        if let Some(v) = self.video.as_deref_mut() {
            v.size_display(bigger);
        }
    }

    /// `M_ChangeDetail`.
    fn change_detail(&mut self, g: &mut Game) {
        self.menu.detail_level = 1 - self.menu.detail_level;
        if let Some(v) = self.video.as_deref_mut() {
            v.detail = self.menu.detail_level;
            v.set_view_size();
        }
        let cp = g.world.consoleplayer;
        g.world.players[cp].message =
            Some(if self.menu.detail_level == 0 { "High detail" } else { "Low detail" }.to_string());
    }

    /// `M_ChangeMessages`.
    fn change_messages(&mut self, g: &mut Game) {
        self.menu.show_messages = 1 - self.menu.show_messages;
        let cp = g.world.consoleplayer;
        g.world.players[cp].message =
            Some(if self.menu.show_messages == 0 { "Messages OFF" } else { "Messages ON" }.to_string());
        if let Some(v) = self.video.as_deref_mut() {
            v.hu.show_messages = self.menu.show_messages != 0;
            v.hu.dont_mess();
        }
    }

    /// `M_EndGame`.
    fn end_game(&mut self, g: &mut Game) {
        if !self.usergame {
            sound(g, sounds::SFX_OOF);
            return;
        }
        self.menu.start_message(
            &format!("are you sure you want to end the game?\n\n{PRESSYN}"),
            MsgRoutine::EndGame,
            true,
        );
    }

    /// `M_QuitDOOM`.
    fn quit_doom(&mut self, g: &mut Game) {
        let msgs = if g.world.gamemode == GameMode::Commercial { &DOOM2_ENDMSG } else { &DOOM1_ENDMSG };
        let m = msgs[(self.gametic % 8) as usize];
        self.menu.start_message(&format!("{m}\n\n(press y to quit to dos.)"), MsgRoutine::Quit, true);
    }

    /// `M_LoadGame`.
    fn m_load_game(&mut self) {
        self.menu.setup_next_menu(MenuId::Load);
        self.menu.read_save_strings();
    }

    /// `M_SaveGame`.
    fn m_save_game(&mut self) {
        if !self.usergame {
            self.menu.start_message(&format!("you can't save if you aren't playing!\n\n{PRESSKEY}"), MsgRoutine::None, false);
            return;
        }
        if self.gamestate != GS_LEVEL {
            return;
        }
        self.menu.setup_next_menu(MenuId::Save);
        self.menu.read_save_strings();
    }

    /// `M_LoadSelect`: `G_LoadGame` and `M_ClearMenus`.
    fn load_select(&mut self, g: &mut Game, slot: usize) {
        self.savename = save_game_file(slot);
        g.world.gameaction = crate::world::GA_LOADGAME;
        self.menu.active = false;
    }

    /// `M_DoSave`: `G_SaveGame` and `M_ClearMenus`.
    fn do_save(&mut self, slot: usize) {
        self.savedescription = self.menu.savegamestrings[slot].clone();
        self.input.sendsave = true;
        self.input.savegameslot = slot as i32;
        self.menu.active = false;
        if self.menu.quick_save_slot == -2 {
            self.menu.quick_save_slot = slot as i32;
        }
    }

    /// `M_QuickSave`.
    fn quick_save(&mut self, g: &mut Game) {
        if !self.usergame {
            sound(g, sounds::SFX_OOF);
            return;
        }
        if self.gamestate != GS_LEVEL {
            return;
        }
        if self.menu.quick_save_slot < 0 {
            self.menu.start_control_panel();
            self.menu.read_save_strings();
            self.menu.setup_next_menu(MenuId::Save);
            self.menu.quick_save_slot = -2; // means to pick a slot now
            return;
        }
        let name = String::from_utf8_lossy(&self.menu.savegamestrings[self.menu.quick_save_slot as usize]).into_owned();
        let s = format!("quicksave over your game named\n\n'{name}'?\n\n{PRESSYN}");
        self.menu.start_message(&s, MsgRoutine::QuickSave, true);
    }

    /// `M_QuickLoad`.
    fn quick_load(&mut self) {
        if self.menu.quick_save_slot < 0 {
            self.menu.start_message(
                &format!("you haven't picked a quicksave slot yet!\n\n{PRESSKEY}"),
                MsgRoutine::None,
                false,
            );
            return;
        }
        let name = String::from_utf8_lossy(&self.menu.savegamestrings[self.menu.quick_save_slot as usize]).into_owned();
        let s = format!("do you want to quickload the game named\n\n'{name}'?\n\n{PRESSYN}");
        self.menu.start_message(&s, MsgRoutine::QuickLoad, true);
    }

    /// `M_Drawer`.
    pub(super) fn m_drawer(menu: &mut Menu, screen: &mut [u8], g: &mut Game, font: &[Patch]) -> Result<(), WadError> {
        menu.inhelpscreens = false;
        if menu.message_to_print {
            let msg = menu.message.clone();
            let mut y = 200 / 2 - string_height(&msg, font) / 2;
            for line in msg.split(|&c| c == b'\n') {
                // (each line is copied into a char[80])
                let line = &line[..line.len().min(79)];
                let x = 320 / 2 - string_width(line, font) / 2;
                write_text(screen, x, y, line, font)?;
                y += font[0].height();
            }
            // a message ending in '\n' has no line after it
            return Ok(());
        }
        if !menu.active {
            return Ok(());
        }
        menu.draw_routine(screen, g, font)?;
        let d = menu.cur().clone();
        let (x, mut y) = (i32::from(d.x), i32::from(d.y));
        for item in d.items.iter().take(d.numitems as usize) {
            if !item.name.is_empty() {
                draw(screen, g, x, y, item.name)?;
            }
            y += LINEHEIGHT;
        }
        let skull: &[u8] = if menu.which_skull == 0 { b"M_SKULL1" } else { b"M_SKULL2" };
        draw(screen, g, x + SKULLXOFF, i32::from(d.y) - 5 + i32::from(menu.item_on) * LINEHEIGHT, skull)
    }
}

impl Menu {
    /// The current menu's draw routine.
    fn draw_routine(&mut self, screen: &mut [u8], g: &mut Game, font: &[Patch]) -> Result<(), WadError> {
        match self.current {
            MenuId::Main => draw(screen, g, 94, 2, b"M_DOOM"),
            MenuId::Episode => draw(screen, g, 54, 38, b"M_EPISOD"),
            MenuId::NewGame => {
                draw(screen, g, 96, 14, b"M_NEWG")?;
                draw(screen, g, 54, 38, b"M_SKILL")
            }
            MenuId::Options => {
                let d = self.def(MenuId::Options);
                let (x, y) = (i32::from(d.x), i32::from(d.y));
                draw(screen, g, 108, 15, b"M_OPTTTL")?;
                let detail: &[u8] = if self.detail_level == 0 { b"M_GDHIGH" } else { b"M_GDLOW" };
                draw(screen, g, x + 175, y + LINEHEIGHT * 2, detail)?;
                let msg: &[u8] = if self.show_messages == 0 { b"M_MSGOFF" } else { b"M_MSGON" };
                draw(screen, g, x + 120, y + LINEHEIGHT, msg)?;
                draw_thermo(screen, g, x, y + LINEHEIGHT * 6, 10, self.mouse_sensitivity)?;
                draw_thermo(screen, g, x, y + LINEHEIGHT * 4, 9, self.screen_size)
            }
            MenuId::Read1 => {
                // M_DrawReadThis1
                self.inhelpscreens = true;
                let (name, sx, sy): (&[u8], i16, i16) = match g.world.gameversion {
                    GameVersion::Doom1666 | GameVersion::Doom17 | GameVersion::Doom18 | GameVersion::Doom19 | GameVersion::Hacx => {
                        if g.world.gamemode == GameMode::Commercial {
                            (b"HELP", 330, 165)
                        } else {
                            (b"HELP2", 280, 185)
                        }
                    }
                    GameVersion::Ultimate | GameVersion::Chex => (b"HELP1", 330, 175),
                    GameVersion::Final | GameVersion::Final2 => (b"HELP", 330, 175),
                    _ => return Err(WadError("Unhandled game version".into())),
                };
                draw(screen, g, 0, 0, name)?;
                let d = self.def_mut(MenuId::Read1);
                d.x = sx;
                d.y = sy;
                Ok(())
            }
            MenuId::Read2 => {
                self.inhelpscreens = true;
                draw(screen, g, 0, 0, b"HELP1")
            }
            MenuId::Sound => {
                let d = self.def(MenuId::Sound);
                let (x, y) = (i32::from(d.x), i32::from(d.y));
                draw(screen, g, 60, 38, b"M_SVOL")?;
                draw_thermo(screen, g, x, y + LINEHEIGHT, 16, self.sfx_volume)?;
                draw_thermo(screen, g, x, y + LINEHEIGHT * 3, 16, self.music_volume)
            }
            MenuId::Load | MenuId::Save => {
                let save = self.current == MenuId::Save;
                draw(screen, g, 72, 28, if save { b"M_SAVEG" } else { b"M_LOADG" })?;
                let d = self.def(MenuId::Load);
                let (x, y) = (i32::from(d.x), i32::from(d.y));
                for i in 0..6 {
                    draw_save_load_border(screen, g, x, y + LINEHEIGHT * i)?;
                    write_text(screen, x, y + LINEHEIGHT * i, &self.savegamestrings[i as usize], font)?;
                }
                if save && self.save_string_enter {
                    let i = string_width(&self.savegamestrings[self.save_slot], font);
                    write_text(screen, x + i, y + LINEHEIGHT * self.save_slot as i32, b"_", font)?;
                }
                Ok(())
            }
        }
    }
}

/// `M_DrawSaveLoadBorder`.
fn draw_save_load_border(screen: &mut [u8], g: &mut Game, mut x: i32, y: i32) -> Result<(), WadError> {
    draw(screen, g, x - 8, y + 7, b"M_LSLEFT")?;
    for _ in 0..24 {
        draw(screen, g, x, y + 7, b"M_LSCNTR")?;
        x += 8;
    }
    draw(screen, g, x, y + 7, b"M_LSRGHT")
}

/// `M_DrawThermo`.
fn draw_thermo(screen: &mut [u8], g: &mut Game, x: i32, y: i32, width: i32, dot: i32) -> Result<(), WadError> {
    let mut xx = x;
    draw(screen, g, xx, y, b"M_THERML")?;
    xx += 8;
    for _ in 0..width {
        draw(screen, g, xx, y, b"M_THERMM")?;
        xx += 8;
    }
    draw(screen, g, xx, y, b"M_THERMR")?;
    draw(screen, g, (x + 8) + dot * 8, y, b"M_THERMO")
}
