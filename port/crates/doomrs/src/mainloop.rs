//! The main loop with the harness's virtual clock: `D_DoomLoop` and
//! `doomgeneric_Tick` (d_main.c), `TryRunTics`/`NetUpdate`/`BuildNewTic`
//! (d_loop.c, single player, ticdup 1, the old sync code doomgeneric's
//! `D_StartNetGame` selects), `RunTic` (d_net.c),
//! `G_Ticker` (g_game.c), `I_GetTime`/`I_GetTimeMS`/`I_Sleep` (i_timer.c)
//! and the timing of `D_Display`'s screen wipe.
//!
//! The virtual clock (`World::snd.vclock`, ms) starts at 1000 and only
//! moves when the game sleeps or when the harness moves it forward.

use crate::bsp::{render_player_view, ViewSize};
use crate::finish::{self, Finale, Intermission, Next};
use crate::game::Game;
use crate::wad::WadError;
use crate::world::{TicCmd, BT_SPECIAL, GA_COMPLETED, GA_LOADLEVEL, GA_NOTHING, GA_VICTORY, GA_WORLDDONE, MAXPLAYERS, PST_REBORN};

pub const GS_LEVEL: i32 = 0;
pub const GS_INTERMISSION: i32 = 1;
pub const GS_FINALE: i32 = 2;
pub const GS_DEMOSCREEN: i32 = 3;

const TICRATE: u32 = 35;
const BACKUPTICS: usize = 128;

/// Where the ticcmds come from and where each tic's state goes.
pub trait Hooks {
    /// `G_BuildTiccmd` for game tic `maketic`.
    fn build_ticcmd(&mut self, maketic: i32) -> TicCmd;
    /// `DG_HarnessAfterTicker`: called at the end of every `G_Ticker`.
    fn after_ticker(&mut self, g: &mut Game, ml: &MainLoop);
}

/// The loop's state: d_loop.c's and i_timer.c's statics.
#[derive(Clone, Debug)]
pub struct MainLoop {
    /// `basetime` of i_timer.c (0: not read yet).
    basetime: u32,
    maketic: i32,
    lasttime: i32,
    skiptics: i32,
    oldentertics: i32,
    ticdata: Vec<TicCmd>,
    /// `gametic`.
    pub gametic: i32,
    /// `gamestate`.
    pub gamestate: i32,
    /// `wipegamestate` of d_main.c.
    pub wipegamestate: i32,
    /// Frames presented (`DG_DrawFrame` calls).
    pub framecount: i32,
    /// The view size `D_Display` draws with (screenblocks 10, high detail).
    vs: ViewSize,
    /// The intermission and the finale.
    wi: Intermission,
    fin: Finale,
}

impl Default for MainLoop {
    fn default() -> Self {
        Self::new()
    }
}

impl MainLoop {
    pub fn new() -> MainLoop {
        MainLoop {
            basetime: 0,
            maketic: 0,
            lasttime: 0,
            skiptics: 0,
            oldentertics: 0,
            ticdata: vec![TicCmd::default(); BACKUPTICS],
            gametic: 0,
            gamestate: GS_LEVEL,
            wipegamestate: GS_DEMOSCREEN,
            framecount: 0,
            vs: ViewSize::new(10, 0),
            wi: Intermission::default(),
            fin: Finale::default(),
        }
    }

    fn get_ticks(&mut self, g: &Game) -> u32 {
        let ticks = g.world.snd.vclock;
        if self.basetime == 0 {
            self.basetime = ticks;
        }
        ticks
    }

    /// `I_GetTime`.
    fn get_time(&mut self, g: &Game) -> i32 {
        let ticks = self.get_ticks(g).wrapping_sub(self.basetime);
        (ticks.wrapping_mul(TICRATE) / 1000) as i32
    }

    /// `I_GetTimeMS`.
    fn get_time_ms(&mut self, g: &Game) -> i32 {
        self.get_ticks(g).wrapping_sub(self.basetime) as i32
    }

    /// `I_Sleep`.
    fn sleep(g: &mut Game, ms: u32) {
        g.world.snd.vclock = g.world.snd.vclock.wrapping_add(ms);
    }

    /// `GetAdjustedTime`.
    fn adjusted_time(&mut self, g: &Game) -> i32 {
        let time_ms = self.get_time_ms(g);
        time_ms.wrapping_mul(TICRATE as i32) / 1000
    }

    /// `BuildNewTic`.
    fn build_new_tic(&mut self, hooks: &mut dyn Hooks) -> bool {
        let gameticdiv = self.gametic;
        // (new_sync is false)
        if self.maketic - gameticdiv >= 5 {
            return false;
        }
        let cmd = hooks.build_ticcmd(self.maketic);
        self.ticdata[self.maketic as usize % BACKUPTICS] = cmd;
        self.maketic += 1;
        true
    }

    /// `NetUpdate`.
    fn net_update(&mut self, g: &Game, hooks: &mut dyn Hooks) {
        // check time
        let nowtime = self.adjusted_time(g);
        let mut newtics = nowtime - self.lasttime;
        self.lasttime = nowtime;
        if self.skiptics <= newtics {
            newtics -= self.skiptics;
            self.skiptics = 0;
        } else {
            self.skiptics -= newtics;
            newtics = 0;
        }
        // build new ticcmds for console player
        for _ in 0..newtics {
            if !self.build_new_tic(hooks) {
                break;
            }
        }
    }

    /// `TryRunTics`.
    pub fn try_run_tics(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // get real tics
        let entertic = self.get_time(g);
        let realtics = entertic - self.oldentertics;
        self.oldentertics = entertic;
        self.net_update(g, hooks);
        let mut lowtic = self.maketic;
        let availabletics = lowtic - self.gametic;
        // decide how many tics to run (the old sync code)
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
        // wait for new tics if needed
        while lowtic < self.gametic + counts {
            self.net_update(g, hooks);
            lowtic = self.maketic;
            if lowtic < self.gametic {
                return Err(WadError("TryRunTics: lowtic < gametic".into()));
            }
            // Don't stay in this loop forever.  The menu is still running,
            // so return to update the screen
            if self.get_time(g) - entertic > 0 {
                return Ok(());
            }
            Self::sleep(g, 1);
        }
        // run the count * ticdup dics
        while counts > 0 {
            counts -= 1;
            let slot = self.gametic as usize % BACKUPTICS;
            let cmd = self.ticdata[slot];
            g.world.gametic = self.gametic;
            self.g_ticker(g, cmd, hooks)?;
            self.gametic += 1;
            g.gametic = self.gametic;
            // modify command for duplicated tics
            let c = &mut self.ticdata[slot];
            c.chatchar = 0;
            if c.buttons & BT_SPECIAL != 0 {
                c.buttons = 0;
            }
            self.net_update(g, hooks); // check for new console commands
            if g.world.unimplemented.is_some() {
                return Ok(());
            }
        }
        Ok(())
    }

    /// `G_Ticker` (single player, no demo).
    fn g_ticker(&mut self, g: &mut Game, cmd: TicCmd, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // do player reborns if needed
        for i in 0..MAXPLAYERS {
            if g.world.playeringame[i] && g.world.players[i].playerstate == PST_REBORN {
                // G_DoReborn: reload the level from scratch
                g.world.gameaction = GA_LOADLEVEL;
            }
        }
        // do things to change the game state
        while g.world.gameaction != GA_NOTHING {
            match g.world.gameaction {
                GA_LOADLEVEL => self.do_load_level(g)?,
                GA_COMPLETED => {
                    // G_DoCompleted
                    if let Some(wm) = finish::do_completed(g) {
                        self.gamestate = GS_INTERMISSION;
                        self.wi.start(g, wm);
                    }
                }
                GA_VICTORY => self.start_finale(g)?,
                GA_WORLDDONE => {
                    // G_DoWorldDone
                    self.gamestate = GS_LEVEL;
                    g.world.gamemap = self.wi.next_map() + 1;
                    self.do_load_level(g)?;
                    g.world.gameaction = GA_NOTHING;
                }
                other => {
                    g.world.missing(&format!("gameaction {other}"));
                    return Ok(());
                }
            }
        }
        // get commands
        for i in 0..MAXPLAYERS {
            if g.world.playeringame[i] {
                // netcmds: only the console player's is built; the others
                // are zero.
                g.world.players[i].cmd = if i == g.world.consoleplayer { cmd } else { TicCmd::default() };
                // check for turbo cheats: forwardmove > TURBOTHRESHOLD
                if i32::from(g.world.players[i].cmd.forwardmove) > 0x32 {
                    g.world.missing("turbo message");
                }
            }
        }
        // check for special buttons
        let cp = g.world.consoleplayer;
        if g.world.players[cp].cmd.buttons & BT_SPECIAL != 0 {
            g.world.missing("special buttons (pause, savegame)");
        }
        if self.gamestate == GS_LEVEL {
            // P_Ticker
            g.world.ticker();
            // ST_Ticker: st_randomnumber = M_Random ()
            g.world.rnd.m_random();
            // HU_Ticker: the message is shown, and taken from the player.
            g.world.players[cp].message = None;
        } else if self.gamestate == GS_INTERMISSION {
            if self.wi.ticker(g)? == Next::WorldDone && finish::world_done(g) {
                self.start_finale(g)?;
            }
        } else if self.gamestate == GS_FINALE {
            if self.fin.ticker(g)? == Next::ForceWipe {
                self.wipegamestate = -1;
            }
        } else {
            g.world.missing("G_Ticker: demo screen");
        }
        hooks.after_ticker(g, self);
        Ok(())
    }

    /// `F_StartFinale`.
    fn start_finale(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.gamestate = GS_FINALE;
        self.fin.start(g)
    }

    /// `G_DoLoadLevel`.
    fn do_load_level(&mut self, g: &mut Game) -> Result<(), WadError> {
        if self.wipegamestate == GS_LEVEL {
            self.wipegamestate = -1; // force a wipe
        }
        self.gamestate = GS_LEVEL;
        g.do_load_level()?;
        g.world.gameaction = GA_NOTHING;
        Ok(())
    }

    /// `D_Display` as far as the simulation and the clock see it: the 3D
    /// view (it marks lines seen for the automap), the wipe's random numbers
    /// and sleeps, and the frames presented.
    pub fn display(&mut self, g: &mut Game) {
        let wipe = self.gamestate != self.wipegamestate;
        if self.gamestate == GS_LEVEL && self.gametic != 0 {
            let cp = g.world.consoleplayer;
            render_player_view(&mut g.world, &self.vs, cp);
        }
        self.wipegamestate = self.gamestate;
        if !wipe {
            self.framecount += 1;
            return;
        }
        // wipe update
        let mut wipestart = self.get_time(g) - 1;
        let mut melt = Melt::default();
        loop {
            let mut nowtime;
            let mut tics;
            loop {
                nowtime = self.get_time(g);
                tics = nowtime - wipestart;
                Self::sleep(g, 1);
                if tics > 0 {
                    break;
                }
            }
            wipestart = nowtime;
            let done = melt.screen_wipe(&mut g.world.rnd, 320, 200, tics);
            self.framecount += 1;
            if done {
                break;
            }
        }
    }

    /// `doomgeneric_Tick`.
    pub fn tick(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        self.try_run_tics(g, hooks)?;
        if g.world.unimplemented.is_some() {
            return Ok(());
        }
        g.world.update_sounds();
        self.display(g);
        Ok(())
    }

    /// `D_DoomLoop` up to and including its first `doomgeneric_Tick`.
    pub fn start(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        self.try_run_tics(g, hooks)?;
        // D_StartGameLoop
        self.lasttime = self.adjusted_time(g);
        self.tick(g, hooks)
    }
}

/// The melt of f_wipe.c (`wipe_ScreenWipe` with `wipe_Melt`), without
/// the pixels.
#[derive(Default)]
struct Melt {
    go: bool,
    y: Vec<i32>,
}

impl Melt {
    fn screen_wipe(&mut self, rnd: &mut crate::random::Random, width: i32, height: i32, ticks: i32) -> bool {
        // initial stuff
        if !self.go {
            self.go = true;
            // wipe_initMelt: setup initial column positions
            // (y<0 => not ready to scroll yet)
            let w = width as usize;
            self.y = vec![0; w];
            self.y[0] = -(rnd.m_random() % 16);
            for i in 1..w {
                let r = (rnd.m_random() % 3) - 1;
                self.y[i] = self.y[i - 1] + r;
                if self.y[i] > 0 {
                    self.y[i] = 0;
                } else if self.y[i] == -16 {
                    self.y[i] = -15;
                }
            }
        }
        // wipe_doMelt on width/2 columns (the screen as shorts)
        let mut done = true;
        let mut ticks = ticks;
        while ticks > 0 {
            ticks -= 1;
            for yi in self.y.iter_mut().take(width as usize / 2) {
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
        if done {
            self.go = false;
        }
        !self.go
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wad::Wad;

    struct Idle {
        tics_dumped: i32,
    }

    impl Hooks for Idle {
        fn build_ticcmd(&mut self, _maketic: i32) -> TicCmd {
            TicCmd::default()
        }
        fn after_ticker(&mut self, _g: &mut Game, ml: &MainLoop) {
            if ml.gamestate == GS_LEVEL {
                self.tics_dumped += 1;
            }
        }
    }

    /// The reference runs 1364 tics and presents 1442 frames (42 of them
    /// the opening wipe) in 1400 harness ticks when nothing interrupts.
    #[test]
    fn idle_timing() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ref/wads/freedoom2.wad");
        let mut wad = Wad::new();
        assert!(wad.add_file(path.as_bytes()).unwrap());
        wad.generate_hash_table();
        let args: Vec<Vec<u8>> = ["doomref", "-iwad", path, "-warp", "1", "-nomonsters"]
            .iter()
            .map(|s| s.as_bytes().to_vec())
            .collect();
        let mut g = Game::start(wad, path.as_bytes(), &args).unwrap().unwrap();
        let mut ml = MainLoop::new();
        let mut h = Idle { tics_dumped: 0 };
        ml.start(&mut g, &mut h).unwrap();
        assert_eq!((ml.gametic, ml.framecount), (1, 42));
        for k in 1..=1400u64 {
            let t = 1000 + (k * 1000 / 35) as u32;
            g.world.snd.vclock = g.world.snd.vclock.max(t);
            ml.tick(&mut g, &mut h).unwrap();
        }
        assert!(g.world.unimplemented.is_none());
        assert_eq!((ml.gametic, ml.framecount, h.tics_dumped), (1364, 1442, 1364));
    }
}
