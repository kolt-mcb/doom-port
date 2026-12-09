//! Fixed-point arithmetic: m_fixed.c of doomgeneric (16.16 numbers).

pub type Fixed = i32;

pub const FRACBITS: u32 = 16;
pub const FRACUNIT: Fixed = 1 << FRACBITS;

/// `FixedMul`: the 64-bit product shifted down, truncated to 32 bits.
pub fn fixed_mul(a: Fixed, b: Fixed) -> Fixed {
    ((i64::from(a) * i64::from(b)) >> FRACBITS) as i32
}

/// `FixedDiv`, the C version: saturates when the quotient would not fit.
pub fn fixed_div(a: Fixed, b: Fixed) -> Fixed {
    // abs() of INT_MIN stays INT_MIN, as in the original.
    if (a.wrapping_abs() >> 14) >= b.wrapping_abs() {
        if (a ^ b) < 0 {
            i32::MIN
        } else {
            i32::MAX
        }
    } else {
        // b != 0 here: abs(a) >> 14 >= 0 would have caught it.
        ((i64::from(a) << 16) / i64::from(b)) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mul_div() {
        assert_eq!(fixed_mul(FRACUNIT, FRACUNIT), FRACUNIT);
        assert_eq!(fixed_mul(-3 * FRACUNIT, FRACUNIT / 2), -3 * FRACUNIT / 2);
        assert_eq!(fixed_div(FRACUNIT, 2 * FRACUNIT), FRACUNIT / 2);
        assert_eq!(fixed_div(5, 0), i32::MAX);
        assert_eq!(fixed_div(-5, 0), i32::MIN);
        assert_eq!(fixed_div(i32::MAX, 1), i32::MAX);
        assert_eq!(fixed_div(-(1 << 30), 3), i32::MIN);
    }
}
