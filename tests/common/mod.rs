//! What the tests share: texts to read, and the plainest reader there is to compare with.
#![allow(dead_code, reason = "each test uses a part of it")]

pub mod documents;
pub mod plain;

/// Numbers that look random and are the same in every run.
pub struct Random(u64);

impl Random {
  pub fn new(seed: u64) -> Self {
    Self(seed)
  }

  pub fn next(&mut self) -> u64 {
    // splitmix64
    self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = self.0;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
  }

  /// One of `0..end`.
  pub fn below(&mut self, end: usize) -> usize {
    (self.next() % end as u64) as usize
  }

  /// True `percent` times in a hundred.
  pub fn chance(&mut self, percent: usize) -> bool {
    self.below(100) < percent
  }

  pub fn pick<T: Copy>(&mut self, from: &[T]) -> T {
    from[self.below(from.len())]
  }
}

/// How often a test looks at a random text. Miri is a thousand times slower.
pub const fn rounds(count: usize) -> usize {
  if cfg!(miri) { count / 1000 } else { count }
}
