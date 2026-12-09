//! `sim` mode: `start_engine` then `run_ticks` of ref/harness/dg_harness.c,
//! with `DG_HarnessTiccmd` supplying the script's ticcmds and
//! `DG_HarnessAfterTicker` writing a `T` line after every `G_Ticker` in a
//! level.

use std::io::Write;

use doomrs::dump::dump_state;
use doomrs::game::Game;
use doomrs::mainloop::{Hooks, MainLoop, GS_LEVEL};
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};
use doomrs::world::{TicCmd, GA_NOTHING};

use crate::script::Script;
use crate::wadmode::Stop;

struct SimHooks<'a> {
    sc: &'a Script,
    out: &'a mut Vec<u8>,
    full: &'a mut Option<Vec<u8>>,
}

impl SimHooks<'_> {
    /// The sound and music device lines written so far.
    fn flush_sound(&mut self, g: &mut Game) {
        for l in g.world.snd.out.drain(..) {
            self.out.extend_from_slice(l.as_bytes());
            self.out.push(b'\n');
        }
    }
}

impl Hooks for SimHooks<'_> {
    fn build_ticcmd(&mut self, maketic: i32) -> TicCmd {
        let mut cmd = TicCmd::default();
        if maketic >= 0 && (maketic as usize) < self.sc.cmds.len() {
            let c = &self.sc.cmds[maketic as usize];
            cmd.forwardmove = c.fwd as i8;
            cmd.sidemove = c.side as i8;
            cmd.angleturn = c.turn as i16;
            cmd.buttons = c.buttons as u8;
        }
        cmd
    }

    fn after_ticker(&mut self, g: &mut Game, ml: &MainLoop) {
        self.flush_sound(g);
        if ml.gamestate != GS_LEVEL {
            return;
        }
        let st = dump_state(&g.world, ml.gamestate);
        if let Some(f) = self.full.as_mut() {
            let _ = writeln!(f, "=== tic {}", ml.gametic);
            f.extend_from_slice(st.as_bytes());
        }
        let h = Fnv64::hash(st.as_bytes());
        let _ = writeln!(self.out, "T {} {} {:016x}", ml.gametic, g.world.leveltime, h);
    }
}

/// Runs the script; returns (frames, last tick started).
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>) -> Result<(i32, i32), (Stop, i32, i32)> {
    let mut wad = Wad::new();
    match wad.add_file(&sc.wadpath) {
        Ok(true) => {}
        Ok(false) => return Err((Stop::Error(WadError("Game mode indeterminate.".into())), 0, 0)),
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    }
    wad.generate_hash_table();
    let mut argv: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), sc.wadpath.clone()];
    argv.extend(sc.args.iter().cloned());
    let mut g = match Game::start(wad, &sc.wadpath, &argv) {
        Ok(Some(g)) => g,
        Ok(None) => return Err((Stop::Die("sim mode needs -warp"), 0, 0)),
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    };
    let mut ml = MainLoop::new();
    let mut hooks = SimHooks { sc, out, full };
    let fail = |g: &mut Game, hooks: &mut SimHooks, ml: &MainLoop, e: Option<WadError>, k: i32| {
        hooks.flush_sound(g);
        let e = e.unwrap_or_else(|| {
            WadError(format!("not ported yet: {}", g.world.unimplemented.clone().unwrap_or_default()))
        });
        (Stop::Error(e), ml.framecount, k)
    };
    // doomgeneric_Create: D_DoomMain, D_DoomLoop and its first tick.
    if let Err(e) = ml.start(&mut g, &mut hooks) {
        return Err(fail(&mut g, &mut hooks, &ml, Some(e), 0));
    }
    if g.world.unimplemented.is_some() {
        return Err(fail(&mut g, &mut hooks, &ml, None, 0));
    }
    hooks.flush_sound(&mut g);
    let mut c = 0;
    for k in 1..=sc.tics {
        let t = 1000u32.wrapping_add(((k as u64 * 1000) / 35) as u32);
        if g.world.snd.vclock < t {
            g.world.snd.vclock = t;
        }
        while c < sc.calls.len() && sc.calls[c].tick <= k {
            let call = sc.calls[c];
            if call.tick == k && ml.gamestate == GS_LEVEL && g.world.gameaction == GA_NOTHING {
                let _ = writeln!(hooks.out, "C {} {}", k, if call.secret { "secretexit" } else { "exit" });
                if call.secret {
                    g.world.secret_exit_level();
                } else {
                    g.world.exit_level();
                }
            }
            c += 1;
        }
        if let Err(e) = ml.tick(&mut g, &mut hooks) {
            return Err(fail(&mut g, &mut hooks, &ml, Some(e), k));
        }
        if g.world.unimplemented.is_some() {
            return Err(fail(&mut g, &mut hooks, &ml, None, k));
        }
        hooks.flush_sound(&mut g);
    }
    Ok((ml.framecount, sc.tics))
}
