//! Finishing a level: `G_DoCompleted`, `G_WorldDone`,
//! `G_PlayerFinishLevel` (g_game.c), the intermission (wi_stuff.c
//! `WI_Start`, `WI_Ticker`, the stats count, the animated backgrounds) and
//! its drawing (`WI_Drawer`, single player), and the finale
//! (f_finale.c: text screens, art screens, the bunny scroll and the Doom II
//! cast).

use crate::finale_text as ft;
use crate::game::Game;
use crate::info;
use crate::sounds;
use crate::stbar::Patch;
use crate::wad::WadError;
use crate::world::{GameMode, SoundOrigin, BT_ATTACK, BT_USE, GA_NOTHING, GA_VICTORY, GA_WORLDDONE, MAXPLAYERS};

const TICRATE: i32 = 35;
const SHOWNEXTLOCDELAY: i32 = 4;

/// `pars` of g_game.c (Doom par times by episode and map).
const PARS: [[i32; 10]; 4] = [
    [0; 10],
    [0, 30, 75, 120, 90, 165, 180, 180, 30, 165],
    [0, 90, 90, 90, 120, 90, 360, 240, 30, 170],
    [0, 90, 45, 90, 150, 90, 90, 165, 30, 135],
];

/// `cpars` of g_game.c (Doom II par times).
const CPARS: [i32; 32] = [
    30, 90, 120, 120, 90, 150, 120, 120, 270, 90, //  1-10
    210, 150, 150, 150, 210, 150, 420, 150, 210, 150, // 11-20
    240, 150, 180, 150, 150, 300, 330, 420, 300, 180, // 21-30
    120, 30, // 31-32
];

const TEXTSPEED: usize = 3;
const TEXTWAIT: usize = 250;

/// `wbplayerstruct_t` for the console player.
#[derive(Clone, Copy, Debug, Default)]
pub struct WbPlayer {
    pub skills: i32,
    pub sitems: i32,
    pub ssecret: i32,
    pub stime: i32,
}

/// `wbstartstruct_t` (`wminfo`).
#[derive(Clone, Copy, Debug, Default)]
pub struct WbStart {
    pub epsd: i32,
    pub didsecret: bool,
    pub last: i32,
    pub next: i32,
    pub maxkills: i32,
    pub maxitems: i32,
    pub maxsecret: i32,
    pub partime: i32,
    pub plyr: WbPlayer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AnimType {
    Always,
    Level,
}

/// `anim_t` (the fields the ticker uses).
#[derive(Clone, Copy, Debug)]
struct Anim {
    type_: AnimType,
    /// `loc`: where the frames are drawn.
    x: i32,
    y: i32,
    period: i32,
    nanims: i32,
    data1: i32,
    nexttic: i32,
    ctr: i32,
}

const fn anim(type_: AnimType, period: i32, nanims: i32, x: i32, y: i32, data1: i32) -> Anim {
    Anim { type_, x, y, period, nanims, data1, nexttic: 0, ctr: 0 }
}

fn anims_for(epsd: i32) -> Vec<Anim> {
    use AnimType::*;
    let p = TICRATE / 3;
    match epsd {
        0 => [(224, 104), (184, 160), (112, 136), (72, 112), (88, 96), (64, 48), (192, 40), (136, 16), (80, 16), (64, 24)]
            .iter()
            .map(|&(x, y)| anim(Always, p, 3, x, y, 0))
            .collect(),
        1 => vec![
            anim(Level, p, 1, 128, 136, 1),
            anim(Level, p, 1, 128, 136, 2),
            anim(Level, p, 1, 128, 136, 3),
            anim(Level, p, 1, 128, 136, 4),
            anim(Level, p, 1, 128, 136, 5),
            anim(Level, p, 1, 128, 136, 6),
            anim(Level, p, 1, 128, 136, 7),
            anim(Level, p, 3, 192, 144, 8),
            anim(Level, p, 1, 128, 136, 8),
        ],
        2 => {
            let mut v: Vec<Anim> = [(104, 168), (40, 136), (160, 96), (104, 80), (120, 32)]
                .iter()
                .map(|&(x, y)| anim(Always, p, 3, x, y, 0))
                .collect();
            v.push(anim(Always, TICRATE / 4, 3, 40, 0, 0));
            v
        }
        _ => Vec::new(),
    }
}

/// `lnodes`: where each level sits on the episode maps (episode 4 has
/// none).
const LNODES: [[(i32, i32); 9]; 3] = [
    [(185, 164), (148, 143), (69, 122), (209, 102), (116, 89), (166, 55), (71, 56), (135, 29), (71, 24)],
    [(254, 25), (97, 50), (188, 64), (128, 78), (214, 92), (133, 130), (208, 136), (148, 140), (235, 158)],
    [(156, 168), (48, 154), (174, 95), (265, 75), (130, 48), (279, 23), (198, 48), (140, 25), (281, 136)],
];

const WI_TITLEY: i32 = 2;
const SP_STATSX: i32 = 50;
const SP_STATSY: i32 = 50;
const SP_TIMEX: i32 = 16;
const SP_TIMEY: i32 = 200 - 32;
const NUMCMAPS: i32 = 32;

/// The patches `WI_loadData` caches (the ones single player draws).
#[derive(Clone, Debug, Default)]
struct WiGfx {
    lnames: Vec<Patch>,
    yah: Vec<Patch>,
    splat: Patch,
    /// `anims[epsd][j].p[i]`.
    anims: Vec<Vec<Patch>>,
    wiminus: Patch,
    num: Vec<Patch>,
    percent: Patch,
    finished: Patch,
    entering: Patch,
    kills: Patch,
    sp_secret: Patch,
    items: Patch,
    colon: Patch,
    timepatch: Patch,
    sucks: Patch,
    par: Patch,
    background: Patch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WiState {
    NoState,
    StatCount,
    ShowNextLoc,
}

/// The intermission's state (wi_stuff.c statics).
#[derive(Clone, Debug)]
pub struct Intermission {
    wbs: WbStart,
    state: WiState,
    acceleratestage: bool,
    cnt: i32,
    bcnt: i32,
    sp_state: i32,
    cnt_kills: i32,
    cnt_items: i32,
    cnt_secret: i32,
    cnt_time: i32,
    cnt_par: i32,
    cnt_pause: i32,
    /// The static `anims[]` of every episode (they keep their counters
    /// from one intermission to the next).
    anims: [Vec<Anim>; 3],
    snl_pointeron: bool,
    gfx: WiGfx,
}

impl Default for Intermission {
    fn default() -> Self {
        Intermission {
            wbs: WbStart::default(),
            state: WiState::NoState,
            acceleratestage: false,
            cnt: 0,
            bcnt: 0,
            sp_state: 0,
            cnt_kills: 0,
            cnt_items: 0,
            cnt_secret: 0,
            cnt_time: 0,
            cnt_par: 0,
            cnt_pause: 0,
            anims: [anims_for(0), anims_for(1), anims_for(2)],
            snl_pointeron: false,
            gfx: WiGfx::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FinaleStage {
    Text,
    ArtScreen,
    Cast,
}

/// `textscreens` (Doom and Doom II entries): (commercial, episode, map,
/// flat, text).
const TEXTSCREENS: [(bool, i32, i32, &str, &str); 10] = [
    (false, 1, 8, "FLOOR4_8", ft::E1TEXT),
    (false, 2, 8, "SFLR6_1", ft::E2TEXT),
    (false, 3, 8, "MFLR8_4", ft::E3TEXT),
    (false, 4, 8, "MFLR8_3", ft::E4TEXT),
    (true, 1, 6, "SLIME16", ft::C1TEXT),
    (true, 1, 11, "RROCK14", ft::C2TEXT),
    (true, 1, 20, "RROCK07", ft::C3TEXT),
    (true, 1, 30, "RROCK17", ft::C4TEXT),
    (true, 1, 15, "RROCK13", ft::C5TEXT),
    (true, 1, 31, "RROCK19", ft::C6TEXT),
];

/// `castorder` (the names are `CAST_NAMES`).
const CASTORDER: [i32; 17] = [
    info::MT_POSSESSED,
    info::MT_SHOTGUY,
    info::MT_CHAINGUY,
    info::MT_TROOP,
    info::MT_SERGEANT,
    info::MT_SKULL,
    info::MT_HEAD,
    info::MT_KNIGHT,
    info::MT_BRUISER,
    info::MT_BABY,
    info::MT_PAIN,
    info::MT_UNDEAD,
    info::MT_FATSO,
    info::MT_VILE,
    info::MT_SPIDER,
    info::MT_CYBORG,
    info::MT_PLAYER,
];

const HU_FONTSTART: i32 = b'!' as i32;
const HU_FONTSIZE: i32 = (b'_' - b'!') as i32 + 1;

/// The finale's state (f_finale.c statics).
#[derive(Clone, Debug)]
pub struct Finale {
    stage: FinaleStage,
    count: i32,
    text: &'static str,
    flat: &'static str,
    castnum: usize,
    casttics: i32,
    caststate: i32,
    castdeath: bool,
    castframes: i32,
    castonmelee: i32,
    castattacking: bool,
    /// `F_BunnyScroll`'s static `laststage`.
    laststage: i32,
}

impl Default for Finale {
    fn default() -> Self {
        Finale {
            stage: FinaleStage::Text,
            count: 0,
            text: "",
            flat: "",
            castnum: 0,
            casttics: 0,
            caststate: 0,
            castdeath: false,
            castframes: 0,
            castonmelee: 0,
            castattacking: false,
            laststage: 0,
        }
    }
}

/// What the intermission or finale asks the main loop to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    Stay,
    /// `G_WorldDone` was called.
    WorldDone,
    /// `wipegamestate = -1`.
    ForceWipe,
}

/// `G_PlayerFinishLevel`.
fn player_finish_level(g: &mut Game, pn: usize) {
    let w = &mut g.world;
    let p = &mut w.players[pn];
    p.powers = Default::default();
    p.cards = Default::default();
    let mo = p.mo;
    p.extralight = 0; // cancel gun flashes
    p.fixedcolormap = 0; // cancel ir gogles
    p.damagecount = 0; // no palette changes
    p.bonuscount = 0;
    if let Some(mo) = mo {
        w.mo_mut(mo).flags &= !crate::info::MF_SHADOW; // cancel invisibility
    }
}

/// `G_DoCompleted`: returns the intermission's start data, or `None` when
/// the game goes to the victory finale (`gameaction = ga_victory`).
/// `wminfo` is a global in C: `prev_next` is its `next`, which a Doom II
/// secret exit from a map other than 15 and 31 leaves as it was.
pub fn do_completed(g: &mut Game, prev_next: i32) -> Option<WbStart> {
    g.world.gameaction = GA_NOTHING;
    for i in 0..MAXPLAYERS {
        if g.world.playeringame[i] {
            player_finish_level(g, i); // take away cards and stuff
        }
    }
    let w = &mut g.world;
    let commercial = w.gamemode == GameMode::Commercial;
    if !commercial {
        match w.gamemap {
            8 => {
                w.gameaction = GA_VICTORY;
                return None;
            }
            9 => {
                for p in w.players.iter_mut() {
                    p.didsecret = 1;
                }
            }
            _ => {}
        }
    }
    let cp = w.consoleplayer;
    let mut wm = WbStart {
        didsecret: w.players[cp].didsecret != 0,
        epsd: w.gameepisode - 1,
        last: w.gamemap - 1,
        next: prev_next,
        ..WbStart::default()
    };
    // wminfo.next is 0 biased, unlike gamemap
    if commercial {
        if w.secretexit {
            match w.gamemap {
                15 => wm.next = 30,
                31 => wm.next = 31,
                _ => {}
            }
        } else {
            match w.gamemap {
                31 | 32 => wm.next = 15,
                m => wm.next = m,
            }
        }
    } else if w.secretexit {
        wm.next = 8; // go to secret level
    } else if w.gamemap == 9 {
        // returning from secret level
        wm.next = match w.gameepisode {
            1 => 3,
            2 => 5,
            3 => 6,
            4 => 2,
            _ => 0,
        };
    } else {
        wm.next = w.gamemap; // go to next level
    }
    wm.maxkills = w.totalkills;
    wm.maxitems = w.totalitems;
    wm.maxsecret = w.totalsecret;
    // Set par time. Doom episode 4 doesn't have a par time, so this
    // overflows into the cpars array.
    wm.partime = if commercial {
        TICRATE * CPARS[(w.gamemap - 1) as usize]
    } else if w.gameepisode < 4 {
        TICRATE * PARS[w.gameepisode as usize][w.gamemap as usize]
    } else {
        TICRATE * CPARS[w.gamemap as usize]
    };
    let p = &w.players[cp];
    wm.plyr = WbPlayer { skills: p.killcount, sitems: p.itemcount, ssecret: p.secretcount, stime: w.leveltime };
    Some(wm)
}

/// `G_WorldDone` (without `F_StartFinale`, which the caller runs when this
/// returns true).
pub fn world_done(g: &mut Game) -> bool {
    let w = &mut g.world;
    w.gameaction = GA_WORLDDONE;
    if w.secretexit {
        let cp = w.consoleplayer;
        w.players[cp].didsecret = 1;
    }
    if w.gamemode == GameMode::Commercial {
        match w.gamemap {
            15 | 31 => w.secretexit,
            6 | 11 | 20 | 30 => true,
            _ => false,
        }
    } else {
        false
    }
}

impl Intermission {
    /// `WI_Start` (single player).
    pub fn start(&mut self, g: &mut Game, wbs: WbStart) -> Result<(), WadError> {
        // WI_initVariables
        self.wbs = wbs;
        self.acceleratestage = false;
        self.cnt = 0;
        self.bcnt = 0;
        if self.wbs.maxkills == 0 {
            self.wbs.maxkills = 1;
        }
        if self.wbs.maxitems == 0 {
            self.wbs.maxitems = 1;
        }
        if self.wbs.maxsecret == 0 {
            self.wbs.maxsecret = 1;
        }
        if g.world.gamemode != GameMode::Retail && self.wbs.epsd > 2 {
            self.wbs.epsd -= 3;
        }
        // WI_initStats
        self.state = WiState::StatCount;
        self.acceleratestage = false;
        self.sp_state = 1;
        self.cnt_kills = -1;
        self.cnt_items = -1;
        self.cnt_secret = -1;
        self.cnt_time = -1;
        self.cnt_par = -1;
        self.cnt_pause = TICRATE;
        self.init_animated_back(g);
        self.load_data(g)
    }

    /// `WI_loadData`: caches every patch, in the C order (a missing lump
    /// is an error at the same point).
    fn load_data(&mut self, g: &mut Game) -> Result<(), WadError> {
        let commercial = g.world.gamemode == GameMode::Commercial;
        let retail = g.world.gamemode == GameMode::Retail;
        let wad = &mut g.wad;
        let epsd = self.wbs.epsd;
        let mut x = WiGfx::default();
        let mut load = |name: String| Patch::load(wad, name.as_bytes());
        if commercial {
            for i in 0..NUMCMAPS {
                x.lnames.push(load(format!("CWILV{i:02}"))?);
            }
        } else {
            for i in 0..9 {
                x.lnames.push(load(format!("WILV{epsd}{i}"))?);
            }
            x.yah.push(load("WIURH0".into())?);
            x.yah.push(load("WIURH1".into())?);
            x.splat = load("WISPLAT".into())?;
            if epsd < 3 {
                for (j, a) in self.anims[epsd as usize].iter().enumerate() {
                    let mut ps = Vec::new();
                    for i in 0..a.nanims {
                        if epsd != 1 || j != 8 {
                            ps.push(load(format!("WIA{epsd}{j:02}{i:02}"))?);
                        } else {
                            // HACK ALERT!
                            ps.push(x.anims[4].get(i as usize).cloned().unwrap_or_default());
                        }
                    }
                    x.anims.push(ps);
                }
            }
        }
        x.wiminus = load("WIMINUS".into())?;
        for i in 0..10 {
            x.num.push(load(format!("WINUM{i}"))?);
        }
        x.percent = load("WIPCNT".into())?;
        x.finished = load("WIF".into())?;
        x.entering = load("WIENTER".into())?;
        x.kills = load("WIOSTK".into())?;
        load("WIOSTS".into())?;
        x.sp_secret = load("WISCRT2".into())?;
        x.items = load("WIOSTI".into())?;
        load("WIFRGS".into())?;
        x.colon = load("WICOLON".into())?;
        x.timepatch = load("WITIME".into())?;
        x.sucks = load("WISUCKS".into())?;
        x.par = load("WIPAR".into())?;
        load("WIKILRS".into())?;
        load("WIVCTMS".into())?;
        load("WIMSTT".into())?;
        for i in 0..MAXPLAYERS {
            load(format!("STPB{i}"))?;
            load(format!("WIBP{}", i + 1))?;
        }
        let bg = if commercial || (retail && epsd == 3) { "INTERPIC".to_string() } else { format!("WIMAP{epsd}") };
        x.background = load(bg)?;
        load("STFST01".into())?;
        load("STFDEAD0".into())?;
        self.gfx = x;
        Ok(())
    }

    fn anims_active(&self, g: &Game) -> bool {
        g.world.gamemode != GameMode::Commercial && self.wbs.epsd <= 2
    }

    /// `WI_initAnimatedBack`.
    fn init_animated_back(&mut self, g: &mut Game) {
        if !self.anims_active(g) {
            return;
        }
        let bcnt = self.bcnt;
        for a in self.anims[self.wbs.epsd as usize].iter_mut() {
            // init variables
            a.ctr = -1;
            // specify the next time to draw it
            match a.type_ {
                AnimType::Always => a.nexttic = bcnt + 1 + (g.world.rnd.m_random() % a.period),
                AnimType::Level => a.nexttic = bcnt + 1,
            }
        }
    }

    /// `WI_updateAnimatedBack`.
    fn update_animated_back(&mut self, g: &Game) {
        if !self.anims_active(g) {
            return;
        }
        let (bcnt, next, statcount) = (self.bcnt, self.wbs.next, self.state == WiState::StatCount);
        for (i, a) in self.anims[self.wbs.epsd as usize].iter_mut().enumerate() {
            if bcnt == a.nexttic {
                match a.type_ {
                    AnimType::Always => {
                        a.ctr += 1;
                        if a.ctr >= a.nanims {
                            a.ctr = 0;
                        }
                        a.nexttic = bcnt + a.period;
                    }
                    AnimType::Level => {
                        // gawd-awful hack for level anims
                        if !(statcount && i == 7) && next == a.data1 {
                            a.ctr += 1;
                            if a.ctr == a.nanims {
                                a.ctr -= 1;
                            }
                            a.nexttic = bcnt + a.period;
                        }
                    }
                }
            }
        }
    }

    fn sound(g: &mut Game, sfx: i32) {
        g.world.start_sound(SoundOrigin::None, sfx);
    }

    /// `WI_updateStats`.
    fn update_stats(&mut self, g: &mut Game) {
        self.update_animated_back(g);
        let p = self.wbs.plyr;
        let kills = (p.skills * 100) / self.wbs.maxkills;
        let items = (p.sitems * 100) / self.wbs.maxitems;
        let secret = (p.ssecret * 100) / self.wbs.maxsecret;
        let stime = p.stime / TICRATE;
        let par = self.wbs.partime / TICRATE;
        if self.acceleratestage && self.sp_state != 10 {
            self.acceleratestage = false;
            self.cnt_kills = kills;
            self.cnt_items = items;
            self.cnt_secret = secret;
            self.cnt_time = stime;
            self.cnt_par = par;
            Self::sound(g, sounds::SFX_BAREXP);
            self.sp_state = 10;
        }
        let pistol = self.bcnt & 3 == 0;
        match self.sp_state {
            2 => {
                self.cnt_kills += 2;
                if pistol {
                    Self::sound(g, sounds::SFX_PISTOL);
                }
                if self.cnt_kills >= kills {
                    self.cnt_kills = kills;
                    Self::sound(g, sounds::SFX_BAREXP);
                    self.sp_state += 1;
                }
            }
            4 => {
                self.cnt_items += 2;
                if pistol {
                    Self::sound(g, sounds::SFX_PISTOL);
                }
                if self.cnt_items >= items {
                    self.cnt_items = items;
                    Self::sound(g, sounds::SFX_BAREXP);
                    self.sp_state += 1;
                }
            }
            6 => {
                self.cnt_secret += 2;
                if pistol {
                    Self::sound(g, sounds::SFX_PISTOL);
                }
                if self.cnt_secret >= secret {
                    self.cnt_secret = secret;
                    Self::sound(g, sounds::SFX_BAREXP);
                    self.sp_state += 1;
                }
            }
            8 => {
                if pistol {
                    Self::sound(g, sounds::SFX_PISTOL);
                }
                self.cnt_time += 3;
                if self.cnt_time >= stime {
                    self.cnt_time = stime;
                }
                self.cnt_par += 3;
                if self.cnt_par >= par {
                    self.cnt_par = par;
                    if self.cnt_time >= stime {
                        Self::sound(g, sounds::SFX_BAREXP);
                        self.sp_state += 1;
                    }
                }
            }
            10 => {
                if self.acceleratestage {
                    Self::sound(g, sounds::SFX_SGCOCK);
                    if g.world.gamemode == GameMode::Commercial {
                        self.init_no_state();
                    } else {
                        // WI_initShowNextLoc
                        self.state = WiState::ShowNextLoc;
                        self.acceleratestage = false;
                        self.cnt = SHOWNEXTLOCDELAY * TICRATE;
                        self.init_animated_back(g);
                    }
                }
            }
            s if s & 1 != 0 => {
                self.cnt_pause -= 1;
                if self.cnt_pause == 0 {
                    self.sp_state += 1;
                    self.cnt_pause = TICRATE;
                }
            }
            _ => {}
        }
    }

    /// `WI_initNoState`.
    fn init_no_state(&mut self) {
        self.state = WiState::NoState;
        self.acceleratestage = false;
        self.cnt = 10;
    }

    /// `WI_checkForAccelerate`.
    fn check_for_accelerate(&mut self, g: &mut Game) {
        for i in 0..MAXPLAYERS {
            if !g.world.playeringame[i] {
                continue;
            }
            let p = &mut g.world.players[i];
            if p.cmd.buttons & BT_ATTACK != 0 {
                if p.attackdown == 0 {
                    self.acceleratestage = true;
                }
                p.attackdown = 1;
            } else {
                p.attackdown = 0;
            }
            if p.cmd.buttons & BT_USE != 0 {
                if p.usedown == 0 {
                    self.acceleratestage = true;
                }
                p.usedown = 1;
            } else {
                p.usedown = 0;
            }
        }
    }

    /// `WI_Ticker`. Returns `Next::WorldDone` when it called `G_WorldDone`.
    pub fn ticker(&mut self, g: &mut Game) -> Result<Next, WadError> {
        // counter for general background animation
        self.bcnt += 1;
        if self.bcnt == 1 {
            // intermission music
            if g.world.gamemode == GameMode::Commercial {
                g.change_music(sounds::MUS_DM2INT, true)?;
            } else {
                g.change_music(sounds::MUS_INTER, true)?;
            }
        }
        self.check_for_accelerate(g);
        match self.state {
            WiState::StatCount => self.update_stats(g),
            WiState::ShowNextLoc => {
                // WI_updateShowNextLoc
                self.update_animated_back(g);
                self.cnt -= 1;
                if self.cnt == 0 || self.acceleratestage {
                    self.init_no_state();
                } else {
                    self.snl_pointeron = (self.cnt & 31) < 20;
                }
            }
            WiState::NoState => {
                // WI_updateNoState
                self.update_animated_back(g);
                self.cnt -= 1;
                if self.cnt == 0 {
                    return Ok(Next::WorldDone);
                }
            }
        }
        Ok(Next::Stay)
    }

    pub fn next_map(&self) -> i32 {
        self.wbs.next
    }

    /// `WI_Drawer` (single player).
    pub fn drawer(&mut self, screen: &mut [u8], gamemode: GameMode) -> Result<(), WadError> {
        let commercial = gamemode == GameMode::Commercial;
        match self.state {
            WiState::StatCount => self.draw_stats(screen, commercial),
            WiState::ShowNextLoc => self.draw_show_next_loc(screen, commercial),
            WiState::NoState => {
                self.snl_pointeron = true;
                self.draw_show_next_loc(screen, commercial)
            }
        }
    }

    /// `WI_drawLF`: "<Levelname> Finished!".
    fn draw_lf(&self, screen: &mut [u8], commercial: bool) -> Result<(), WadError> {
        let x = &self.gfx;
        let mut y = WI_TITLEY;
        let last = self.wbs.last;
        if !commercial || last < NUMCMAPS {
            let l = lname(x, last)?;
            l.draw(screen, (320 - l.width()) / 2, y)?;
            y += (5 * l.height()) / 4;
            x.finished.draw(screen, (320 - x.finished.width()) / 2, y)?;
        } else if last > NUMCMAPS {
            // Doom bombs out here with a Bad V_DrawPatch error.
            return Err(WadError(format!(
                "Bad V_DrawPatch x={} y={} patch.width=320 patch.height=200 topoffset=1 leftoffset=1",
                -1,
                y - 1
            )));
        }
        Ok(())
    }

    /// `WI_drawEL`: "Entering <LevelName>".
    fn draw_el(&self, screen: &mut [u8]) -> Result<(), WadError> {
        let x = &self.gfx;
        let mut y = WI_TITLEY;
        x.entering.draw(screen, (320 - x.entering.width()) / 2, y)?;
        let l = lname(x, self.wbs.next)?;
        y += (5 * l.height()) / 4;
        l.draw(screen, (320 - l.width()) / 2, y)
    }

    /// `WI_drawOnLnode`: the first of `c` that fits.
    fn draw_on_lnode(&self, screen: &mut [u8], n: i32, c: &[&Patch]) -> Result<(), WadError> {
        let Some(&(nx, ny)) = LNODES.get(self.wbs.epsd as usize).and_then(|e| e.get(n as usize)) else {
            return Ok(());
        };
        for p in c.iter().take(2) {
            let left = nx - p.leftoffset();
            let top = ny - p.topoffset();
            let right = left + p.width();
            let bottom = top + p.height();
            if left >= 0 && right < 320 && top >= 0 && bottom < 200 {
                return p.draw(screen, nx, ny);
            }
        }
        // "Could not place patch on level %d" goes to stdout only
        Ok(())
    }

    /// `WI_drawAnimatedBack`.
    fn draw_animated_back(&self, screen: &mut [u8], commercial: bool) -> Result<(), WadError> {
        if commercial || self.wbs.epsd > 2 {
            return Ok(());
        }
        for (a, ps) in self.anims[self.wbs.epsd as usize].iter().zip(&self.gfx.anims) {
            if a.ctr >= 0 {
                if let Some(p) = ps.get(a.ctr as usize) {
                    p.draw(screen, a.x, a.y)?;
                }
            }
        }
        Ok(())
    }

    /// `WI_drawNum`: returns the new x.
    fn draw_num(&self, screen: &mut [u8], mut x: i32, y: i32, mut n: i32, mut digits: i32) -> Result<i32, WadError> {
        let num = &self.gfx.num;
        let fontwidth = num[0].width();
        if digits < 0 {
            if n == 0 {
                digits = 1; // make variable-length zeros 1 digit long
            } else {
                digits = 0;
                let mut temp = n;
                while temp != 0 {
                    temp /= 10;
                    digits += 1;
                }
            }
        }
        let neg = n < 0;
        if neg {
            n = n.wrapping_neg();
        }
        // if non-number, do not draw it
        if n == 1994 {
            return Ok(0);
        }
        while digits > 0 {
            digits -= 1;
            x -= fontwidth;
            num[(n % 10).unsigned_abs() as usize].draw(screen, x, y)?;
            n /= 10;
        }
        if neg {
            x -= 8;
            self.gfx.wiminus.draw(screen, x, y)?;
        }
        Ok(x)
    }

    /// `WI_drawPercent`.
    fn draw_percent(&self, screen: &mut [u8], x: i32, y: i32, p: i32) -> Result<(), WadError> {
        if p < 0 {
            return Ok(());
        }
        self.gfx.percent.draw(screen, x, y)?;
        self.draw_num(screen, x, y, p, -1)?;
        Ok(())
    }

    /// `WI_drawTime`.
    fn draw_time(&self, screen: &mut [u8], mut x: i32, y: i32, t: i32) -> Result<(), WadError> {
        if t < 0 {
            return Ok(());
        }
        let colon = &self.gfx.colon;
        if t <= 61 * 59 {
            let mut div = 1;
            loop {
                let n = (t / div) % 60;
                x = self.draw_num(screen, x, y, n, 2)? - colon.width();
                div *= 60;
                if div == 60 || t / div != 0 {
                    colon.draw(screen, x, y)?;
                }
                if t / div == 0 {
                    break;
                }
            }
        } else {
            // "sucks"
            let s = &self.gfx.sucks;
            s.draw(screen, x - s.width(), y)?;
        }
        Ok(())
    }

    /// `WI_drawStats`.
    fn draw_stats(&self, screen: &mut [u8], commercial: bool) -> Result<(), WadError> {
        let x = &self.gfx;
        let lh = (3 * x.num[0].height()) / 2;
        x.background.draw(screen, 0, 0)?;
        self.draw_animated_back(screen, commercial)?;
        self.draw_lf(screen, commercial)?;
        x.kills.draw(screen, SP_STATSX, SP_STATSY)?;
        self.draw_percent(screen, 320 - SP_STATSX, SP_STATSY, self.cnt_kills)?;
        x.items.draw(screen, SP_STATSX, SP_STATSY + lh)?;
        self.draw_percent(screen, 320 - SP_STATSX, SP_STATSY + lh, self.cnt_items)?;
        x.sp_secret.draw(screen, SP_STATSX, SP_STATSY + 2 * lh)?;
        self.draw_percent(screen, 320 - SP_STATSX, SP_STATSY + 2 * lh, self.cnt_secret)?;
        x.timepatch.draw(screen, SP_TIMEX, SP_TIMEY)?;
        self.draw_time(screen, 320 / 2 - SP_TIMEX, SP_TIMEY, self.cnt_time)?;
        if self.wbs.epsd < 3 {
            x.par.draw(screen, 320 / 2 + SP_TIMEX, SP_TIMEY)?;
            self.draw_time(screen, 320 - SP_TIMEX, SP_TIMEY, self.cnt_par)?;
        }
        Ok(())
    }

    /// `WI_drawShowNextLoc`.
    fn draw_show_next_loc(&self, screen: &mut [u8], commercial: bool) -> Result<(), WadError> {
        let x = &self.gfx;
        x.background.draw(screen, 0, 0)?;
        self.draw_animated_back(screen, commercial)?;
        if !commercial {
            if self.wbs.epsd > 2 {
                return self.draw_el(screen);
            }
            let last = if self.wbs.last == 8 { self.wbs.next - 1 } else { self.wbs.last };
            // draw a splat on taken cities.
            for i in 0..=last {
                self.draw_on_lnode(screen, i, &[&x.splat])?;
            }
            // splat the secret level?
            if self.wbs.didsecret {
                self.draw_on_lnode(screen, 8, &[&x.splat])?;
            }
            // draw flashing ptr
            if self.snl_pointeron {
                self.draw_on_lnode(screen, self.wbs.next, &[&x.yah[0], &x.yah[1]])?;
            }
        }
        // draws which level you are entering..
        if !commercial || self.wbs.next != 30 {
            self.draw_el(screen)?;
        }
        Ok(())
    }
}

/// `lnames[n]` (an index past the loaded names reads a null pointer in C).
fn lname(x: &WiGfx, n: i32) -> Result<&Patch, WadError> {
    usize::try_from(n)
        .ok()
        .and_then(|n| x.lnames.get(n))
        .ok_or_else(|| WadError(format!("intermission: no level name patch {n}")))
}

impl Finale {
    /// `F_StartFinale` (the caller sets `gamestate`, `viewactive` and
    /// `automapactive`).
    pub fn start(&mut self, g: &mut Game) -> Result<(), WadError> {
        g.world.gameaction = GA_NOTHING;
        let commercial = g.world.gamemode == GameMode::Commercial;
        if commercial {
            g.change_music(sounds::MUS_READ_M, true)?;
        } else {
            g.change_music(sounds::MUS_VICTOR, true)?;
        }
        // Find the right screen and set the text and background
        for &(c, episode, level, flat, text) in TEXTSCREENS.iter() {
            if c == commercial && (commercial || g.world.gameepisode == episode) && g.world.gamemap == level {
                self.text = text;
                self.flat = flat;
            }
        }
        self.stage = FinaleStage::Text;
        self.count = 0;
        Ok(())
    }

    /// `F_Responder`: true when the finale ate the event.
    pub fn responder(&mut self, g: &mut Game, keydown: bool) -> bool {
        if self.stage != FinaleStage::Cast {
            return false;
        }
        // F_CastResponder
        if !keydown {
            return false;
        }
        if self.castdeath {
            return true; // already in dying frames
        }
        // go into death frame
        let mi = g.world.mobjinfo[CASTORDER[self.castnum] as usize].clone();
        self.castdeath = true;
        self.caststate = mi.deathstate;
        self.casttics = g.world.states[self.caststate as usize].tics;
        self.castframes = 0;
        self.castattacking = false;
        if mi.deathsound != 0 {
            g.world.start_sound(SoundOrigin::None, mi.deathsound);
        }
        true
    }

    /// `F_Ticker`.
    pub fn ticker(&mut self, g: &mut Game) -> Result<Next, WadError> {
        let mut next = Next::Stay;
        // check for skipping
        if g.world.gamemode == GameMode::Commercial && self.count > 50 {
            // go on to the next level
            if (0..MAXPLAYERS).any(|i| g.world.players[i].cmd.buttons != 0) {
                if g.world.gamemap == 30 {
                    self.start_cast(g)?;
                    next = Next::ForceWipe;
                } else {
                    g.world.gameaction = GA_WORLDDONE;
                }
            }
        }
        // advance animation
        self.count += 1;
        if self.stage == FinaleStage::Cast {
            self.cast_ticker(g);
            return Ok(next);
        }
        if g.world.gamemode == GameMode::Commercial {
            return Ok(next);
        }
        if self.stage == FinaleStage::Text && self.count as usize > self.text.len() * TEXTSPEED + TEXTWAIT {
            self.count = 0;
            self.stage = FinaleStage::ArtScreen;
            next = Next::ForceWipe; // force a wipe
            if g.world.gameepisode == 3 {
                // S_StartMusic (mus_bunny)
                g.change_music(sounds::MUS_BUNNY, false)?;
            }
        }
        Ok(next)
    }

    /// `F_StartCast` (the caller forces a wipe).
    fn start_cast(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.castnum = 0;
        self.caststate = g.world.mobjinfo[CASTORDER[0] as usize].seestate;
        self.casttics = g.world.states[self.caststate as usize].tics;
        self.castdeath = false;
        self.stage = FinaleStage::Cast;
        self.castframes = 0;
        self.castonmelee = 0;
        self.castattacking = false;
        g.change_music(sounds::MUS_EVIL, true)
    }

    /// `F_CastTicker`.
    fn cast_ticker(&mut self, g: &mut Game) {
        use info::*;
        self.casttics -= 1;
        if self.casttics > 0 {
            return; // not time to change state yet
        }
        let cur = g.world.states[self.caststate as usize].clone();
        let mut stopattack = false;
        if cur.tics == -1 || cur.nextstate == S_NULL {
            // switch from deathstate to next monster
            self.castnum += 1;
            self.castdeath = false;
            if self.castnum == CASTORDER.len() {
                self.castnum = 0;
            }
            let mi = g.world.mobjinfo[CASTORDER[self.castnum] as usize].clone();
            if mi.seesound != 0 {
                g.world.start_sound(SoundOrigin::None, mi.seesound);
            }
            self.caststate = mi.seestate;
            self.castframes = 0;
        } else if self.caststate == S_PLAY_ATK1 {
            stopattack = true; // Oh, gross hack!
        } else {
            // just advance to next state in animation
            let st = cur.nextstate;
            self.caststate = st;
            self.castframes += 1;
            // sound hacks....
            let sfx = match st {
                S_PLAY_ATK1 => sounds::SFX_DSHTGN,
                S_POSS_ATK2 => sounds::SFX_PISTOL,
                S_SPOS_ATK2 => sounds::SFX_SHOTGN,
                S_VILE_ATK2 => sounds::SFX_VILATK,
                S_SKEL_FIST2 => sounds::SFX_SKESWG,
                S_SKEL_FIST4 => sounds::SFX_SKEPCH,
                S_SKEL_MISS2 => sounds::SFX_SKEATK,
                S_FATT_ATK8 | S_FATT_ATK5 | S_FATT_ATK2 => sounds::SFX_FIRSHT,
                S_CPOS_ATK2 | S_CPOS_ATK3 | S_CPOS_ATK4 => sounds::SFX_SHOTGN,
                S_TROO_ATK3 => sounds::SFX_CLAW,
                S_SARG_ATK2 => sounds::SFX_SGTATK,
                S_BOSS_ATK2 | S_BOS2_ATK2 | S_HEAD_ATK2 => sounds::SFX_FIRSHT,
                S_SKULL_ATK2 => sounds::SFX_SKLATK,
                S_SPID_ATK2 | S_SPID_ATK3 => sounds::SFX_SHOTGN,
                S_BSPI_ATK2 => sounds::SFX_PLASMA,
                S_CYBER_ATK2 | S_CYBER_ATK4 | S_CYBER_ATK6 => sounds::SFX_RLAUNC,
                S_PAIN_ATK3 => sounds::SFX_SKLATK,
                _ => 0,
            };
            if sfx != 0 {
                g.world.start_sound(SoundOrigin::None, sfx);
            }
        }
        let mi = g.world.mobjinfo[CASTORDER[self.castnum] as usize].clone();
        if !stopattack && self.castframes == 12 {
            // go into attack frame
            self.castattacking = true;
            self.caststate = if self.castonmelee != 0 { mi.meleestate } else { mi.missilestate };
            self.castonmelee ^= 1;
            if self.caststate == S_NULL {
                self.caststate = if self.castonmelee != 0 { mi.meleestate } else { mi.missilestate };
            }
        }
        if stopattack || (self.castattacking && (self.castframes == 24 || self.caststate == mi.seestate)) {
            self.castattacking = false;
            self.castframes = 0;
            self.caststate = mi.seestate;
        }
        self.casttics = g.world.states[self.caststate as usize].tics;
        if self.casttics == -1 {
            self.casttics = 15;
        }
    }

    /// `F_Drawer`.
    pub fn drawer(&mut self, screen: &mut [u8], g: &mut Game, font: &[Patch]) -> Result<(), WadError> {
        match self.stage {
            FinaleStage::Cast => self.cast_drawer(screen, g, font),
            FinaleStage::Text => self.text_write(screen, g, font),
            FinaleStage::ArtScreen => self.art_screen_drawer(screen, g),
        }
    }

    /// `F_TextWrite`.
    fn text_write(&self, screen: &mut [u8], g: &mut Game, font: &[Patch]) -> Result<(), WadError> {
        // erase the entire screen to a tiled background
        let lump = g.wad.get_num_for_name(self.flat.as_bytes())?;
        let src = g.wad.cache_lump_num(lump)?;
        for y in 0..200usize {
            for x in 0..320usize {
                screen[y * 320 + x] = src.get(((y & 63) << 6) + (x & 63)).copied().unwrap_or(0);
            }
        }
        // draw some of the text onto the screen
        let (mut cx, mut cy) = (10, 10);
        let mut count = (self.count - 10) / TEXTSPEED as i32;
        if count < 0 {
            count = 0;
        }
        let mut ch = self.text.bytes();
        while count != 0 {
            count -= 1;
            let Some(c) = ch.next() else { break };
            if c == b'\n' {
                cx = 10;
                cy += 11;
                continue;
            }
            let c = i32::from(c.to_ascii_uppercase()) - HU_FONTSTART;
            if !(0..=HU_FONTSIZE).contains(&c) {
                cx += 4;
                continue;
            }
            let f = hu_font(font, c)?;
            let w = f.width();
            if cx + w > 320 {
                break;
            }
            f.draw(screen, cx, cy)?;
            cx += w;
        }
        Ok(())
    }

    /// `F_CastPrint`.
    fn cast_print(screen: &mut [u8], text: &str, font: &[Patch]) -> Result<(), WadError> {
        // find width
        let mut width = 0;
        for c in text.bytes() {
            let c = i32::from(c.to_ascii_uppercase()) - HU_FONTSTART;
            if !(0..=HU_FONTSIZE).contains(&c) {
                width += 4;
                continue;
            }
            width += hu_font(font, c)?.width();
        }
        // draw it
        let mut cx = 160 - width / 2;
        for c in text.bytes() {
            let c = i32::from(c.to_ascii_uppercase()) - HU_FONTSTART;
            if !(0..=HU_FONTSIZE).contains(&c) {
                cx += 4;
                continue;
            }
            let f = hu_font(font, c)?;
            f.draw(screen, cx, 180)?;
            cx += f.width();
        }
        Ok(())
    }

    /// `F_CastDrawer`.
    fn cast_drawer(&self, screen: &mut [u8], g: &mut Game, font: &[Patch]) -> Result<(), WadError> {
        // erase the entire screen to a background
        Patch::load(&mut g.wad, b"BOSSBACK")?.draw(screen, 0, 0)?;
        Self::cast_print(screen, ft::CAST_NAMES[self.castnum], font)?;
        // draw the current frame in the middle of the screen
        let st = g.world.states[self.caststate as usize].clone();
        let sprframe = g
            .rd
            .sprites
            .get(st.sprite as usize)
            .and_then(|d| d.frames.get((st.frame & 0x7fff) as usize))
            .copied()
            .ok_or_else(|| WadError(format!("F_CastDrawer: no frame {} {}", st.sprite, st.frame)))?;
        let lump = i32::from(sprframe.lump[0]) + g.rd.firstspritelump;
        let patch = g.wad.cache_lump_num(lump)?.to_vec();
        crate::video::draw_patch(screen, 160, 170, &patch, sprframe.flip[0] != 0)
    }

    /// `F_ArtScreenDrawer`.
    fn art_screen_drawer(&mut self, screen: &mut [u8], g: &mut Game) -> Result<(), WadError> {
        let name: &[u8] = match g.world.gameepisode {
            3 => return self.bunny_scroll(screen, g),
            1 if g.world.gamemode == GameMode::Retail => b"CREDIT",
            1 => b"HELP2",
            2 => b"VICTORY2",
            4 => b"ENDPIC",
            _ => return Ok(()),
        };
        Patch::load(&mut g.wad, name)?.draw(screen, 0, 0)
    }

    /// `F_BunnyScroll`.
    fn bunny_scroll(&mut self, screen: &mut [u8], g: &mut Game) -> Result<(), WadError> {
        let p1 = Patch::load(&mut g.wad, b"PFUB2")?;
        let p2 = Patch::load(&mut g.wad, b"PFUB1")?;
        let scrolled = (320 - (self.count - 230) / 2).clamp(0, 320);
        for x in 0..320 {
            if x + scrolled < 320 {
                draw_patch_col(screen, x, &p1, x + scrolled);
            } else {
                draw_patch_col(screen, x, &p2, x + scrolled - 320);
            }
        }
        if self.count < 1130 {
            return Ok(());
        }
        let (x, y) = ((320 - 13 * 8) / 2, (200 - 8 * 8) / 2);
        if self.count < 1180 {
            Patch::load(&mut g.wad, b"END0")?.draw(screen, x, y)?;
            self.laststage = 0;
            return Ok(());
        }
        let stage = ((self.count - 1180) / 5).min(6);
        if stage > self.laststage {
            g.world.start_sound(SoundOrigin::None, sounds::SFX_PISTOL);
            self.laststage = stage;
        }
        Patch::load(&mut g.wad, format!("END{stage}").as_bytes())?.draw(screen, x, y)
    }
}

/// `F_DrawPatchCol`.
fn draw_patch_col(screen: &mut [u8], x: i32, p: &Patch, col: i32) {
    let d = &p.data;
    let byte = |at: usize| d.get(at).copied().unwrap_or(0xff);
    let at = 8 + 4 * col as usize;
    let Some(ofs) = d.get(at..at + 4) else { return };
    let mut column = u32::from_le_bytes([ofs[0], ofs[1], ofs[2], ofs[3]]) as usize;
    loop {
        let topdelta = byte(column);
        if topdelta == 0xff {
            break;
        }
        let length = byte(column + 1) as usize;
        let mut dest = x as usize + topdelta as usize * 320;
        for k in 0..length {
            if let Some(s) = screen.get_mut(dest) {
                *s = byte(column + 3 + k);
            }
            dest += 320;
        }
        column += length + 4;
    }
}

/// `hu_font[c]`; `c == HU_FONTSIZE` reads past the array in C.
fn hu_font(font: &[Patch], c: i32) -> Result<&Patch, WadError> {
    font.get(c as usize).ok_or_else(|| WadError(format!("hu_font[{c}] is past the font")))
}

/// The intermission and finale tables above are copies of the original's;
/// these tests read the C sources in `ref/` and check every entry.
#[cfg(test)]
mod tests {
    use super::*;

    fn c_source(file: &str) -> String {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../ref/doomgeneric/doomgeneric").join(file);
        std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    /// The text from `start` to the end of its initializer (`};`), with
    /// comments removed.
    fn block(src: &str, start: &str) -> String {
        let i = src.find(start).unwrap_or_else(|| panic!("{start} not found"));
        let body = &src[i + start.len()..];
        let body = &body[..body.find("};").expect("end of initializer")];
        let mut out = String::new();
        for line in body.lines() {
            out.push_str(line.split("//").next().unwrap_or(""));
            out.push('\n');
        }
        out
    }

    fn ints(s: &str) -> Vec<i32> {
        s.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).map(|t| t.parse().unwrap()).collect()
    }

    /// The string a `#define NAME "..."\ "..."` expands to.
    fn define_string(src: &str, name: &str) -> String {
        let key = format!("#define {name}");
        let i = src.find(&key).unwrap_or_else(|| panic!("{key} not found"));
        let mut s = String::new();
        let mut rest = &src[i + key.len()..];
        loop {
            let line_end = rest.find('\n').unwrap_or(rest.len());
            let line = &rest[..line_end];
            let mut chars = line.chars();
            let mut inside = false;
            while let Some(c) = chars.next() {
                match (inside, c) {
                    (false, '"') => inside = true,
                    (true, '"') => inside = false,
                    (true, '\\') => match chars.next() {
                        Some('n') => s.push('\n'),
                        Some(o) => s.push(o),
                        None => {}
                    },
                    (true, c) => s.push(c),
                    _ => {}
                }
            }
            if !line.trim_end().ends_with('\\') || line_end == rest.len() {
                return s;
            }
            rest = &rest[line_end + 1..];
        }
    }

    #[test]
    fn par_times_match_g_game_c() {
        let src = c_source("g_game.c");
        let pars = ints(&block(&src, "int pars[4][10] ="));
        // Episode 0 is `{0}`: one value written, the rest zero.
        assert_eq!(pars.len(), 1 + 3 * 10);
        let mut want = vec![0; 10];
        want.extend_from_slice(&pars[1..]);
        assert_eq!(PARS.iter().flatten().copied().collect::<Vec<_>>(), want);
        let cpars = ints(&block(&src, "int cpars[32] ="));
        assert_eq!(CPARS.to_vec(), cpars);
    }

    #[test]
    fn level_nodes_match_wi_stuff_c() {
        let src = c_source("wi_stuff.c");
        let v = ints(&block(&src, "static point_t lnodes[NUMEPISODES][NUMMAPS] ="));
        let ours: Vec<i32> = LNODES.iter().flatten().flat_map(|&(x, y)| [x, y]).collect();
        assert_eq!(ours, v);
    }

    #[test]
    fn animations_match_wi_stuff_c() {
        let src = c_source("wi_stuff.c");
        for epsd in 0..3 {
            let b = block(&src, &format!("static anim_t epsd{epsd}animinfo[] ="));
            let rows: Vec<&str> = b.lines().map(str::trim).filter(|l| l.starts_with("ANIM(")).collect();
            let ours = anims_for(epsd);
            assert_eq!(ours.len(), rows.len(), "episode {epsd}");
            for (a, row) in ours.iter().zip(&rows) {
                let args: Vec<&str> = row["ANIM(".len()..row.rfind(')').unwrap()].split(',').map(str::trim).collect();
                let ty = if args[0] == "ANIM_ALWAYS" { AnimType::Always } else { AnimType::Level };
                let period = match args[1] {
                    "TICRATE/3" => TICRATE / 3,
                    "TICRATE/4" => TICRATE / 4,
                    other => panic!("period {other}"),
                };
                let n: Vec<i32> = args[2..].iter().map(|t| t.parse().unwrap()).collect();
                assert_eq!((a.type_, a.period, a.nanims, a.x, a.y, a.data1), (ty, period, n[0], n[1], n[2], n[3]), "episode {epsd}: {row}");
            }
        }
    }

    #[test]
    fn cast_matches_f_finale_c() {
        let src = c_source("f_finale.c");
        let names = c_source("d_englsh.h");
        let info_h = c_source("info.h");
        let types = &info_h[info_h.find("MT_PLAYER,").unwrap()..];
        let types: Vec<&str> = types[..types.find("NUMMOBJTYPES").unwrap()]
            .split(',')
            .map(|t| t.split("//").next().unwrap().trim())
            .filter(|t| t.starts_with("MT_"))
            .collect();
        let b = block(&src, "castorder[] = {");
        let rows: Vec<(&str, &str)> = b
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("{CC_"))
            .map(|l| {
                let (cc, mt) = l.trim_start_matches('{').split_once(',').unwrap();
                (cc.trim(), mt.trim().trim_end_matches(&['}', ','][..]).trim())
            })
            .collect();
        assert_eq!(rows.len(), CASTORDER.len());
        for (i, (cc, mt)) in rows.iter().enumerate() {
            assert_eq!(ft::CAST_NAMES[i], define_string(&names, cc), "{cc}");
            let idx = types.iter().position(|t| t == mt).unwrap_or_else(|| panic!("{mt}")) as i32;
            assert_eq!(CASTORDER[i], idx, "{mt}");
        }
    }

    #[test]
    fn text_screens_match_f_finale_c() {
        let src = c_source("f_finale.c");
        let texts = c_source("d_englsh.h");
        let b = block(&src, "static textscreen_t textscreens[] =");
        let rows: Vec<Vec<&str>> = b
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("{ doom,") || l.starts_with("{ doom2,"))
            .map(|l| l.trim_matches(&['{', '}', ','][..]).split(',').map(str::trim).collect())
            .collect();
        assert_eq!(rows.len(), TEXTSCREENS.len());
        for (&(commercial, ep, map, flat, text), r) in TEXTSCREENS.iter().zip(&rows) {
            assert_eq!(commercial, r[0] == "doom2", "{r:?}");
            assert_eq!((ep, map), (r[1].parse().unwrap(), r[2].parse().unwrap()), "{r:?}");
            assert_eq!(flat, r[3].trim_matches('"'), "{r:?}");
            assert_eq!(text, define_string(&texts, r[4]), "{}", r[4]);
        }
    }
}
