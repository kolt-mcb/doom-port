//! doomrs-harness [--full FILE] <wad-dir> <script> <out>
//!
//! Same command line and same trace as the reference (ref/build/doomref).
//! Exit code 3 means "this mode is not implemented yet": checks report the
//! case as skipped, not failed.
#![forbid(unsafe_code)]

mod levelmode;
mod mathmode;
mod patchmode;
mod script;
mod simmode;
mod texturemode;
mod viewmode;
mod wadmode;

use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::process::ExitCode;

use doomrs as _;

use script::MODES;

fn main() -> ExitCode {
    let mut args: Vec<Vec<u8>> = std::env::args_os().map(OsStringExt::into_vec).collect();
    let mut full: Option<Vec<u8>> = None;
    if args.len() > 2 && args[1] == b"--full" {
        full = Some(args[2].clone());
        args.drain(1..3);
    }
    if args.len() != 4 {
        eprintln!("usage: doomrs-harness [--full FILE] <wad-dir> <script> <out>");
        return ExitCode::from(2);
    }
    let path = |b: &[u8]| std::path::PathBuf::from(std::ffi::OsStr::from_bytes(b));
    let data = match std::fs::read(path(&args[2])) {
        Ok(s) => s,
        Err(_) => {
            eprintln!("doomrs-harness: cannot open script");
            return ExitCode::from(2);
        }
    };
    let sc = match script::read_script(&data, &args[1]) {
        Ok(sc) => sc,
        Err(msg) => {
            eprintln!("doomrs-harness: {msg}");
            return ExitCode::from(2);
        }
    };
    let mode = MODES[sc.mode];
    if mode != "math" && mode != "wad" && mode != "texture" && mode != "patch" && mode != "level" && mode != "view" && mode != "sim" {
        eprintln!("doomrs-harness: mode '{mode}' is not implemented yet");
        return ExitCode::from(3);
    }
    // Monster AI (sim_combat) is not ported yet: sim mode runs only
    // -nomonsters games.
    if mode == "sim" && !sc.args.iter().any(|a| a.eq_ignore_ascii_case(b"-nomonsters")) {
        eprintln!("doomrs-harness: sim mode with monsters is not implemented yet");
        return ExitCode::from(3);
    }

    let outpath = path(&args[3]);
    let mut out = format!("doomrs-trace 1 {mode}\n").into_bytes();
    if std::fs::write(&outpath, &out).is_err() {
        eprintln!("doomrs-harness: cannot write output");
        return ExitCode::from(2);
    }
    if let Some(f) = &full {
        if std::fs::write(path(f), b"").is_err() {
            eprintln!("doomrs-harness: cannot write --full file");
            return ExitCode::from(2);
        }
    }

    let mut fullbuf: Option<Vec<u8>> = full.as_ref().map(|_| Vec::new());
    let mut frames = 0;
    let mut tick = 0;
    let res = if mode == "math" {
        mathmode::run(&sc, &mut out).map_err(wadmode::Stop::Die)
    } else if mode == "texture" {
        texturemode::run(&sc, &mut out)
    } else if mode == "patch" {
        patchmode::run(&sc, &mut out, &mut fullbuf)
    } else if mode == "view" {
        viewmode::run(&sc, &mut out, &mut fullbuf, &mut frames)
    } else if mode == "level" {
        levelmode::run(&sc, &mut out, &mut fullbuf).map(|f| frames = f)
    } else if mode == "sim" {
        match simmode::run(&sc, &mut out, &mut fullbuf) {
            Ok((f, t)) => {
                frames = f;
                tick = t;
                Ok(())
            }
            Err((e, f, t)) => {
                frames = f;
                tick = t;
                Err(e)
            }
        }
    } else {
        wadmode::run(&sc, &mut out)
    };
    let (end, code) = match res {
        Ok(()) => ("done", 0),
        Err(wadmode::Stop::Die(msg)) => {
            eprintln!("doomrs-harness: {msg}");
            ("error", 2)
        }
        Err(wadmode::Stop::Error(e)) => {
            eprintln!("{e}");
            ("error", 1)
        }
    };
    out.extend_from_slice(format!("END {end} frames={frames} tick={tick}\n").as_bytes());
    if std::fs::write(&outpath, &out).is_err() {
        return ExitCode::from(2);
    }
    if let (Some(f), Some(b)) = (&full, &fullbuf) {
        if std::fs::write(path(f), b).is_err() {
            return ExitCode::from(2);
        }
    }
    ExitCode::from(code)
}
