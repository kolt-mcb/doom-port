//! Angles and distances: `SlopeDiv` (tables.c), `R_PointToAngle`,
//! `R_PointToAngle2` and `R_PointToDist` (r_main.c), `P_AproxDistance` and
//! `P_PointOnDivlineSide` (p_maputl.c).
//!
//! The C does its coordinate arithmetic in `int` and relies on two's
//! complement wrap-around; here that is spelled out with wrapping operations.

use crate::fixed::{fixed_div, fixed_mul, Fixed, FRACBITS};
use crate::tables::{FINESINE, TANTOANGLE};

/// Binary angle: the full circle is 2^32.
pub type Angle = u32;

pub const ANG45: Angle = 0x2000_0000;
pub const ANG90: Angle = 0x4000_0000;
pub const ANG180: Angle = 0x8000_0000;
pub const ANG270: Angle = 0xc000_0000;

pub const FINEANGLES: usize = 8192;
pub const FINEMASK: usize = FINEANGLES - 1;
pub const ANGLETOFINESHIFT: u32 = 19;

pub const SLOPERANGE: u32 = 2048;
pub const SLOPEBITS: u32 = 11;
pub const DBITS: u32 = FRACBITS - SLOPEBITS;

/// `SlopeDiv`: an index into `tantoangle`, 0..=SLOPERANGE.
pub fn slope_div(num: u32, den: u32) -> u32 {
    if den < 512 {
        return SLOPERANGE;
    }
    let ans = (num << 3) / (den >> 8);
    if ans <= SLOPERANGE {
        ans
    } else {
        SLOPERANGE
    }
}

fn tan_to_angle(i: u32) -> Angle {
    TANTOANGLE[i as usize]
}

/// `R_PointToAngle` with the view at (`viewx`, `viewy`).
pub fn point_to_angle(viewx: Fixed, viewy: Fixed, x: Fixed, y: Fixed) -> Angle {
    let mut x = x.wrapping_sub(viewx);
    let mut y = y.wrapping_sub(viewy);
    if x == 0 && y == 0 {
        return 0;
    }
    if x >= 0 {
        if y >= 0 {
            if x > y {
                // octant 0
                tan_to_angle(slope_div(y as u32, x as u32))
            } else {
                // octant 1
                ANG90.wrapping_sub(1).wrapping_sub(tan_to_angle(slope_div(x as u32, y as u32)))
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // octant 8
                tan_to_angle(slope_div(y as u32, x as u32)).wrapping_neg()
            } else {
                // octant 7
                ANG270.wrapping_add(tan_to_angle(slope_div(x as u32, y as u32)))
            }
        }
    } else {
        x = x.wrapping_neg();
        if y >= 0 {
            if x > y {
                // octant 3
                ANG180.wrapping_sub(1).wrapping_sub(tan_to_angle(slope_div(y as u32, x as u32)))
            } else {
                // octant 2
                ANG90.wrapping_add(tan_to_angle(slope_div(x as u32, y as u32)))
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // octant 4
                ANG180.wrapping_add(tan_to_angle(slope_div(y as u32, x as u32)))
            } else {
                // octant 5
                ANG270.wrapping_sub(1).wrapping_sub(tan_to_angle(slope_div(x as u32, y as u32)))
            }
        }
    }
}

/// `R_PointToAngle2`: the angle from (x1, y1) to (x2, y2).
pub fn point_to_angle2(x1: Fixed, y1: Fixed, x2: Fixed, y2: Fixed) -> Angle {
    point_to_angle(x1, y1, x2, y2)
}

/// `R_PointToDist` with the view at (`viewx`, `viewy`).
pub fn point_to_dist(viewx: Fixed, viewy: Fixed, x: Fixed, y: Fixed) -> Fixed {
    let mut dx = x.wrapping_sub(viewx).wrapping_abs();
    let mut dy = y.wrapping_sub(viewy).wrapping_abs();
    if dy > dx {
        std::mem::swap(&mut dx, &mut dy);
    }
    let frac = if dx != 0 { fixed_div(dy, dx) } else { 0 };
    // frac is in 0..=FRACUNIT for every input whose differences fit in an int.
    let idx = (frac >> DBITS) as usize;
    let angle = TANTOANGLE[idx].wrapping_add(ANG90) >> ANGLETOFINESHIFT;
    fixed_div(dx, FINESINE[angle as usize])
}

/// `P_AproxDistance`.
pub fn aprox_distance(dx: Fixed, dy: Fixed) -> Fixed {
    let dx = dx.wrapping_abs();
    let dy = dy.wrapping_abs();
    if dx < dy {
        return dx.wrapping_add(dy).wrapping_sub(dx >> 1);
    }
    dx.wrapping_add(dy).wrapping_sub(dy >> 1)
}

/// `divline_t`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Divline {
    pub x: Fixed,
    pub y: Fixed,
    pub dx: Fixed,
    pub dy: Fixed,
}

/// `P_PointOnDivlineSide`: 0 (front) or 1 (back).
pub fn point_on_divline_side(x: Fixed, y: Fixed, line: &Divline) -> i32 {
    if line.dx == 0 {
        if x <= line.x {
            return i32::from(line.dy > 0);
        }
        return i32::from(line.dy < 0);
    }
    if line.dy == 0 {
        if y <= line.y {
            return i32::from(line.dx < 0);
        }
        return i32::from(line.dx > 0);
    }
    let dx = x.wrapping_sub(line.x);
    let dy = y.wrapping_sub(line.y);
    // try to quickly decide by looking at sign bits
    if (line.dy ^ line.dx ^ dx ^ dy) < 0 {
        if (line.dy ^ dx) < 0 {
            return 1; // left is negative
        }
        return 0;
    }
    let left = fixed_mul(line.dy >> 8, dx >> 8);
    let right = fixed_mul(dy >> 8, line.dx >> 8);
    if right < left {
        return 0; // front side
    }
    1 // back side
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed::FRACUNIT;

    #[test]
    fn angles() {
        assert_eq!(point_to_angle2(0, 0, 0, 0), 0);
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1 - TANTOANGLE[0]);
        assert_eq!(point_to_angle2(0, 0, -FRACUNIT, -FRACUNIT), ANG270 - 1 - TANTOANGLE[2048]);
        assert_eq!(slope_div(1, 100), SLOPERANGE);
        assert_eq!(slope_div(1 << 20, 1 << 20), SLOPERANGE);
        assert_eq!(slope_div(1 << 16, 1 << 20), 128);
    }

    #[test]
    fn distances() {
        assert_eq!(aprox_distance(3 * FRACUNIT, -4 * FRACUNIT), 5 * FRACUNIT + FRACUNIT / 2);
        let d = point_to_dist(0, 0, 100 * FRACUNIT, 0);
        assert!((d - 100 * FRACUNIT).abs() < FRACUNIT);
    }

    #[test]
    fn divline() {
        let l = Divline { x: 0, y: 0, dx: FRACUNIT, dy: FRACUNIT };
        assert_eq!(point_on_divline_side(0, FRACUNIT, &l), 1);
        assert_eq!(point_on_divline_side(FRACUNIT, 0, &l), 0);
    }
}
