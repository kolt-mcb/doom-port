//! `game` mode: `start_engine` then `run_ticks` of ref/harness/dg_harness.c
//! with the whole game drawn, and `DG_DrawFrame` writing an `F` line (FNV-1a
//! over the frame's 320x200 RGB triples) for every frame presented.

use std::io::Write;

use doomrs::display::Video;
use doomrs::game::Game;
use doomrs::mainloop::{Hooks, MainLoop, GS_LEVEL};
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};
use doomrs::world::GA_NOTHING;

use crate::script::{KeyEv, Script};
use crate::wadmode::Stop;

struct GameHooks<'a> {
    out: &'a mut Vec<u8>,
    full: &'a mut Option<Vec<u8>>,
    /// The harness tick being run (`curtick`).
    curtick: i32,
    keys: &'a [KeyEv],
    keypos: usize,
    /// Number of keys whose tick has come.
    keyavail: usize,
}

impl GameHooks<'_> {
    fn keys_until(&mut self, tick: i32) {
        while self.keyavail < self.keys.len() && self.keys[self.keyavail].tick <= tick {
            self.keyavail += 1;
        }
    }
}

impl GameHooks<'_> {
    /// The sound and music device lines written so far.
    fn flush_sound(&mut self, g: &mut Game) {
        for l in g.world.snd.out.drain(..) {
            self.out.extend_from_slice(l.as_bytes());
            self.out.push(b'\n');
        }
    }
}

impl Hooks for GameHooks<'_> {
    fn get_key(&mut self) -> Option<(bool, u8)> {
        // DG_GetKey: keys scheduled up to the current tick, one per call.
        if self.keypos >= self.keyavail {
            return None;
        }
        let k = self.keys[self.keypos];
        self.keypos += 1;
        Some((k.pressed, k.key as u8))
    }

    fn after_ticker(&mut self, g: &mut Game, _ml: &MainLoop) {
        self.flush_sound(g);
    }

    fn before_display(&mut self, g: &mut Game) {
        self.flush_sound(g);
    }

    fn frame(&mut self, framecount: i32, screen: &[u8], pal: &[[u8; 3]; 256]) {
        let mut rgb = Vec::with_capacity(screen.len() * 3);
        for &c in screen {
            rgb.extend_from_slice(&pal[c as usize]);
        }
        let h = Fnv64::hash(&rgb);
        let _ = writeln!(self.out, "F {} {} {:016x}", framecount, self.curtick, h);
        if let Some(f) = self.full.as_mut() {
            let _ = writeln!(f, "=== frame {framecount}");
            f.extend_from_slice(&rgb);
            f.push(b'\n');
        }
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
    let mut g = match Game::boot(wad, &sc.wadpath, &argv) {
        Ok(g) => g,
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    };
    let mut ml = MainLoop::new();
    match Video::new(&mut g) {
        Ok(v) => ml.video = Some(Box::new(v)),
        Err(e) => return Err((Stop::Error(e), 0, 0)),
    }
    let started = if g.opts.autostart {
        let (skill, episode, map) = (g.opts.startskill, g.opts.startepisode, g.opts.startmap);
        ml.init_new(&mut g, skill, episode, map)
    } else {
        ml.start_title(&mut g);
        Ok(())
    };
    if let Err(e) = started {
        return Err((Stop::Error(e), 0, 0));
    }
    let mut hooks = GameHooks { out, full, curtick: 0, keys: &sc.keys, keypos: 0, keyavail: 0 };
    let fail = |g: &mut Game, hooks: &mut GameHooks, ml: &MainLoop, e: Option<WadError>, k: i32| {
        hooks.flush_sound(g);
        if e.is_none() && g.world.quit {
            return (Stop::Quit, ml.framecount, k);
        }
        let e = e.unwrap_or_else(|| {
            WadError(format!("not ported yet: {}", g.world.unimplemented.clone().unwrap_or_default()))
        });
        (Stop::Error(e), ml.framecount, k)
    };
    hooks.keys_until(0);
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
        hooks.curtick = k;
        hooks.keys_until(k);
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
