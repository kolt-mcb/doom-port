//! `patch` mode: `op_patch` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::trace::Fnv64;
use doomrs::video::{draw_patch, SCREENHEIGHT, SCREENWIDTH};
use doomrs::wad::Wad;

use crate::script::{strtol0, Scan, Script};
use crate::wadmode::Stop;

/// Writes the mode's lines to `out` and, with `--full`, each hashed screen
/// to `full`.
pub fn run(sc: &Script, out: &mut Vec<u8>, full: &mut Option<Vec<u8>>) -> Result<(), Stop> {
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
        let mut n = 0;
        let mut name: Vec<u8> = Vec::new();
        let (mut x, mut y) = (0i32, 0i32);
        let op = s.tok(31);
        if let Some(op) = &op {
            n = 1;
            if let Some(a) = s.tok(63) {
                name = a;
                n = 2;
                if let Some(v) = s.int() {
                    x = v as i32;
                    n = 3;
                    if let Some(v) = s.int() {
                        y = v as i32;
                        n = 4;
                    }
                }
            }
        }
        let Some(op) = op else { continue };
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
                draw_patch(&mut buf, x, y, p, &op[..] == b"patchflip")?;
            }
            b"hash" => {
                let _ = writeln!(out, "{:016x}", Fnv64::hash(&buf));
                if let Some(f) = full.as_mut() {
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
