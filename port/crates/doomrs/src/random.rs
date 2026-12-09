//! The two random number generators of m_random.c: one table, two indices.

use crate::tables::RNDTABLE;

/// `rndindex` (menus, effects) and `prndindex` (the game simulation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Random {
    pub rndindex: usize,
    pub prndindex: usize,
}

impl Random {
    pub fn new() -> Self {
        Self::default()
    }

    /// `P_Random`: 0..255, used by the game simulation (demo-synced).
    pub fn p_random(&mut self) -> i32 {
        self.prndindex = (self.prndindex + 1) & 0xff;
        i32::from(RNDTABLE[self.prndindex])
    }

    /// `M_Random`: 0..255, for things that do not affect the simulation.
    pub fn m_random(&mut self) -> i32 {
        self.rndindex = (self.rndindex + 1) & 0xff;
        i32::from(RNDTABLE[self.rndindex])
    }

    /// `M_ClearRandom`.
    pub fn clear(&mut self) {
        self.rndindex = 0;
        self.prndindex = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_indices() {
        let mut r = Random::new();
        let p1 = r.p_random();
        let m1 = r.m_random();
        assert_eq!(p1, m1);
        assert_eq!(p1, i32::from(RNDTABLE[1]));
        r.p_random();
        r.clear();
        assert_eq!(r.p_random(), p1);
    }
}
