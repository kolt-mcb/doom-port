//! Map geometry helpers of p_maputl.c that need no level:
//! `P_AproxDistance` and `P_PointOnDivlineSide`.

use crate::fixed::{fixed_mul, Fixed};

/// `divline_t`: a line through (x, y) in direction (dx, dy).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DivLine {
    pub x: Fixed,
    pub y: Fixed,
    pub dx: Fixed,
    pub dy: Fixed,
}

/// `P_AproxDistance`: a cheap distance estimate.
pub fn aprox_distance(dx: Fixed, dy: Fixed) -> Fixed {
    let dx = dx.wrapping_abs();
    let dy = dy.wrapping_abs();
    if dx < dy {
        dx.wrapping_add(dy).wrapping_sub(dx >> 1)
    } else {
        dx.wrapping_add(dy).wrapping_sub(dy >> 1)
    }
}

/// `P_PointOnDivlineSide`: 0 (front) or 1 (back).
pub fn point_on_divline_side(x: Fixed, y: Fixed, line: &DivLine) -> i32 {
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
            return 1; // (left is negative)
        }
        return 0;
    }

    let left = fixed_mul(line.dy >> 8, dx >> 8);
    let right = fixed_mul(dy >> 8, line.dx >> 8);

    if right < left {
        0 // front side
    } else {
        1 // back side
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance() {
        assert_eq!(aprox_distance(3, 4), 3 + 4 - 1);
        assert_eq!(aprox_distance(-4, 3), 4 + 3 - 1);
        assert_eq!(aprox_distance(0, 0), 0);
    }

    #[test]
    fn sides() {
        let l = DivLine { x: 0, y: 0, dx: 1 << 16, dy: 0 };
        assert_eq!(point_on_divline_side(5, 1, &l), 1);
        assert_eq!(point_on_divline_side(5, -1, &l), 0);
        let d = DivLine { x: 0, y: 0, dx: 1 << 16, dy: 1 << 16 };
        assert_eq!(point_on_divline_side(1 << 20, 0, &d), 0);
        assert_eq!(point_on_divline_side(0, 1 << 20, &d), 1);
    }
}
