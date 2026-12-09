//! `sim` mode: `start_engine` then `run_ticks` of ref/harness/dg_harness.c,
//! with the script's ticcmds and a state dump after every tic in a level.

use doomrs::game::Game;
use doomrs::sim::Sim;
use doomrs::wad::{Wad, WadError};
use doomrs::world::TicCmd;

use crate::script::Script;
use crate::wadmode::Stop;

/// Writes the mode's lines to `out`; `frames`/`tick` get the END counts.
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>, frames: &mut i32, tick: &mut i32) -> Result<(), Stop> {
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Error(WadError("Game mode indeterminate.".into())));
    }
    wad.generate_hash_table();
    let mut argv: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), sc.wadpath.clone()];
    argv.extend(sc.args.iter().cloned());
    let g = match Game::start(wad, &sc.wadpath, &argv) {
        Ok(Some(g)) => g,
        Ok(None) => return Err(Stop::Die("sim mode needs -warp")),
        Err(e) => return Err(Stop::Error(e)),
    };
    let cmds: Vec<TicCmd> = sc
        .cmds
        .iter()
        .map(|c| TicCmd {
            forwardmove: c.fwd as i8,
            sidemove: c.side as i8,
            angleturn: c.turn as i16,
            buttons: c.buttons as u8,
            ..TicCmd::default()
        })
        .collect();
    let started = Sim::new(g, cmds, true, full.take());
    let mut s = match started {
        Ok(s) => s,
        Err(e) => return Err(stop(e)),
    };
    let mut res = Ok(());
    for k in 1..=sc.tics {
        *tick = k;
        let t = 1000u32.wrapping_add(((k as u64) * 1000 / 35) as u32);
        s.advance_clock(t);
        if let Err(e) = s.tick() {
            res = Err(stop(e));
            break;
        }
        out.append(&mut s.g.world.out);
    }
    out.append(&mut s.g.world.out);
    *frames = s.framecount;
    *full = s.full.take();
    res
}

/// An error of the run: code the port does not have yet is reported as
/// "not implemented", anything else as the original's `I_Error`.
fn stop(e: WadError) -> Stop {
    if e.0.starts_with("not ported yet") {
        Stop::Unimplemented(e.0)
    } else {
        Stop::Error(e)
    }
}
