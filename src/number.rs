use crate::exact::Number;

/// A number as digits and a scale: `digits · 10^-scale`, negated if [`is_negative`](Self::is_negative).
///
/// It is the number as it is written, and nothing is rounded: `1.50` has the digits 150 and the
/// scale 2, and is not equal to `1.5`. The scale can be negative: `1e3` has the digit 1 and the scale
/// -3. A number that a [`Cursor`](crate::Cursor) has read never has the scale `i32::MIN`, so its
/// scale can be negated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Digits<T> {
  negative: bool,
  digits: T,
  scale: i32,
}

impl<T: Unsigned> Digits<T> {
  /// The number `digits · 10^-scale`, or its negative.
  #[inline]
  pub const fn new(negative: bool, digits: T, scale: i32) -> Self {
    Self {
      negative,
      digits,
      scale,
    }
  }

  /// Whether a `-` stands in front of it. That can be so for zero, too.
  #[inline]
  pub const fn is_negative(&self) -> bool {
    self.negative
  }

  /// Its digits, the point left out.
  #[inline]
  pub const fn digits(&self) -> T {
    self.digits
  }

  /// How many of the digits stand behind the point.
  #[inline]
  pub const fn scale(&self) -> i32 {
    self.scale
  }
}

/// The integers that [`Cursor::int`](crate::Cursor::int) reads: `u8` to `u128` and `i8` to `i128`.
///
/// `usize` is not among them, because then it would depend on the processor whether a text is
/// accepted.
pub trait Int: sealed::Int {}

/// The integers that hold the digits of [`Digits`]: `u64` and `u128`.
pub trait Unsigned: Int {}

impl Unsigned for u64 {}
impl Unsigned for u128 {}

mod sealed {
  pub trait Int: Copy {
    /// The integer of this size, negated if `negative`. `None` if the type does not have it. An
    /// unsigned type has nothing with a `-`, not even zero.
    fn new(negative: bool, magnitude: u128) -> Option<Self>;
  }
}

macro_rules! unsigned {
  ($($int:ty),*) => {$(
    impl Int for $int {}

    impl sealed::Int for $int {
      #[inline]
      fn new(negative: bool, magnitude: u128) -> Option<Self> {
        if negative {
          return None;
        }
        <$int>::try_from(magnitude).ok()
      }
    }
  )*};
}

macro_rules! signed {
  ($($int:ty),*) => {$(
    impl Int for $int {}

    impl sealed::Int for $int {
      #[inline]
      fn new(negative: bool, magnitude: u128) -> Option<Self> {
        // The type has one more below zero than above.
        if magnitude > <$int>::MAX as u128 + u128::from(negative) {
          return None;
        }
        let int = magnitude as $int;
        Some(if negative { int.wrapping_neg() } else { int })
      }
    }
  )*};
}

unsigned!(u8, u16, u32, u64, u128);
signed!(i8, i16, i32, i64, i128);

/// The digits of `whole` and `part`, one behind the other, as a number. `None` if it is above
/// `u128::MAX`.
fn magnitude(whole: &[u8], part: &[u8]) -> Option<u128> {
  let digits = whole.iter().chain(part).map(|digit| digit & 0xF);
  let mut digits = digits.skip_while(|&digit| digit == 0);
  // Nineteen digits always fit into 64 bits.
  let low = digits
    .by_ref()
    .take(19)
    .fold(0u64, |low, digit| low * 10 + u64::from(digit));
  digits.try_fold(u128::from(low), |high, digit| {
    high.checked_mul(10)?.checked_add(u128::from(digit))
  })
}

/// The power behind an `e`. `None` if it is beyond 64 bits.
fn power(bytes: &[u8]) -> Option<i128> {
  let (negative, digits) = match bytes.split_first() {
    Some((b'-', digits)) => (true, digits),
    Some((b'+', digits)) => (false, digits),
    _ => (false, bytes),
  };
  let power = digits.iter().try_fold(0u64, |power, digit| {
    power.checked_mul(10)?.checked_add(u64::from(digit & 0xF))
  })?;
  let power = i128::from(power);
  Some(if negative { -power } else { power })
}

impl Number {
  fn is_negative(self, bytes: &[u8]) -> bool {
    bytes.get(self.start) == Some(&b'-')
  }

  /// The digits in front of the point.
  fn whole(self, bytes: &[u8]) -> &[u8] {
    let first = self.start + usize::from(self.is_negative(bytes));
    bytes.get(first..self.whole).unwrap_or_default()
  }

  /// Whether it is written without a point and without a power.
  pub(crate) const fn is_integer(self) -> bool {
    self.whole == self.end
  }

  /// `None` if `T` does not have it.
  pub(crate) fn to_int<T: Int>(self, bytes: &[u8]) -> Option<T> {
    T::new(self.is_negative(bytes), magnitude(self.whole(bytes), &[])?)
  }

  /// `None` if `T` does not have the digits, or `i32` does not have the scale. The scale has to have
  /// a negative as well, so `i32::MIN` is none.
  pub(crate) fn to_digits<T: Unsigned>(self, bytes: &[u8]) -> Option<Digits<T>> {
    let part = bytes.get(self.whole + 1..self.part).unwrap_or_default();
    let power = match bytes.get(self.part + 1..self.end) {
      Some(bytes) => power(bytes)?,
      None => 0,
    };
    let scale = i32::try_from(part.len() as i128 - power).ok()?;
    scale.checked_neg()?;
    let digits = T::new(false, magnitude(self.whole(bytes), part)?)?;
    Some(Digits::new(self.is_negative(bytes), digits, scale))
  }
}

#[cfg(test)]
mod tests;
