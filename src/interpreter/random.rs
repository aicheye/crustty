//! The `rand` generator of glibc, so that a seed gives the same numbers as a
//! program compiled with gcc on Linux.

/// Numbers that the next one is computed from.
const STATE_SIZE: usize = 31;

pub(crate) struct Random {
    state: [u32; STATE_SIZE],
    next: usize,
}

impl Random {
    /// The state after `srand(seed)`.
    pub fn new(seed: u32) -> Self {
        let mut state = [0; STATE_SIZE];
        let mut n = i64::from(seed.max(1) as i32);
        for slot in &mut state {
            *slot = n as u32;
            n = (n * 16807) % 2_147_483_647;
            if n < 0 {
                n += 2_147_483_647;
            }
        }
        let mut random = Random { state, next: 3 };
        for _ in 0..310 {
            random.next();
        }
        random
    }

    /// The result of `rand()`.
    pub fn next(&mut self) -> i32 {
        let three_back = self.state[(self.next + STATE_SIZE - 3) % STATE_SIZE];
        let slot = &mut self.state[self.next];
        *slot = slot.wrapping_add(three_back);
        self.next = (self.next + 1) % STATE_SIZE;
        (*slot >> 1) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_match_glibc() {
        let mut random = Random::new(1);
        let first: Vec<_> = (0..3).map(|_| random.next()).collect();
        assert_eq!(first, [1_804_289_383, 846_930_886, 1_681_692_777]);
        assert_eq!(Random::new(42).next(), 71_876_166);
    }
}
