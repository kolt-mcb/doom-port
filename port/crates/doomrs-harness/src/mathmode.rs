//! `math` mode: `op_math` of ref/harness/dg_harness.c.

use std::io::Write;

use doomrs::geom::{
    aprox_distance, point_on_divline_side, point_to_angle2, point_to_dist, slope_div, Divline, FINEANGLES,
};
use doomrs::fixed::{fixed_div, fixed_mul};
use doomrs::random::Random;
use doomrs::tables::{FINESINE, FINETANGENT, TANTOANGLE};

use crate::script::{Scan, Script};

/// `die()` of the reference: the message, and the trace ends with `END error`.
pub struct Die(pub &'static str);

/// `(fixed_t) x` of a `long long`: keeps the low 32 bits.
fn fx(x: i64) -> i32 {
    x as i32
}

/// Writes `n` numbers from `next`, separated by spaces and ended by a newline
/// (nothing at all when `n <= 0`).
fn randoms(out: &mut Vec<u8>, n: i64, mut next: impl FnMut() -> i32) {
    let mut k: i64 = 0;
    while k < n {
        let sep = if k + 1 < n { ' ' } else { '\n' };
        let _ = write!(out, "{}{}", next(), sep);
        k += 1;
    }
}

/// Writes the mode's lines to `out`.
pub fn run(sc: &Script, out: &mut Vec<u8>) -> Result<(), Die> {
    let mut rng = Random::new();
    for line in &sc.ops {
        // sscanf(line, "%31s %lld %lld %lld %lld %lld %lld", op, &a[0], ...)
        let mut s = Scan::new(line);
        let op = match s.tok(31) {
            Some(op) => op,
            None => continue,
        };
        let mut a = [0i64; 6];
        for v in a.iter_mut() {
            match s.int() {
                Some(x) => *v = x,
                None => break,
            }
        }
        match &op[..] {
            b"fixedmul" => {
                let _ = writeln!(out, "{}", fixed_mul(fx(a[0]), fx(a[1])));
            }
            b"fixeddiv" => {
                let _ = writeln!(out, "{}", fixed_div(fx(a[0]), fx(a[1])));
            }
            b"pointtoangle" => {
                let _ = writeln!(out, "{}", point_to_angle2(fx(a[0]), fx(a[1]), fx(a[2]), fx(a[3])));
            }
            b"pointtodist" => {
                // The reference sets the globals viewx, viewy first.
                let _ = writeln!(out, "{}", point_to_dist(fx(a[0]), fx(a[1]), fx(a[2]), fx(a[3])));
            }
            b"aproxdist" => {
                let _ = writeln!(out, "{}", aprox_distance(fx(a[0]), fx(a[1])));
            }
            b"slopediv" => {
                let _ = writeln!(out, "{}", slope_div(a[0] as u32, a[1] as u32));
            }
            b"finesine" => {
                let m = (5 * FINEANGLES / 4) as i64;
                let i = ((a[0] % m) + m) % m;
                let _ = writeln!(out, "{}", FINESINE[i as usize]);
            }
            b"finetangent" => {
                let i = a[0] & (FINEANGLES as i64 / 2 - 1);
                let _ = writeln!(out, "{}", FINETANGENT[i as usize]);
            }
            b"tantoangle" => {
                let _ = writeln!(out, "{}", TANTOANGLE[(a[0] & 2047) as usize]);
            }
            b"divlineside" => {
                let d = Divline { x: fx(a[2]), y: fx(a[3]), dx: fx(a[4]), dy: fx(a[5]) };
                let _ = writeln!(out, "{}", point_on_divline_side(fx(a[0]), fx(a[1]), &d));
            }
            b"prandom" => randoms(out, a[0], || rng.p_random()),
            b"mrandom" => randoms(out, a[0], || rng.m_random()),
            b"clearrandom" => {
                rng.clear();
                out.extend_from_slice(b"ok\n");
            }
            _ => return Err(Die("unknown math op")),
        }
    }
    Ok(())
}
