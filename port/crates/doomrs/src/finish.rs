//! Finishing a level, as far as the simulation, the sounds and the clock
//! see it: `G_DoCompleted`, `G_WorldDone`, `G_PlayerFinishLevel`
//! (g_game.c), the intermission's ticker (wi_stuff.c `WI_Start`,
//! `WI_Ticker`, the stats count, the animated backgrounds' random numbers)
//! and the finale's ticker (f_finale.c `F_StartFinale`, `F_Ticker`).
//! Drawing is not ported: none of it changes the game state, except the
//! bunny scroll's sounds (E3 end), which are reported as not ported.

use crate::game::Game;
use crate::sounds;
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

/// `strlen` of the finale texts E1TEXT..E4TEXT (d_englsh.h).
const E_TEXT_LEN: [usize; 4] = [440, 466, 492, 503];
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
    period: i32,
    nanims: i32,
    data1: i32,
    nexttic: i32,
    ctr: i32,
}

const fn anim(type_: AnimType, period: i32, nanims: i32, data1: i32) -> Anim {
    Anim { type_, period, nanims, data1, nexttic: 0, ctr: 0 }
}

fn anims_for(epsd: i32) -> Vec<Anim> {
    use AnimType::*;
    let p = TICRATE / 3;
    match epsd {
        0 => vec![anim(Always, p, 3, 0); 10],
        1 => vec![
            anim(Level, p, 1, 1),
            anim(Level, p, 1, 2),
            anim(Level, p, 1, 3),
            anim(Level, p, 1, 4),
            anim(Level, p, 1, 5),
            anim(Level, p, 1, 6),
            anim(Level, p, 1, 7),
            anim(Level, p, 3, 8),
            anim(Level, p, 1, 8),
        ],
        2 => {
            let mut v = vec![anim(Always, p, 3, 0); 5];
            v.push(anim(Always, TICRATE / 4, 3, 0));
            v
        }
        _ => Vec::new(),
    }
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
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FinaleStage {
    Text,
    ArtScreen,
}

/// The finale's state (f_finale.c statics).
#[derive(Clone, Debug)]
pub struct Finale {
    stage: FinaleStage,
    count: i32,
    textlen: usize,
}

impl Default for Finale {
    fn default() -> Self {
        Finale { stage: FinaleStage::Text, count: 0, textlen: 0 }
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
pub fn do_completed(g: &mut Game) -> Option<WbStart> {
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
    pub fn start(&mut self, g: &mut Game, wbs: WbStart) {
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
    pub fn ticker(&mut self, g: &mut Game) -> Result<Next, crate::wad::WadError> {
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
}

impl Finale {
    /// `F_StartFinale`.
    pub fn start(&mut self, g: &mut Game) -> Result<(), crate::wad::WadError> {
        g.world.gameaction = GA_NOTHING;
        if g.world.gamemode == GameMode::Commercial {
            g.change_music(sounds::MUS_READ_M, true)?;
        } else {
            g.change_music(sounds::MUS_VICTOR, true)?;
        }
        // Find the right screen and set the text and background
        self.textlen = 0;
        if g.world.gamemode != GameMode::Commercial && g.world.gamemap == 8 {
            if let Some(&l) = E_TEXT_LEN.get((g.world.gameepisode - 1) as usize) {
                self.textlen = l;
            }
        }
        self.stage = FinaleStage::Text;
        self.count = 0;
        Ok(())
    }

    /// `F_Ticker`.
    pub fn ticker(&mut self, g: &mut Game) -> Result<Next, crate::wad::WadError> {
        let w = &mut g.world;
        let mut next = Next::Stay;
        // check for skipping
        if w.gamemode == GameMode::Commercial && self.count > 50 {
            // go on to the next level
            if (0..MAXPLAYERS).any(|i| w.players[i].cmd.buttons != 0) {
                if w.gamemap == 30 {
                    w.missing("F_StartCast");
                    return Ok(Next::Stay);
                }
                w.gameaction = GA_WORLDDONE;
            }
        }
        // advance animation
        self.count += 1;
        if w.gamemode == GameMode::Commercial {
            return Ok(next);
        }
        if self.stage == FinaleStage::Text && self.count as usize > self.textlen * TEXTSPEED + TEXTWAIT {
            self.count = 0;
            self.stage = FinaleStage::ArtScreen;
            next = Next::ForceWipe; // force a wipe
            if w.gameepisode == 3 {
                // S_StartMusic (mus_bunny)
                g.change_music(sounds::MUS_BUNNY, false)?;
            }
        }
        if self.stage == FinaleStage::ArtScreen && g.world.gameepisode == 3 && self.count >= 1130 {
            g.world.missing("F_BunnyScroll sounds");
        }
        Ok(next)
    }
}
