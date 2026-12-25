use std::{
  fmt::Debug,
  format,
  string::{String, ToString as _},
};

use super::*;
use crate::{Cursor, Error, ErrorKind, Limits};

/// Runs an operation on a text that it has to pass as a whole.
fn whole<'a, T>(
  text: &'a str,
  operation: impl FnOnce(&mut Cursor<'a>) -> Result<T, Error>,
) -> Result<T, Error> {
  let mut cursor = Cursor::new(text, Limits::new());
  let answer = operation(&mut cursor)?;
  assert_eq!(cursor.end(), Ok(()), "{text}");
  Ok(answer)
}

fn int<T: Int>(text: &str) -> Result<T, ErrorKind> {
  let bare = whole(text, Cursor::int);
  let quoted = whole(&format!("\"{text}\""), Cursor::quoted_int::<T>);
  match (bare, quoted) {
    (Ok(int), Ok(_)) => Ok(int),
    (Err(bare), Err(quoted)) if bare.kind() == quoted.kind() => Err(bare.kind()),
    _ => panic!("{text} is read in two ways"),
  }
}

fn digits<T: Unsigned + PartialEq + Debug>(text: &str) -> Result<(bool, T, i32), ErrorKind> {
  let digits = whole(text, Cursor::digits);
  let quoted = whole(&format!("\"{text}\""), Cursor::quoted_digits);
  assert_eq!(
    digits.map_err(|error| error.kind()),
    quoted.map_err(|error| error.kind()),
    "{text}"
  );
  digits
    .map(|digits| (digits.is_negative(), digits.digits(), digits.scale()))
    .map_err(|error| error.kind())
}

/// Around both ends of each type, against the arithmetic of the next larger one.
#[test]
fn the_edges_of_every_type() {
  macro_rules! edges {
    ($($int:ty),*) => {$(
      for edge in [i128::from(<$int>::MIN), i128::from(<$int>::MAX), 0] {
        for distance in (-300..=300).step_by(if cfg!(miri) { 43 } else { 1 }) {
          let value = edge + distance;
          let expected = <$int>::try_from(value).map_err(|_| ErrorKind::OutOfRange);
          assert_eq!(int::<$int>(&value.to_string()), expected, "{value}");
        }
      }
    )*};
  }
  edges!(u8, u16, u32, u64, i8, i16, i32, i64);
}

#[test]
fn the_edges_of_128_bits() {
  let unsigned = "340282366920938463463374607431768211455";
  assert_eq!(int(unsigned), Ok(u128::MAX));
  assert_eq!(
    int::<u128>("340282366920938463463374607431768211456"),
    Err(ErrorKind::OutOfRange)
  );
  assert_eq!(
    int::<u128>("1000000000000000000000000000000000000000"),
    Err(ErrorKind::OutOfRange)
  );
  assert_eq!(int::<i128>(unsigned), Err(ErrorKind::OutOfRange));
  assert_eq!(int(&i128::MAX.to_string()), Ok(i128::MAX));
  assert_eq!(int(&i128::MIN.to_string()), Ok(i128::MIN));
  assert_eq!(
    int::<i128>("170141183460469231731687303715884105728"),
    Err(ErrorKind::OutOfRange)
  );
  assert_eq!(
    int::<i128>("-170141183460469231731687303715884105729"),
    Err(ErrorKind::OutOfRange)
  );
}

#[test]
fn a_minus_and_zero() {
  assert_eq!(int::<i8>("-0"), Ok(0));
  assert_eq!(int::<u8>("-0"), Err(ErrorKind::OutOfRange));
  assert_eq!(int::<u8>("-1"), Err(ErrorKind::OutOfRange));
  assert_eq!(digits::<u64>("-0"), Ok((true, 0, 0)));
  assert_eq!(digits::<u64>("-0.00"), Ok((true, 0, 2)));
}

#[test]
fn an_integer_is_one_by_its_spelling() {
  for text in [
    "1.0",
    "1e2",
    "1E-2",
    "0.0",
    "100000000000000000000000000000000000000000.0",
  ] {
    assert_eq!(int::<u64>(text), Err(ErrorKind::NotAnInteger), "{text}");
  }
}

#[test]
fn digits_and_a_scale() {
  for (text, expected) in [
    ("14.3161", (false, 143161, 4)),
    ("1.50", (false, 150, 2)),
    ("0.000123", (false, 123, 6)),
    ("1e3", (false, 1, -3)),
    ("-1.25E+1", (true, 125, 1)),
    ("1.25e-1", (false, 125, 3)),
    ("0.00e+00000000000000000000000000000001", (false, 0, 1)),
    ("18446744073709551615", (false, u64::MAX, 0)),
    (
      "0.00000000000000000000000000000000000000000000000001",
      (false, 1, 50),
    ),
  ] {
    assert_eq!(digits(text), Ok(expected), "{text}");
  }
  assert_eq!(
    digits::<u64>("18446744073709551616"),
    Err(ErrorKind::OutOfRange)
  );
  assert_eq!(
    digits::<u64>("1844674407370955161.6"),
    Err(ErrorKind::OutOfRange)
  );
  assert_eq!(
    digits("1844674407370955161.6"),
    Ok((false, 18_446_744_073_709_551_616_u128, 1))
  );
}

/// The scale has to have a negative, and nothing wraps on the way to it.
#[test]
fn the_edges_of_the_scale() {
  let scale = |text: &str| digits::<u64>(text).map(|(_, _, scale)| scale);
  assert_eq!(scale("1e2147483647"), Ok(-i32::MAX));
  assert_eq!(scale("1e2147483648"), Err(ErrorKind::OutOfRange));
  assert_eq!(scale("1.5e2147483648"), Ok(-i32::MAX));
  assert_eq!(scale("1e-2147483647"), Ok(i32::MAX));
  assert_eq!(scale("1.5e-2147483646"), Ok(i32::MAX));
  assert_eq!(scale("1.5e-2147483647"), Err(ErrorKind::OutOfRange));
  assert_eq!(scale("0e18446744073709551615"), Err(ErrorKind::OutOfRange));
  assert_eq!(scale("0e18446744073709551616"), Err(ErrorKind::OutOfRange));
  assert_eq!(
    scale("0e-99999999999999999999999999"),
    Err(ErrorKind::OutOfRange)
  );
}

/// Numbers with 0 to 42 digits, the point at every place, against arithmetic digit by digit.
#[test]
fn every_length_and_every_point() {
  const DIGITS: &str = "987654321098765432109876543210987654321098";
  for length in 1..=DIGITS.len() {
    let mut value = Some(0u128);
    for digit in DIGITS[..length].bytes() {
      let digit = u128::from(digit - b'0');
      value = value.and_then(|value| value.checked_mul(10)?.checked_add(digit));
    }
    for part in 0..length {
      let (whole, part) = DIGITS[..length].split_at(length - part);
      let text: String = if part.is_empty() {
        whole.into()
      } else {
        format!("{whole}.{part}")
      };
      let expected = value.map(|value| (false, value, part.len() as i32));
      assert_eq!(
        digits(&text),
        expected.ok_or(ErrorKind::OutOfRange),
        "{text}"
      );
    }
  }
}
