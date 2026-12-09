//! Angles and distances seen from the view point: `R_PointToAngle`,
//! `R_PointToAngle2` and `R_PointToDist` of r_main.c.
//!
//! The C reads the globals `viewx`/`viewy`; here they are arguments.

use crate::fixed::{fixed_div, Fixed};
use crate::tables::{slope_div, Angle, ANG180, ANG270, ANG90, ANGLETOFINESHIFT, DBITS, FINESINE, TANTOANGLE};

fn tan_to_angle(num: Fixed, den: Fixed) -> Angle {
    TANTOANGLE[slope_div(num as u32, den as u32) as usize]
}

/// `R_PointToAngle(x, y)` with the view at (`viewx`, `viewy`): the angle of
/// the point as seen from the view point, by octant and table lookup.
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
                tan_to_angle(y, x)
            } else {
                // octant 1
                ANG90.wrapping_sub(1).wrapping_sub(tan_to_angle(x, y))
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // octant 8
                tan_to_angle(y, x).wrapping_neg()
            } else {
                // octant 7
                ANG270.wrapping_add(tan_to_angle(x, y))
            }
        }
    } else {
        x = x.wrapping_neg();
        if y >= 0 {
            if x > y {
                // octant 3
                ANG180.wrapping_sub(1).wrapping_sub(tan_to_angle(y, x))
            } else {
                // octant 2
                ANG90.wrapping_add(tan_to_angle(x, y))
            }
        } else {
            y = y.wrapping_neg();
            if x > y {
                // octant 4
                ANG180.wrapping_add(tan_to_angle(y, x))
            } else {
                // octant 5
                ANG270.wrapping_sub(1).wrapping_sub(tan_to_angle(x, y))
            }
        }
    }
}

/// `R_PointToAngle2`: the angle from (x1, y1) to (x2, y2). (The C also
/// leaves `viewx`/`viewy` set to x1/y1; callers that rely on that must do
/// it themselves.)
pub fn point_to_angle2(x1: Fixed, y1: Fixed, x2: Fixed, y2: Fixed) -> Angle {
    point_to_angle(x1, y1, x2, y2)
}

/// `R_PointToDist(x, y)` with the view at (`viewx`, `viewy`).
pub fn point_to_dist(viewx: Fixed, viewy: Fixed, x: Fixed, y: Fixed) -> Fixed {
    let mut dx = x.wrapping_sub(viewx).wrapping_abs();
    let mut dy = y.wrapping_sub(viewy).wrapping_abs();

    if dy > dx {
        std::mem::swap(&mut dx, &mut dy);
    }

    // Fix crashes in udm1.wad
    let frac = if dx != 0 { fixed_div(dy, dx) } else { 0 };

    // 0 <= frac <= FRACUNIT whenever the differences fit in 32 bits, so
    // the index is at most SLOPERANGE.
    let angle = (TANTOANGLE[(frac >> DBITS) as usize].wrapping_add(ANG90) >> ANGLETOFINESHIFT) as usize;

    // use as cosine
    fixed_div(dx, FINESINE[angle])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixed::FRACUNIT;
    use crate::tables::ANG45;

    #[test]
    fn octants() {
        assert_eq!(point_to_angle2(0, 0, 0, 0), 0);
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, 0), 0);
        assert_eq!(point_to_angle2(0, 0, FRACUNIT, FRACUNIT), ANG90 - 1 - ANG45);
        assert_eq!(point_to_angle2(0, 0, 0, FRACUNIT), ANG90 - 1);
        assert_eq!(point_to_angle2(0, 0, -FRACUNIT, 0), ANG180 - 1);
        assert_eq!(point_to_angle2(0, 0, 0, -FRACUNIT), ANG270);
        assert_eq!(point_to_angle2(FRACUNIT, FRACUNIT, FRACUNIT, FRACUNIT), 0);
    }

    #[test]
    fn dist() {
        assert_eq!(point_to_dist(0, 0, 0, 0), fixed_div(0, FINESINE[(ANG90 >> ANGLETOFINESHIFT) as usize]));
        let d = point_to_dist(0, 0, 3 * FRACUNIT, 4 * FRACUNIT);
        assert!((d - 5 * FRACUNIT).abs() < FRACUNIT / 50, "{d}");
    }
}
