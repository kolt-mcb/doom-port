//! `level` mode: `start_engine` then `dump_level` of
//! ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::bsp::{render_player_view, ViewSize};
use doomrs::dump::{dump_level, dump_state, GS_LEVEL};
use doomrs::game::{wipe_melt_frames, Game};
use doomrs::trace::Fnv64;
use doomrs::wad::{Wad, WadError};

use crate::script::Script;
use crate::wadmode::Stop;

/// `tb_hash`: the hash of a text block, written to the `--full` file.
fn tb_hash(full: &mut Option<Vec<u8>>, label: &str, text: &str) -> u64 {
    if let Some(f) = full {
        let _ = writeln!(f, "=== {label}");
        f.extend_from_slice(text.as_bytes());
    }
    Fnv64::hash(text.as_bytes())
}

/// Writes the mode's lines to `out`; returns the number of frames the
/// start presented.
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>) -> Result<i32, Stop> {
    // doomgeneric_Create: D_DoomMain with argv = doomref -iwad <path> args.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Error(WadError("Game mode indeterminate.".into())));
    }
    wad.generate_hash_table();
    let mut argv: Vec<Vec<u8>> = vec![b"doomref".to_vec(), b"-iwad".to_vec(), sc.wadpath.clone()];
    argv.extend(sc.args.iter().cloned());
    let started = Game::start(wad, &sc.wadpath, &argv);
    let mut g = match started {
        Ok(Some(g)) => g,
        Ok(None) => return Err(Stop::Die("level mode needs -warp")),
        Err(e) => return Err(Stop::Error(e)),
    };
    // D_DoomLoop: its first TryRunTics returns before a tic is due; the
    // first doomgeneric_Tick runs one tic, then D_Display wipes from the
    // demo screen to the level.
    g.ticker_level();
    // D_Display: the level is drawn once before the wipe (R_RenderPlayerView
    // with the default screenblocks 10 and high detail).
    let vs = ViewSize::new(10, 0);
    let cp = g.world.consoleplayer;
    render_player_view(&mut g.world, &vs, cp);
    let frames = wipe_melt_frames(&mut g.world.rnd, 320, 200);
    for l in g.world.snd.out.drain(..) {
        out.extend_from_slice(l.as_bytes());
        out.push(b'\n');
    }
    if let Some(what) = &g.world.unimplemented {
        return Err(Stop::Error(WadError(format!("not ported yet: {what}"))));
    }

    for s in dump_level(&g.world) {
        let h = tb_hash(full, s.name, &s.text);
        let _ = writeln!(out, "{} {} {:016x}", s.name, s.count, h);
    }
    let l = &g.world.level;
    let _ = writeln!(out, "reject {} {:016x}", l.rejectmatrix.len(), Fnv64::hash(&l.rejectmatrix));
    let st = dump_state(&g.world, GS_LEVEL);
    let h = tb_hash(full, "state", &st);
    let _ = writeln!(out, "state {h:016x}");
    Ok(frames)
}
