//! The main loop as the harness drives it (d_main.c `D_DoomLoop`,
//! `doomgeneric_Tick`, `D_Display`; d_loop.c `TryRunTics`, `NetUpdate`,
//! `BuildNewTic`; g_game.c `G_Ticker`) under the virtual clock of
//! ref/harness/dg_harness.c, for the `sim` mode: the ticcmd of game tic M
//! comes from the script, and the state is dumped after every `G_Ticker`
//! in a level.

use std::fmt::Write as _;

use crate::dump::dump_state;
use crate::game::Game;
use crate::trace::Fnv64;
use crate::bsp::{render_player_view, ViewSize};
use crate::wad::WadError;
use crate::world::{TicCmd, MAXPLAYERS, PST_REBORN};

pub const GS_LEVEL: i32 = 0;
pub const GS_INTERMISSION: i32 = 1;
pub const GS_FINALE: i32 = 2;
pub const GS_DEMOSCREEN: i32 = 3;

const BACKUPTICS: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum GameAction {
    Nothing,
    LoadLevel,
    Completed,
    WorldDone,
    Victory,
}

/// `wbstartstruct_t` with the single player's `wbplayerstruct_t`.
#[derive(Clone, Copy, Debug, Default)]
struct Wbs {
    epsd: i32,
    next: i32,
    maxkills: i32,
    maxitems: i32,
    maxsecret: i32,
    partime: i32,
    skills: i32,
    sitems: i32,
    ssecret: i32,
    stime: i32,
}

const STATCOUNT: i32 = 0;
const SHOWNEXTLOC: i32 = 1;
const NOSTATE: i32 = 2;
const ANIM_ALWAYS: i32 = 0;
const ANIM_RANDOM: i32 = 1;
const ANIM_LEVEL: i32 = 2;

/// The intermission screen's state (wi_stuff.c).
#[derive(Clone, Debug, Default)]
struct Wi {
    wbs: Wbs,
    state: i32,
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
    /// (type, period, nanims, data1, data2, ctr, nexttic) per animation.
    anims: Vec<[i32; 7]>,
}

const PARS: [[i32; 10]; 4] = [
    [0; 10],
    [0, 30, 75, 120, 90, 165, 180, 180, 30, 165],
    [0, 90, 90, 90, 120, 90, 360, 240, 30, 170],
    [0, 90, 45, 90, 150, 90, 90, 165, 30, 135],
];
const CPARS: [i32; 32] = [
    30, 90, 120, 120, 90, 150, 120, 120, 270, 90, 210, 150, 150, 150, 210, 150, 420, 150, 210, 150, 240, 150, 180, 150, 150, 300,
    330, 420, 300, 180, 120, 30,
];
const F_STAGE_TEXT: i32 = 0;
const F_STAGE_ARTSCREEN: i32 = 1;

/// A game running under the harness's main loop.
pub struct Sim {
    pub g: Game,
    /// The view size of the default config (screenblocks 10, detail 0).
    vs: ViewSize,
    /// The script's ticcmds by game tic.
    pub cmds: Vec<TicCmd>,
    /// Dump the state after every `G_Ticker` in a level (`sim` mode).
    pub dump_tics: bool,
    pub gamestate: i32,
    gameaction: GameAction,
    pub framecount: i32,
    wipegamestate: i32,
    basetime: u32,
    maketic: i32,
    lasttime: i32,
    oldentertics: i32,
    ticdata: Vec<TicCmd>,
    pub full: Option<Vec<u8>>,
    secretexit: bool,
    wi: Wi,
    finalestage: i32,
    finalecount: i32,
    finaletextlen: i32,
    bunny_laststage: i32,
}

impl Sim {
    /// Wraps a game `Game::start` began (after `G_InitNew`), and runs the
    /// rest of `D_DoomMain`: `D_DoomLoop` up to and including its first
    /// `doomgeneric_Tick`.
    pub fn new(g: Game, cmds: Vec<TicCmd>, dump_tics: bool, full: Option<Vec<u8>>) -> Result<Sim, WadError> {
        let mut s = Sim {
            g,
            vs: ViewSize::new(10, 0),
            cmds,
            dump_tics,
            gamestate: GS_LEVEL,
            gameaction: GameAction::Nothing,
            framecount: 0,
            wipegamestate: GS_DEMOSCREEN,
            basetime: 0,
            maketic: 0,
            lasttime: 0,
            oldentertics: 0,
            ticdata: vec![TicCmd::default(); BACKUPTICS],
            full,
            secretexit: false,
            wi: Wi::default(),
            finalestage: 0,
            finalecount: 0,
            finaletextlen: 0,
            bunny_laststage: 0,
        };
        // D_DoomLoop: TryRunTics, (graphics setup), D_StartGameLoop,
        // doomgeneric_Tick.
        s.try_run_tics()?;
        s.lasttime = s.adjusted_time();
        s.tick()?;
        Ok(s)
    }

    fn err(&self) -> Result<(), WadError> {
        if let Some(u) = &self.g.world.unimplemented {
            return Err(WadError(format!("not ported yet: {u}")));
        }
        Ok(())
    }

    // ------------------------------------------------------------ clock

    fn vclock(&self) -> u32 {
        self.g.world.vclock
    }

    /// `I_GetTime`.
    fn get_time(&mut self) -> i32 {
        let ticks = self.vclock();
        if self.basetime == 0 {
            self.basetime = ticks;
        }
        (ticks.wrapping_sub(self.basetime).wrapping_mul(35) / 1000) as i32
    }

    /// `GetAdjustedTime` (new_sync without offset).
    fn adjusted_time(&mut self) -> i32 {
        let ticks = self.vclock();
        if self.basetime == 0 {
            self.basetime = ticks;
        }
        (ticks.wrapping_sub(self.basetime) as i32).wrapping_mul(35) / 1000
    }

    fn sleep(&mut self, ms: u32) {
        self.g.world.vclock = self.g.world.vclock.wrapping_add(ms);
    }

    /// Moves the clock forward to at least `t` (the harness's loop).
    pub fn advance_clock(&mut self, t: u32) {
        if self.g.world.vclock < t {
            self.g.world.vclock = t;
        }
    }

    // ------------------------------------------------------------ d_loop

    /// `BuildNewTic`.
    fn build_new_tic(&mut self) -> bool {
        // Single player runs with new_sync off (D_StartNetGame).
        let gameticdiv = self.g.gametic;
        if self.maketic - gameticdiv >= 5 {
            return false;
        }
        // G_BuildTiccmd with the harness's ticcmd for this tic.
        let cmd = self.cmds.get(self.maketic as usize).copied().unwrap_or_default();
        self.ticdata[(self.maketic as usize) % BACKUPTICS] = cmd;
        self.maketic += 1;
        true
    }

    /// `NetUpdate`.
    fn net_update(&mut self) {
        let nowtime = self.adjusted_time();
        let newtics = nowtime - self.lasttime;
        self.lasttime = nowtime;
        for _ in 0..newtics.max(0) {
            if !self.build_new_tic() {
                break;
            }
        }
    }

    /// `TryRunTics`.
    fn try_run_tics(&mut self) -> Result<(), WadError> {
        let entertic = self.get_time();
        let realtics = entertic - self.oldentertics;
        self.oldentertics = entertic;
        self.net_update();
        let mut lowtic = self.maketic;
        let availabletics = lowtic - self.g.gametic;
        let mut counts = if realtics < availabletics - 1 {
            realtics + 1
        } else if realtics < availabletics {
            realtics
        } else {
            availabletics
        };
        if counts < 1 {
            counts = 1;
        }
        while lowtic < self.g.gametic + counts {
            self.net_update();
            lowtic = self.maketic;
            if lowtic < self.g.gametic {
                return Err(WadError("TryRunTics: lowtic < gametic".into()));
            }
            if self.get_time() - entertic > 0 {
                return Ok(());
            }
            self.sleep(1);
        }
        while counts > 0 {
            counts -= 1;
            let cmd = self.ticdata[(self.g.gametic as usize) % BACKUPTICS];
            self.g_ticker(cmd)?;
            self.g.gametic += 1;
            self.net_update();
        }
        Ok(())
    }

    /// `doomgeneric_Tick`.
    pub fn tick(&mut self) -> Result<(), WadError> {
        self.try_run_tics()?;
        let cp = self.g.world.consoleplayer;
        let l = self.g.world.players[cp].mo;
        self.g.world.update_sounds(l);
        self.display()?;
        self.err()
    }

    // ------------------------------------------------------------ g_game

    /// `G_Ticker`.
    fn g_ticker(&mut self, cmd: TicCmd) -> Result<(), WadError> {
        // do player reborns if needed
        for i in 0..MAXPLAYERS {
            if self.g.world.playeringame[i] && self.g.world.players[i].playerstate == PST_REBORN {
                // G_DoReborn, single player: reload the level.
                self.gameaction = GameAction::LoadLevel;
            }
        }
        while self.gameaction != GameAction::Nothing {
            match self.gameaction {
                GameAction::LoadLevel => {
                    self.gameaction = GameAction::Nothing;
                    self.do_load_level()?;
                }
                GameAction::Completed => self.do_completed()?,
                GameAction::WorldDone => {
                    // G_DoWorldDone
                    self.gamestate = GS_LEVEL;
                    self.g.world.gamemap = self.wi.wbs.next + 1;
                    self.do_load_level()?;
                    self.gameaction = GameAction::Nothing;
                }
                GameAction::Victory => self.start_finale()?,
                GameAction::Nothing => {}
            }
        }
        let cp = self.g.world.consoleplayer;
        self.g.world.players[cp].cmd = cmd;
        match self.gamestate {
            GS_LEVEL => {
                self.g.world.ticker();
                if let Some(secret) = self.g.world.exit_request.take() {
                    self.secretexit = secret;
                    self.gameaction = GameAction::Completed;
                }
                // ST_Ticker: st_randomnumber = M_Random().
                self.g.world.rnd.m_random();
                // HU_Ticker: a new message moves to the message line.
                self.g.world.players[cp].message = None;
            }
            GS_INTERMISSION => self.wi_ticker()?,
            GS_FINALE => self.f_ticker()?,
            _ => return Err(WadError("not ported yet: G_Ticker outside a level".into())),
        }
        self.err()?;
        // DG_HarnessAfterTicker
        if self.dump_tics && self.gamestate == GS_LEVEL {
            let st = dump_state(&self.g.world, self.gamestate);
            let label = format!("tic {}", self.g.gametic);
            if let Some(f) = &mut self.full {
                let _ = writeln!(Out(f), "=== {label}");
                f.extend_from_slice(st.as_bytes());
            }
            let line = format!("T {} {} {:016x}\n", self.g.gametic, self.g.world.leveltime, Fnv64::hash(st.as_bytes()));
            self.g.world.out.extend_from_slice(line.as_bytes());
        }
        Ok(())
    }

    /// `G_DoLoadLevel` as `G_Ticker` runs it.
    fn do_load_level(&mut self) -> Result<(), WadError> {
        if self.wipegamestate == GS_LEVEL {
            self.wipegamestate = -1;
        }
        self.gamestate = GS_LEVEL;
        self.g.do_load_level()?;
        self.g.world.skyflatnum = self.g.skyflatnum;
        Ok(())
    }

    // ------------------------------------------------------------ display

    /// `D_Display`: draws the view (which marks the lines it shows), and
    /// presents one frame, or wipes when the game state changed.
    fn display(&mut self) -> Result<(), WadError> {
        let wipe = self.gamestate != self.wipegamestate;
        if self.gamestate == GS_LEVEL && self.g.gametic != 0 {
            let cp = self.g.world.consoleplayer;
            // R_RenderPlayerView: what the game state sees of it.
            render_player_view(&mut self.g.world, &self.vs, cp);
        }
        self.f_drawer();
        self.wipegamestate = self.gamestate;
        if !wipe {
            self.framecount += 1;
            return Ok(());
        }
        let width = 320usize;
        let height = 200i32;
        let mut y = vec![0i32; width];
        let mut wipestart = self.get_time() - 1;
        let mut first = true;
        loop {
            let mut nowtime;
            let mut tics;
            loop {
                nowtime = self.get_time();
                tics = nowtime - wipestart;
                self.sleep(1);
                if tics > 0 {
                    break;
                }
            }
            wipestart = nowtime;
            if first {
                first = false;
                let rnd = &mut self.g.world.rnd;
                y[0] = -(rnd.m_random() % 16);
                for i in 1..width {
                    let r = (rnd.m_random() % 3) - 1;
                    y[i] = y[i - 1] + r;
                    if y[i] > 0 {
                        y[i] = 0;
                    } else if y[i] == -16 {
                        y[i] = -15;
                    }
                }
            }
            let mut done = true;
            for _ in 0..tics {
                for yi in y.iter_mut().take(width / 2) {
                    if *yi < 0 {
                        *yi += 1;
                        done = false;
                    } else if *yi < height {
                        let mut dy = if *yi < 16 { *yi + 1 } else { 8 };
                        if *yi + dy >= height {
                            dy = height - *yi;
                        }
                        *yi += dy;
                        done = false;
                    }
                }
            }
            self.framecount += 1;
            if done {
                break;
            }
        }
        Ok(())
    }
}

struct Out<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Out<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

impl Sim {
    // ------------------------------------------------------------ intermission

    /// `G_DoCompleted`.
    fn do_completed(&mut self) -> Result<(), WadError> {
        use crate::world::{GameMode, PW_INVISIBILITY};
        self.gameaction = GameAction::Nothing;
        let w = &mut self.g.world;
        for i in 0..MAXPLAYERS {
            if w.playeringame[i] {
                // G_PlayerFinishLevel
                let p = &mut w.players[i];
                p.powers = [0; crate::world::NUMPOWERS];
                p.cards = [0; crate::world::NUMCARDS];
                p.extralight = 0;
                p.fixedcolormap = 0;
                p.damagecount = 0;
                p.bonuscount = 0;
                if let Some(mo) = p.mo {
                    w.mo_mut(mo).flags &= !crate::info::MF_SHADOW;
                }
            }
        }
        let _ = PW_INVISIBILITY;
        let commercial = w.gamemode == GameMode::Commercial;
        let gamemap = w.gamemap;
        if !commercial {
            match gamemap {
                8 => {
                    self.gameaction = GameAction::Victory;
                    return Ok(());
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
        let mut wbs = Wbs { epsd: w.gameepisode - 1, ..Wbs::default() };
        if commercial {
            if self.secretexit {
                match gamemap {
                    15 => wbs.next = 30,
                    31 => wbs.next = 31,
                    _ => {}
                }
            } else {
                wbs.next = match gamemap {
                    31 | 32 => 15,
                    m => m,
                };
            }
        } else if self.secretexit {
            wbs.next = 8;
        } else if gamemap == 9 {
            wbs.next = match w.gameepisode {
                1 => 3,
                2 => 5,
                3 => 6,
                4 => 2,
                _ => 0,
            };
        } else {
            wbs.next = gamemap;
        }
        wbs.maxkills = w.totalkills;
        wbs.maxitems = w.totalitems;
        wbs.maxsecret = w.totalsecret;
        wbs.partime = if commercial {
            35 * CPARS[(gamemap - 1).clamp(0, 31) as usize]
        } else if w.gameepisode < 4 {
            35 * PARS[w.gameepisode.clamp(0, 3) as usize][gamemap.clamp(0, 9) as usize]
        } else {
            35 * CPARS[gamemap.clamp(0, 31) as usize]
        };
        let p = &w.players[cp];
        wbs.skills = p.killcount;
        wbs.sitems = p.itemcount;
        wbs.ssecret = p.secretcount;
        wbs.stime = w.leveltime;
        self.gamestate = GS_INTERMISSION;
        // WI_Start: WI_initVariables, WI_initStats.
        if wbs.maxkills == 0 {
            wbs.maxkills = 1;
        }
        if wbs.maxitems == 0 {
            wbs.maxitems = 1;
        }
        if wbs.maxsecret == 0 {
            wbs.maxsecret = 1;
        }
        if w.gamemode != GameMode::Retail && wbs.epsd > 2 {
            wbs.epsd -= 3;
        }
        self.wi = Wi { wbs, ..Wi::default() };
        self.wi.state = STATCOUNT;
        self.wi.sp_state = 1;
        self.wi.cnt_kills = -1;
        self.wi.cnt_items = -1;
        self.wi.cnt_secret = -1;
        self.wi.cnt_time = -1;
        self.wi.cnt_par = -1;
        self.wi.cnt_pause = 35;
        self.wi_init_animated_back();
        Ok(())
    }

    fn wi_init_animated_back(&mut self) {
        use crate::world::GameMode;
        if self.g.world.gamemode == GameMode::Commercial || self.wi.wbs.epsd > 2 {
            return;
        }
        let table: Vec<[i32; 5]> = match self.wi.wbs.epsd {
            0 => vec![[ANIM_ALWAYS, 11, 3, 0, 0]; 10],
            1 => {
                let mut v: Vec<[i32; 5]> = (1..=7).map(|l| [ANIM_LEVEL, 11, 1, l, 0]).collect();
                v.push([ANIM_LEVEL, 11, 3, 8, 0]);
                v.push([ANIM_LEVEL, 11, 1, 8, 0]);
                v
            }
            _ => {
                let mut v = vec![[ANIM_ALWAYS, 11, 3, 0, 0]; 5];
                v.push([ANIM_ALWAYS, 8, 3, 0, 0]);
                v
            }
        };
        let bcnt = self.wi.bcnt;
        let mut anims = Vec::new();
        for a in table {
            let nexttic = match a[0] {
                ANIM_ALWAYS => bcnt + 1 + (self.g.world.rnd.m_random() % a[1]),
                ANIM_RANDOM => bcnt + 1 + a[4] + (self.g.world.rnd.m_random() % a[3]),
                _ => bcnt + 1,
            };
            anims.push([a[0], a[1], a[2], a[3], a[4], -1, nexttic]);
        }
        self.wi.anims = anims;
    }

    fn wi_update_animated_back(&mut self) {
        use crate::world::GameMode;
        if self.g.world.gamemode == GameMode::Commercial || self.wi.wbs.epsd > 2 {
            return;
        }
        let bcnt = self.wi.bcnt;
        for i in 0..self.wi.anims.len() {
            let mut a = self.wi.anims[i];
            if bcnt == a[6] {
                match a[0] {
                    ANIM_ALWAYS => {
                        a[5] += 1;
                        if a[5] >= a[2] {
                            a[5] = 0;
                        }
                        a[6] = bcnt + a[1];
                    }
                    ANIM_RANDOM => {
                        a[5] += 1;
                        if a[5] == a[2] {
                            a[5] = -1;
                            a[6] = bcnt + a[4] + (self.g.world.rnd.m_random() % a[3]);
                        } else {
                            a[6] = bcnt + a[1];
                        }
                    }
                    _ => {
                        if !(self.wi.state == STATCOUNT && i == 7) && self.wi.wbs.next == a[3] {
                            a[5] += 1;
                            if a[5] == a[2] {
                                a[5] -= 1;
                            }
                            a[6] = bcnt + a[1];
                        }
                    }
                }
            }
            self.wi.anims[i] = a;
        }
    }

    fn snd(&mut self, sfx: i32) {
        self.g.world.start_sound(crate::world::SoundOrigin::None, sfx);
    }

    /// `WI_Ticker`.
    fn wi_ticker(&mut self) -> Result<(), WadError> {
        use crate::sounds;
        use crate::world::{GameMode, BT_ATTACK, BT_USE};
        self.wi.bcnt += 1;
        if self.wi.bcnt == 1 {
            let m = if self.g.world.gamemode == GameMode::Commercial { sounds::MUS_DM2INT } else { sounds::MUS_INTER };
            self.g.change_music(m, true)?;
        }
        // WI_checkForAccelerate
        for i in 0..MAXPLAYERS {
            if self.g.world.playeringame[i] {
                let p = &mut self.g.world.players[i];
                if p.cmd.buttons & BT_ATTACK != 0 {
                    if p.attackdown == 0 {
                        self.wi.acceleratestage = true;
                    }
                    p.attackdown = 1;
                } else {
                    p.attackdown = 0;
                }
                if p.cmd.buttons & BT_USE != 0 {
                    if p.usedown == 0 {
                        self.wi.acceleratestage = true;
                    }
                    p.usedown = 1;
                } else {
                    p.usedown = 0;
                }
            }
        }
        match self.wi.state {
            STATCOUNT => self.wi_update_stats(),
            SHOWNEXTLOC => {
                self.wi_update_animated_back();
                self.wi.cnt -= 1;
                if self.wi.cnt == 0 || self.wi.acceleratestage {
                    self.wi_init_no_state();
                }
            }
            _ => {
                self.wi_update_animated_back();
                self.wi.cnt -= 1;
                if self.wi.cnt == 0 {
                    self.world_done()?;
                }
            }
        }
        Ok(())
    }

    fn wi_init_no_state(&mut self) {
        self.wi.state = NOSTATE;
        self.wi.acceleratestage = false;
        self.wi.cnt = 10;
    }

    fn wi_update_stats(&mut self) {
        use crate::sounds;
        use crate::world::GameMode;
        self.wi_update_animated_back();
        let w = self.wi.wbs;
        let pk = (w.skills * 100) / w.maxkills;
        let pi = (w.sitems * 100) / w.maxitems;
        let ps = (w.ssecret * 100) / w.maxsecret;
        if self.wi.acceleratestage && self.wi.sp_state != 10 {
            self.wi.acceleratestage = false;
            self.wi.cnt_kills = pk;
            self.wi.cnt_items = pi;
            self.wi.cnt_secret = ps;
            self.wi.cnt_time = w.stime / 35;
            self.wi.cnt_par = w.partime / 35;
            self.snd(sounds::SFX_BAREXP);
            self.wi.sp_state = 10;
        }
        let bcnt = self.wi.bcnt;
        match self.wi.sp_state {
            2 => {
                self.wi.cnt_kills += 2;
                if bcnt & 3 == 0 {
                    self.snd(sounds::SFX_PISTOL);
                }
                if self.wi.cnt_kills >= pk {
                    self.wi.cnt_kills = pk;
                    self.snd(sounds::SFX_BAREXP);
                    self.wi.sp_state += 1;
                }
            }
            4 => {
                self.wi.cnt_items += 2;
                if bcnt & 3 == 0 {
                    self.snd(sounds::SFX_PISTOL);
                }
                if self.wi.cnt_items >= pi {
                    self.wi.cnt_items = pi;
                    self.snd(sounds::SFX_BAREXP);
                    self.wi.sp_state += 1;
                }
            }
            6 => {
                self.wi.cnt_secret += 2;
                if bcnt & 3 == 0 {
                    self.snd(sounds::SFX_PISTOL);
                }
                if self.wi.cnt_secret >= ps {
                    self.wi.cnt_secret = ps;
                    self.snd(sounds::SFX_BAREXP);
                    self.wi.sp_state += 1;
                }
            }
            8 => {
                if bcnt & 3 == 0 {
                    self.snd(sounds::SFX_PISTOL);
                }
                self.wi.cnt_time += 3;
                if self.wi.cnt_time >= w.stime / 35 {
                    self.wi.cnt_time = w.stime / 35;
                }
                self.wi.cnt_par += 3;
                if self.wi.cnt_par >= w.partime / 35 {
                    self.wi.cnt_par = w.partime / 35;
                    if self.wi.cnt_time >= w.stime / 35 {
                        self.snd(sounds::SFX_BAREXP);
                        self.wi.sp_state += 1;
                    }
                }
            }
            10 => {
                if self.wi.acceleratestage {
                    self.snd(sounds::SFX_SGCOCK);
                    if self.g.world.gamemode == GameMode::Commercial {
                        self.wi_init_no_state();
                    } else {
                        // WI_initShowNextLoc
                        self.wi.state = SHOWNEXTLOC;
                        self.wi.acceleratestage = false;
                        self.wi.cnt = 4 * 35;
                        self.wi_init_animated_back();
                    }
                }
            }
            s if s & 1 != 0 => {
                self.wi.cnt_pause -= 1;
                if self.wi.cnt_pause == 0 {
                    self.wi.sp_state += 1;
                    self.wi.cnt_pause = 35;
                }
            }
            _ => {}
        }
    }

    /// `G_WorldDone`.
    fn world_done(&mut self) -> Result<(), WadError> {
        use crate::world::GameMode;
        self.gameaction = GameAction::WorldDone;
        let cp = self.g.world.consoleplayer;
        if self.secretexit {
            self.g.world.players[cp].didsecret = 1;
        }
        if self.g.world.gamemode == GameMode::Commercial {
            let m = self.g.world.gamemap;
            let finale = match m {
                15 | 31 => self.secretexit,
                6 | 11 | 20 | 30 => true,
                _ => false,
            };
            if finale {
                self.start_finale()?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------ finale

    /// `F_StartFinale`.
    fn start_finale(&mut self) -> Result<(), WadError> {
        use crate::sounds;
        use crate::world::GameMode;
        self.gameaction = GameAction::Nothing;
        self.gamestate = GS_FINALE;
        let commercial = self.g.world.gamemode == GameMode::Commercial;
        self.g.change_music(if commercial { sounds::MUS_READ_M } else { sounds::MUS_VICTOR }, true)?;
        let (ep, map) = (self.g.world.gameepisode, self.g.world.gamemap);
        self.finaletextlen = if commercial {
            match map {
                6 => 405,
                11 => 617,
                20 => 312,
                30 => 494,
                15 => 164,
                31 => 92,
                _ => 0,
            }
        } else {
            match (ep, map) {
                (1, 8) => 440,
                (2, 8) => 466,
                (3, 8) => 492,
                (4, 8) => 503,
                _ => 0,
            }
        };
        self.finalestage = F_STAGE_TEXT;
        self.finalecount = 0;
        self.bunny_laststage = 0;
        Ok(())
    }

    /// `F_Ticker`.
    fn f_ticker(&mut self) -> Result<(), WadError> {
        use crate::sounds;
        use crate::world::GameMode;
        let commercial = self.g.world.gamemode == GameMode::Commercial;
        if commercial && self.finalecount > 50 {
            let pressed = (0..MAXPLAYERS).any(|i| self.g.world.players[i].cmd.buttons != 0);
            if pressed {
                if self.g.world.gamemap == 30 {
                    return Err(WadError("not ported yet: F_StartCast".into()));
                }
                self.gameaction = GameAction::WorldDone;
            }
        }
        self.finalecount += 1;
        if commercial {
            return Ok(());
        }
        if self.finalestage == F_STAGE_TEXT && self.finalecount > self.finaletextlen * 3 + 250 {
            self.finalecount = 0;
            self.finalestage = F_STAGE_ARTSCREEN;
            self.wipegamestate = -1;
            if self.g.world.gameepisode == 3 {
                self.g.change_music(sounds::MUS_BUNNY, false)?;
            }
        }
        Ok(())
    }

    /// The sound `F_Drawer` makes in episode 3's bunny scroll.
    fn f_drawer(&mut self) {
        if self.gamestate != GS_FINALE || self.finalestage != F_STAGE_ARTSCREEN || self.g.world.gameepisode != 3 {
            return;
        }
        if self.g.world.gamemode == crate::world::GameMode::Commercial {
            return;
        }
        // F_BunnyScroll
        let fc = self.finalecount;
        if fc < 1130 {
            return;
        }
        if fc < 1180 {
            self.bunny_laststage = 0;
            return;
        }
        let stage = ((fc - 1180) / 5).min(6);
        if stage > self.bunny_laststage {
            self.snd(crate::sounds::SFX_PISTOL);
            self.bunny_laststage = stage;
        }
    }
}
