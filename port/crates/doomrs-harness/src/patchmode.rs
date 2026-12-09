//! `patch` mode: `op_patch` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::trace::Fnv64;
use doomrs::video::{draw_patch, SCREENHEIGHT, SCREENWIDTH};
use doomrs::wad::{Wad, WadError};

use crate::script::{strtol0, Scan, Script};
use crate::wadmode::Stop;

/// Writes the mode's lines to `out`, and the raw screens to `full` (the
/// `--full` file) when it is given.
pub fn run(sc: &Script, out: &mut Vec<u8>, mut full: Option<&mut Vec<u8>>) -> Result<(), Stop> {
    // data_init: Z_Init, W_AddFile, W_GenerateHashTable.
    let mut wad = Wad::new();
    if !wad.add_file(&sc.wadpath)? {
        return Err(Stop::Die("cannot open iwad"));
    }
    wad.generate_hash_table();
    let mut buf = vec![0u8; SCREENWIDTH * SCREENHEIGHT];
    for line in &sc.ops {
        // sscanf(line, "%31s %63s %d %d", op, name, &x, &y)
        let mut s = Scan::new(line);
        let op = match s.tok(31) {
            Some(op) => op,
            None => continue,
        };
        let mut n = 1;
        let mut name = Vec::new();
        let (mut x, mut y) = (0i32, 0i32);
        s.ws();
        if let Some(a) = s.tok(63) {
            name = a;
            n += 1;
            s.ws();
            if let Some(v) = s.int() {
                x = v as i32;
                n += 1;
                s.ws();
                if let Some(v) = s.int() {
                    y = v as i32;
                    n += 1;
                }
            }
        }
        match &op[..] {
            b"clear" => {
                let c = (strtol0(&name) as i32 & 255) as u8;
                buf.fill(c);
            }
            b"patch" | b"patchflip" => {
                if n != 4 {
                    return Err(Stop::Die("bad patch line"));
                }
                let p = wad.cache_lump_name(&name)?;
                draw_patch(&mut buf, x, y, p, &op[..] == b"patchflip").map_err(|m| Stop::Error(WadError(m)))?;
            }
            b"hash" => {
                let _ = writeln!(out, "{:016x}", Fnv64::hash(&buf));
                if let Some(f) = full.as_deref_mut() {
                    f.extend_from_slice(b"=== screen\n");
                    f.extend_from_slice(&buf);
                    f.push(b'\n');
                }
            }
            _ => return Err(Stop::Die("unknown patch op")),
        }
    }
    Ok(())
}
