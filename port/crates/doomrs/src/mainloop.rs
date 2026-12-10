//! The main loop with the harness's virtual clock: `D_DoomLoop` and
//! `doomgeneric_Tick` (d_main.c), `TryRunTics`/`NetUpdate`/`BuildNewTic`
//! (d_loop.c, single player, ticdup 1, the old sync code doomgeneric's
//! `D_StartNetGame` selects), `RunTic` (d_net.c),
//! `G_Ticker` (g_game.c), `I_GetTime`/`I_GetTimeMS`/`I_Sleep` (i_timer.c)
//! and the timing of `D_Display`'s screen wipe.
//!
//! The virtual clock (`World::snd.vclock`, ms) starts at 1000 and only
//! moves when the game sleeps or when the harness moves it forward.

mod menu;

pub use menu::Menu;
use crate::bsp::{render_player_view, ViewSize};
use crate::automap::{Automap, AM_MSGEXITED};
use crate::cheats::Cheats;
use crate::display::{Melt, Video};
use crate::finish::{self, Finale, Intermission, Next};
use crate::game::Game;
use crate::input::{Event, Input, BTS_PAUSE, BTS_SAVEGAME, BTS_SAVESHIFT, EV_KEYDOWN, KEY_F12};
use crate::sounds;
use crate::wad::WadError;
use crate::world::{
    GameMode, GameVersion, TicCmd, BT_SPECIAL, GA_COMPLETED, GA_LOADGAME, GA_LOADLEVEL, GA_NEWGAME, GA_NOTHING,
    GA_PLAYDEMO, GA_SAVEGAME, GA_VICTORY,
    GA_WORLDDONE, MAXPLAYERS, PST_LIVE, PST_REBORN,
};

pub const GS_LEVEL: i32 = 0;
pub const GS_INTERMISSION: i32 = 1;
pub const GS_FINALE: i32 = 2;
pub const GS_DEMOSCREEN: i32 = 3;

const TICRATE: u32 = 35;
const BACKUPTICS: usize = 128;

/// Where the ticcmds come from and where each tic's state goes.
pub trait Hooks {
    /// The ticcmd for game tic `maketic`, given the one `G_BuildTiccmd`
    /// built from the keys (`DG_HarnessTiccmd` may replace it).
    fn build_ticcmd(&mut self, maketic: i32, cmd: TicCmd) -> TicCmd {
        let _ = maketic;
        cmd
    }
    /// `DG_GetKey`: the next key event, if one is due.
    fn get_key(&mut self) -> Option<(bool, u8)> {
        None
    }
    /// `DG_HarnessAfterTicker`: called at the end of every `G_Ticker`.
    fn after_ticker(&mut self, g: &mut Game, ml: &MainLoop);
    /// `DG_DrawFrame`: frame `framecount` is presented with these pixels
    /// and colours (only when the main loop draws, see `MainLoop::video`).
    fn frame(&mut self, _framecount: i32, _screen: &[u8], _pal: &[[u8; 3]; 256]) {}
    /// Called between `S_UpdateSounds` and `D_Display`.
    fn before_display(&mut self, _g: &mut Game) {}
}

const DEMOMARKER: u8 = 0x80;

/// The loop's state: d_loop.c's and i_timer.c's statics, and the title
/// loop and demo playback of d_main.c and g_game.c.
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
    /// The pixels: `None` runs the simulation and the clock only.
    pub video: Option<Box<Video>>,
    /// `demosequence`, `pagetic`, `pagename`, `advancedemo` of d_main.c.
    pub demosequence: i32,
    pub pagetic: i32,
    pub pagename: &'static [u8],
    pub advancedemo: bool,
    /// `demoplayback`, `defdemoname` and the demo lump with `demo_p`.
    pub demoplayback: bool,
    defdemoname: &'static [u8],
    demo: Vec<u8>,
    demo_p: usize,
    /// Keyboard state and events.
    pub input: Input,
    pub cheats: Cheats,
    /// `paused`.
    pub paused: bool,
    /// am_map.c's state and `viewactive`.
    pub automap: Automap,
    pub viewactive: bool,
    /// m_menu.c's state.
    pub menu: Menu,
    /// `usergame`: ok to save / end game.
    pub usergame: bool,
    /// `savename` (G_LoadGame), `savegameslot`, `savedescription`.
    savename: String,
    savegameslot: i32,
    savedescription: Vec<u8>,
    /// `d_skill`, `d_episode`, `d_map` (G_DeferedInitNew).
    d_skill: i32,
    d_episode: i32,
    d_map: i32,
    /// `menuactivestate` and `inhelpscreensstate` of D_Display.
    menuactivestate: bool,
    inhelpscreensstate: bool,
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
            video: None,
            demosequence: 0,
            pagetic: 0,
            pagename: b"",
            advancedemo: false,
            demoplayback: false,
            defdemoname: b"",
            demo: Vec::new(),
            demo_p: 0,
            input: Input::default(),
            cheats: Cheats::default(),
            paused: false,
            automap: Automap::default(),
            viewactive: true,
            menu: Menu::default(),
            usergame: false,
            savename: String::new(),
            savegameslot: 0,
            savedescription: Vec::new(),
            d_skill: 0,
            d_episode: 0,
            d_map: 0,
            menuactivestate: false,
            inhelpscreensstate: false,
        }
    }

    /// `D_StartTitle`.
    pub fn start_title(&mut self, g: &mut Game) {
        g.world.gameaction = GA_NOTHING;
        self.demosequence = -1;
        self.advancedemo = true;
    }

    /// `D_DoAdvanceDemo`.
    fn do_advance_demo(&mut self, g: &mut Game) -> Result<(), WadError> {
        let cp = g.world.consoleplayer;
        g.world.players[cp].playerstate = PST_LIVE; // not reborn
        self.advancedemo = false;
        self.usergame = false; // no save / end game here
        self.paused = false;
        g.world.gameaction = GA_NOTHING;
        let commercial = g.world.gamemode == GameMode::Commercial;
        self.demosequence = if matches!(g.world.gameversion, GameVersion::Ultimate | GameVersion::Final) {
            (self.demosequence + 1) % 7
        } else {
            (self.demosequence + 1) % 6
        };
        match self.demosequence {
            0 => {
                self.pagetic = if commercial { 35 * 11 } else { 170 };
                self.gamestate = GS_DEMOSCREEN;
                self.pagename = b"TITLEPIC";
                g.change_music(if commercial { sounds::MUS_DM2TTL } else { sounds::MUS_INTRO }, false)?;
            }
            1 => self.defered_play_demo(g, b"demo1"),
            2 => {
                self.pagetic = 200;
                self.gamestate = GS_DEMOSCREEN;
                self.pagename = b"CREDIT";
            }
            3 => self.defered_play_demo(g, b"demo2"),
            4 => {
                self.gamestate = GS_DEMOSCREEN;
                if commercial {
                    self.pagetic = 35 * 11;
                    self.pagename = b"TITLEPIC";
                    g.change_music(sounds::MUS_DM2TTL, false)?;
                } else {
                    self.pagetic = 200;
                    self.pagename = if g.world.gamemode == GameMode::Retail { b"CREDIT" } else { b"HELP2" };
                }
            }
            5 => self.defered_play_demo(g, b"demo3"),
            6 => self.defered_play_demo(g, b"demo4"),
            _ => {}
        }
        Ok(())
    }

    /// `G_DeferedPlayDemo`.
    fn defered_play_demo(&mut self, g: &mut Game, name: &'static [u8]) {
        self.defdemoname = name;
        g.world.gameaction = GA_PLAYDEMO;
    }

    /// `G_DoPlayDemo`.
    fn do_play_demo(&mut self, g: &mut Game) -> Result<(), WadError> {
        g.world.gameaction = GA_NOTHING;
        let lump = g.wad.get_num_for_name(self.defdemoname)?;
        self.demo = g.wad.cache_lump_num(lump)?.to_vec();
        // Zone padding: reads past the lump's end see zeros.
        self.demo.extend_from_slice(&[0; 256]);
        let d = &self.demo;
        let demoversion = d[0];
        if demoversion != 109 {
            g.world.missing(&format!("G_DoPlayDemo: demo version {demoversion}"));
            return Ok(());
        }
        let (skill, episode, map) = (i32::from(d[1]), i32::from(d[2]), i32::from(d[3]));
        g.world.deathmatch = i32::from(d[4]);
        g.opts.respawnparm = d[5] != 0;
        g.opts.fastparm = d[6] != 0;
        g.opts.nomonsters = d[7] != 0;
        g.world.nomonsters = d[7] != 0;
        g.world.consoleplayer = usize::from(d[8]);
        for i in 0..MAXPLAYERS {
            g.world.playeringame[i] = d[9 + i] != 0;
        }
        self.demo_p = 13;
        if g.world.playeringame[1] {
            g.world.missing("G_DoPlayDemo: net demo");
            return Ok(());
        }
        self.init_new(g, skill, episode, map)?;
        self.usergame = false;
        self.demoplayback = true;
        Ok(())
    }

    /// `G_ReadDemoTiccmd`.
    fn read_demo_ticcmd(&mut self, g: &mut Game, cmd: &mut TicCmd) {
        if self.demo[self.demo_p] == DEMOMARKER {
            // end of demo data stream
            self.check_demo_status(g);
            return;
        }
        let d = &self.demo[self.demo_p..self.demo_p + 4];
        cmd.forwardmove = d[0] as i8;
        cmd.sidemove = d[1] as i8;
        cmd.angleturn = (u16::from(d[2]) << 8) as i16;
        cmd.buttons = d[3];
        self.demo_p += 4;
    }

    /// `G_CheckDemoStatus` (playback only).
    fn check_demo_status(&mut self, g: &mut Game) -> bool {
        if self.demoplayback {
            self.demoplayback = false;
            g.world.netgame = false;
            g.world.deathmatch = 0;
            for i in 1..MAXPLAYERS {
                g.world.playeringame[i] = false;
            }
            g.opts.respawnparm = false;
            g.opts.fastparm = false;
            g.opts.nomonsters = false;
            g.world.nomonsters = false;
            g.world.consoleplayer = 0;
            // D_AdvanceDemo
            self.advancedemo = true;
            return true;
        }
        false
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
    fn build_new_tic(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> bool {
        // I_StartTic
        self.input.get_event(|| hooks.get_key());
        self.process_events(g);
        if g.world.unimplemented.is_some() {
            return false;
        }
        // Always run the menu
        self.menu.ticker();
        let gameticdiv = self.gametic;
        // (new_sync is false)
        if self.maketic - gameticdiv >= 5 {
            return false;
        }
        let cmd = self.input.build_ticcmd();
        let cmd = hooks.build_ticcmd(self.maketic, cmd);
        self.ticdata[self.maketic as usize % BACKUPTICS] = cmd;
        self.maketic += 1;
        true
    }

    /// `NetUpdate`.
    fn net_update(&mut self, g: &mut Game, hooks: &mut dyn Hooks) {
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
            if !self.build_new_tic(g, hooks) {
                break;
            }
        }
    }

    /// `D_ProcessEvents`.
    fn process_events(&mut self, g: &mut Game) {
        while let Some(ev) = self.input.pop_event() {
            if g.world.unimplemented.is_some() {
                return;
            }
            match self.m_responder(g, &ev) {
                Ok(true) => continue, // menu ate the event
                Ok(false) => {}
                Err(e) => {
                    g.world.missing(&e.0);
                    return;
                }
            }
            if g.world.unimplemented.is_some() {
                return;
            }
            if let Err(e) = self.g_responder(g, &ev) {
                g.world.missing(&e.0);
            }
        }
    }

    /// `G_Responder`.
    fn g_responder(&mut self, g: &mut Game, ev: &Event) -> Result<bool, WadError> {
        // allow spy mode changes even during the demo
        if self.gamestate == GS_LEVEL && ev.kind == EV_KEYDOWN && ev.data1 == KEY_F12 && g.world.deathmatch == 0 {
            // spy mode: there is only the console player to look at
            return Ok(true);
        }
        // any other key pops up menu if in demos
        if g.world.gameaction == GA_NOTHING && (self.demoplayback || self.gamestate == GS_DEMOSCREEN) {
            if ev.kind == EV_KEYDOWN {
                self.menu.start_control_panel();
                return Ok(true);
            }
            return Ok(false);
        }
        if self.gamestate == GS_LEVEL {
            if let Some(v) = self.video.as_deref_mut() {
                if v.hu.responder(ev) {
                    return Ok(true); // chat ate the event
                }
            }
            if self.cheats.responder(g, ev)? {
                return Ok(true); // status window ate it
            }
            if self.am_responder(g, ev)? {
                return Ok(true); // automap ate it
            }
        }
        if self.gamestate == GS_FINALE && self.fin.responder(g, ev.kind == EV_KEYDOWN) {
            return Ok(true); // finale ate the event
        }
        Ok(self.input.game_key(ev))
    }

    /// `AM_Responder`.
    fn am_responder(&mut self, g: &mut Game, ev: &Event) -> Result<bool, WadError> {
        let out = self.automap.responder(&mut g.world, &mut g.wad, ev)?;
        if out.stopped {
            self.am_stopped(g)?;
        }
        if out.started {
            // AM_initVariables: ST_Responder gets AM_MSGENTERED
            if let Some(v) = self.video.as_deref_mut() {
                v.st.automap_entered();
            }
        }
        if let Some(va) = out.viewactive {
            self.viewactive = va;
        }
        g.world.automapactive = self.automap.automapactive;
        Ok(out.eaten)
    }

    /// The end of `AM_Stop`: `ST_Responder` gets its (mis-built) event, a
    /// key press of `ev_keyup` with `AM_MSGEXITED` as the typed character.
    fn am_stopped(&mut self, g: &mut Game) -> Result<(), WadError> {
        let ev = Event { kind: EV_KEYDOWN, data1: crate::input::EV_KEYUP, data2: AM_MSGEXITED };
        self.cheats.responder(g, &ev)?;
        g.world.automapactive = false;
        Ok(())
    }

    /// `TryRunTics`.
    pub fn try_run_tics(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        // get real tics
        let entertic = self.get_time(g);
        let realtics = entertic - self.oldentertics;
        self.oldentertics = entertic;
        self.net_update(g, hooks);
        if g.world.unimplemented.is_some() {
            return Ok(());
        }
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
            if g.world.unimplemented.is_some() {
                return Ok(());
            }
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
            // RunTic
            if self.advancedemo {
                self.do_advance_demo(g)?;
            }
            self.g_ticker(g, cmd, hooks)?;
            self.gametic += 1;
            g.gametic = self.gametic;
            g.world.gametic = self.gametic;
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
                GA_NEWGAME => self.do_new_game(g)?,
                GA_LOADGAME => self.do_load_game(g)?,
                GA_SAVEGAME => self.do_save_game(g)?,
                GA_COMPLETED => {
                    // G_DoCompleted (AM_Stop comes after G_PlayerFinishLevel
                    // there; neither touches what the other does)
                    if self.automap.automapactive {
                        self.automap.stop();
                        self.am_stopped(g)?;
                    }
                    if let Some(wm) = finish::do_completed(g, self.wi.next_map()) {
                        self.gamestate = GS_INTERMISSION;
                        self.viewactive = false;
                        self.automap.automapactive = false;
                        g.world.automapactive = false;
                        self.wi.start(g, wm)?;
                    }
                }
                GA_VICTORY => self.start_finale(g)?,
                GA_PLAYDEMO => self.do_play_demo(g)?,
                GA_WORLDDONE => {
                    // G_DoWorldDone
                    self.gamestate = GS_LEVEL;
                    g.world.gamemap = self.wi.next_map() + 1;
                    self.do_load_level(g)?;
                    g.world.gameaction = GA_NOTHING;
                    self.viewactive = true;
                }
                other => {
                    g.world.missing(&format!("gameaction {other}"));
                    return Ok(());
                }
            }
            if g.world.unimplemented.is_some() {
                return Ok(());
            }
        }
        // P_SpawnPlayer's ST_Start and HU_Start
        if let Some(owned) = g.world.st_start.take() {
            if let Some(v) = self.video.as_deref_mut() {
                if let Some(p) = v.st.start(&g.world, owned) {
                    v.set_palette(p);
                }
                v.hu.start(&g.world);
            }
        }
        // get commands
        for i in 0..MAXPLAYERS {
            if g.world.playeringame[i] {
                // netcmds: only the console player's is built; the others
                // are zero.
                let mut c = if i == g.world.consoleplayer { cmd } else { TicCmd::default() };
                if self.demoplayback {
                    self.read_demo_ticcmd(g, &mut c);
                }
                g.world.players[i].cmd = c;
                // check for turbo cheats: forwardmove > TURBOTHRESHOLD
                if i32::from(g.world.players[i].cmd.forwardmove) > 0x32 {
                    g.world.missing("turbo message");
                }
            }
        }
        // check for special buttons
        let cp = g.world.consoleplayer;
        let b = g.world.players[cp].cmd.buttons;
        if b & BT_SPECIAL != 0 {
            if b & 3 == BTS_PAUSE {
                self.paused = !self.paused;
                if self.paused {
                    g.pause_sound();
                } else {
                    g.resume_sound();
                }
            } else if b & 3 == BTS_SAVEGAME {
                if self.savedescription.is_empty() {
                    self.savedescription = b"NET GAME".to_vec();
                }
                self.savegameslot = i32::from((b & (4 + 8 + 16)) >> BTS_SAVESHIFT);
                g.world.gameaction = GA_SAVEGAME;
            }
        }
        if self.gamestate == GS_LEVEL {
            // P_Ticker (run the tic unless paused)
            // pause if in menu and at least one tic has been run
            let cp = g.world.consoleplayer;
            let menu_pause = self.menu.active && !self.demoplayback && g.world.players[cp].viewz != 1;
            if !self.paused && !menu_pause {
                g.world.ticker();
            }
            // P_KillMobj's AM_Stop: don't die in auto map
            if g.world.am_stop {
                g.world.am_stop = false;
                if self.automap.automapactive {
                    self.automap.stop();
                    self.am_stopped(g)?;
                }
            }
            // ST_Ticker: st_randomnumber = M_Random ()
            let r = g.world.rnd.m_random();
            if let Some(v) = self.video.as_deref_mut() {
                v.st.ticker(&g.world, r);
                self.automap.ticker(&g.world);
                v.hu.ticker(&mut g.world);
            } else {
                // HU_Ticker: the message is shown, and taken from the player.
                g.world.players[cp].message = None;
            }
        } else if self.gamestate == GS_INTERMISSION {
            if self.wi.ticker(g)? == Next::WorldDone && finish::world_done(g) {
                self.start_finale(g)?;
            }
        } else if self.gamestate == GS_FINALE {
            if self.fin.ticker(g)? == Next::ForceWipe {
                self.wipegamestate = -1;
            }
        } else {
            // D_PageTicker
            self.pagetic -= 1;
            if self.pagetic < 0 {
                self.advancedemo = true;
            }
        }
        hooks.after_ticker(g, self);
        Ok(())
    }

    /// `F_StartFinale`.
    fn start_finale(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.gamestate = GS_FINALE;
        self.viewactive = false;
        self.automap.automapactive = false;
        g.world.automapactive = false;
        self.fin.start(g)
    }

    /// `G_InitNew` with its `G_DoLoadLevel`.
    pub fn init_new(&mut self, g: &mut Game, skill: i32, episode: i32, map: i32) -> Result<(), WadError> {
        if self.paused {
            self.paused = false;
            g.resume_sound();
        }
        g.init_new_settings(skill, episode, map)?;
        self.usergame = true; // will be set false if a demo
        self.paused = false;
        self.demoplayback = false;
        self.automap.automapactive = false;
        g.world.automapactive = false;
        self.viewactive = true;
        self.do_load_level(g)
    }

    /// `G_DeferedInitNew`.
    fn defered_init_new(&mut self, g: &mut Game, skill: i32, episode: i32, map: i32) {
        self.d_skill = skill;
        self.d_episode = episode;
        self.d_map = map;
        g.world.gameaction = GA_NEWGAME;
    }

    /// `G_DoNewGame`.
    fn do_new_game(&mut self, g: &mut Game) -> Result<(), WadError> {
        self.demoplayback = false;
        g.world.netgame = false;
        g.world.deathmatch = 0;
        for i in 1..MAXPLAYERS {
            g.world.playeringame[i] = false;
        }
        g.opts.respawnparm = false;
        g.opts.fastparm = false;
        g.opts.nomonsters = false;
        g.world.nomonsters = false;
        g.world.consoleplayer = 0;
        let (skill, episode, map) = (self.d_skill, self.d_episode, self.d_map);
        self.init_new(g, skill, episode, map)?;
        g.world.gameaction = GA_NOTHING;
        Ok(())
    }

    /// `G_DoLoadGame`.
    fn do_load_game(&mut self, g: &mut Game) -> Result<(), WadError> {
        g.world.gameaction = GA_NOTHING;
        let Ok(bytes) = std::fs::read(&self.savename) else {
            return Ok(());
        };
        let (header, mut r) = crate::saveg::read_header(&bytes);
        let Some(h) = header else {
            return Ok(()); // bad version
        };
        g.world.gameskill = h.skill;
        g.world.gameepisode = h.episode;
        g.world.gamemap = h.map;
        g.world.playeringame = h.playeringame;
        // load a base level
        let (skill, episode, map) = (g.world.gameskill, g.world.gameepisode, g.world.gamemap);
        self.init_new(g, skill, episode, map)?;
        g.world.leveltime = h.leveltime;
        // dearchive all the modifications
        crate::saveg::read_rest(&mut r, &mut g.world)?;
        if let Some(v) = self.video.as_deref_mut() {
            if v.setsizeneeded {
                v.execute_set_view_size();
            }
            v.fill_back_screen(g)?;
        }
        Ok(())
    }

    /// `G_DoSaveGame`.
    fn do_save_game(&mut self, g: &mut Game) -> Result<(), WadError> {
        let bytes = crate::saveg::write(&g.world, &self.savedescription);
        if bytes.len() > crate::saveg::SAVEGAMESIZE {
            return Err(WadError("Savegame buffer overrun".into()));
        }
        let _ = std::fs::create_dir_all(".savegame");
        let _ = std::fs::write(menu::save_game_file(self.savegameslot as usize), &bytes);
        g.world.gameaction = GA_NOTHING;
        self.savedescription.clear();
        let cp = g.world.consoleplayer;
        g.world.players[cp].message = Some("game saved.".to_string());
        if let Some(v) = self.video.as_deref_mut() {
            v.fill_back_screen(g)?;
        }
        Ok(())
    }

    /// `G_DoLoadLevel`.
    fn do_load_level(&mut self, g: &mut Game) -> Result<(), WadError> {
        if self.wipegamestate == GS_LEVEL {
            self.wipegamestate = -1; // force a wipe
        }
        self.gamestate = GS_LEVEL;
        g.do_load_level()?;
        g.world.gameaction = GA_NOTHING;
        self.input.gamekeydown = [false; 256];
        self.input.sendpause = false;
        self.paused = false;
        Ok(())
    }

    /// `D_Display`. Without `video`, only what the simulation and the
    /// clock see: the 3D view (it marks lines seen for the automap), the
    /// wipe's random numbers and sleeps, and the frames presented.
    pub fn display(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        let Some(mut v) = self.video.take() else {
            self.display_sim(g);
            return Ok(());
        };
        let r = self.display_video(g, hooks, &mut v);
        self.video = Some(v);
        r
    }

    fn display_sim(&mut self, g: &mut Game) {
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
        let mut melt = Melt::default();
        let _ = self.wipe_loop(g, &mut melt, None, |_, _, _| Ok(()));
    }

    /// The wipe loop of `D_Display`: melts until done, presenting a frame
    /// after every step.
    fn wipe_loop(
        &mut self,
        g: &mut Game,
        melt: &mut Melt,
        mut screen: Option<&mut [u8]>,
        mut present: impl FnMut(&mut Game, i32, Option<&mut [u8]>) -> Result<(), WadError>,
    ) -> Result<(), WadError> {
        let mut wipestart = self.get_time(g) - 1;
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
            let done = melt.screen_wipe(&mut g.world.rnd, screen.as_deref_mut(), 320, 200, tics);
            present(g, self.framecount, screen.as_deref_mut())?;
            self.framecount += 1;
            if done {
                break;
            }
        }
        Ok(())
    }

    fn display_video(&mut self, g: &mut Game, hooks: &mut dyn Hooks, v: &mut Video) -> Result<(), WadError> {
        // change the view size if needed
        if v.setsizeneeded {
            v.execute_set_view_size();
            v.oldgamestate = -1; // force background redraw
            v.borderdrawcount = 3;
        }
        let viewheight = v.geom.viewheight;
        // save the current screen if about to wipe
        let wipe = self.gamestate != self.wipegamestate;
        let wipe_start = if wipe { Some(v.r.screen.clone()) } else { None };
        if self.gamestate == GS_LEVEL && self.gametic != 0 {
            v.hu_erase(self.automap.automapactive);
        }
        // do buffered drawing
        match self.gamestate {
            GS_LEVEL => {
                if self.gametic != 0 {
                    if self.automap.automapactive {
                        self.automap.drawer(&mut v.r.screen, &g.world)?;
                    }
                    let mut redrawsbar = wipe || (viewheight != 200 && v.fullscreen);
                    if self.inhelpscreensstate && !self.menu.inhelpscreens {
                        redrawsbar = true; // just put away the help screen
                    }
                    let fullscreen = viewheight == 200;
                    let (st, screen) = (&mut v.st, &mut v.r.screen);
                    if let Some(p) = st.drawer(screen, &g.world, fullscreen, redrawsbar, self.automap.automapactive)? {
                        v.set_palette(p);
                    }
                    v.fullscreen = fullscreen;
                }
            }
            GS_INTERMISSION => self.wi.drawer(&mut v.r.screen, g.world.gamemode)?,
            GS_FINALE => {
                self.fin.drawer(&mut v.r.screen, g, v.hu.font())?;
                // F_BunnyScroll's sounds start while drawing
                hooks.before_display(g);
            }
            _ => v.draw_page(g, self.pagename)?,
        }
        if g.world.unimplemented.is_some() {
            return Ok(());
        }
        // draw the view directly
        if self.gamestate == GS_LEVEL && !self.automap.automapactive && self.gametic != 0 {
            v.render_view(g)?;
        }
        if self.gamestate == GS_LEVEL && self.gametic != 0 {
            v.hu.drawer(&mut v.r.screen, self.automap.automapactive)?;
        }
        // clean up border stuff
        if self.gamestate != v.oldgamestate && self.gamestate != GS_LEVEL {
            v.set_palette(0);
        }
        // see if the border needs to be initially drawn
        if self.gamestate == GS_LEVEL && v.oldgamestate != GS_LEVEL {
            v.viewactivestate = false; // view was not active
            v.fill_back_screen(g)?; // draw the pattern into the back screen
        }
        // see if the border needs to be updated to the screen
        if self.gamestate == GS_LEVEL && !self.automap.automapactive && v.geom.scaledviewwidth != 320 {
            if self.menu.active || self.menuactivestate || !v.viewactivestate {
                v.borderdrawcount = 3;
            }
            if v.borderdrawcount != 0 {
                v.draw_view_border(); // erase old menu stuff
                v.borderdrawcount -= 1;
            }
        }
        self.menuactivestate = self.menu.active;
        v.viewactivestate = self.viewactive;
        self.inhelpscreensstate = self.menu.inhelpscreens;
        v.oldgamestate = self.gamestate;
        self.wipegamestate = self.gamestate;
        // draw pause pic
        if self.paused {
            let y = if self.automap.automapactive { 4 } else { v.geom.viewwindowy + 4 };
            let x = v.geom.viewwindowx + (v.geom.scaledviewwidth - 68) / 2;
            let p = crate::stbar::Patch::load(&mut g.wad, b"M_PAUSE")?;
            p.draw(&mut v.r.screen, x, y)?;
        }
        // menus go directly to the screen
        Self::m_drawer(&mut self.menu, &mut v.r.screen, g, v.hu.font())?;
        let Some(start) = wipe_start else {
            // normal update
            hooks.frame(self.framecount, &v.r.screen, &v.pal);
            self.framecount += 1;
            return Ok(());
        };
        // wipe update: wipe_EndScreen, then the start screen comes back
        let mut melt = Melt::with_screens(&start, &v.r.screen);
        v.r.screen.copy_from_slice(&start);
        let pal = v.pal;
        let mut menu = std::mem::take(&mut self.menu);
        let font = v.hu.font();
        let r = self.wipe_loop(g, &mut melt, Some(&mut v.r.screen), |g, n, s| {
            if let Some(s) = s {
                // menu is drawn even on top of wipes
                Self::m_drawer(&mut menu, s, g, font)?;
                hooks.frame(n, s, &pal);
            }
            Ok(())
        });
        self.menu = menu;
        r
    }

    /// `doomgeneric_Tick`.
    pub fn tick(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        self.try_run_tics(g, hooks)?;
        if g.world.unimplemented.is_some() {
            return Ok(());
        }
        g.world.update_sounds();
        hooks.before_display(g);
        self.display(g, hooks)
    }

    /// `D_DoomLoop` up to and including its first `doomgeneric_Tick`.
    pub fn start(&mut self, g: &mut Game, hooks: &mut dyn Hooks) -> Result<(), WadError> {
        let blocks = self.video.as_deref().map_or(10, |v| v.screenblocks);
        self.menu.init(g.world.gamemode, g.world.gameversion, blocks);
        self.try_run_tics(g, hooks)?;
        // D_StartGameLoop
        self.lasttime = self.adjusted_time(g);
        self.tick(g, hooks)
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
