//! The scanner: it looks at eight bytes at a step.
//!
//! A word is read with its first byte lowest, whatever the processor's own order is. A mark is the
//! top bit of a byte.

const ONES: u64 = 0x0101_0101_0101_0101;
const TOPS: u64 = ONES << 7;
const LOWS: u64 = !TOPS;

/// `byte` in each of the eight places.
const fn each(byte: u8) -> u64 {
  ONES * byte as u64
}

/// The eight bytes at `at`, if so many are left.
#[inline(always)]
fn word(bytes: &[u8], at: usize) -> Option<u64> {
  let (word, _) = bytes.get(at..)?.split_first_chunk()?;
  Some(u64::from_le_bytes(*word))
}

/// The place of the first byte at or behind `at` that `marks` marks in a word and that `is` for one
/// byte. The end of `bytes`, or a place behind it, if there is none.
#[inline(always)]
fn seek(bytes: &[u8], mut at: usize, marks: impl Fn(u64) -> u64, is: impl Fn(u8) -> bool) -> usize {
  while let Some(word) = word(bytes, at) {
    let marks = marks(word);
    if marks != 0 {
      return at + (marks.trailing_zeros() / 8) as usize;
    }
    at += 8;
  }
  while let Some(&byte) = bytes.get(at) {
    if is(byte) {
      break;
    }
    at += 1;
  }
  at
}

/// Marks the first quote, backslash or control byte. A mark above the first one may be wrong,
/// because a subtraction borrows from the next byte.
const fn stops(word: u64) -> u64 {
  let quote = (word ^ each(b'"')).wrapping_sub(ONES);
  let backslash = (word ^ each(b'\\')).wrapping_sub(ONES);
  let control = word.wrapping_sub(each(0x20));
  (quote | backslash | control) & !word & TOPS
}

/// Marks every byte that is no digit, and no other.
const fn no_digits(word: u64) -> u64 {
  let above_nine = ((word ^ each(b'0')) & LOWS) + each(0x7F - 9);
  (above_nine | word) & TOPS
}

/// Marks every byte that is zero, and no other.
const fn zeros(word: u64) -> u64 {
  !(((word & LOWS) + LOWS) | word) & TOPS
}

/// Marks every byte that is no white space, and no other. The cheaper test in [`stops`] would not do:
/// a blank makes the `!` behind it look like one.
const fn no_blanks(word: u64) -> u64 {
  let blanks = zeros(word ^ each(b' '))
    | zeros(word ^ each(b'\t'))
    | zeros(word ^ each(b'\n'))
    | zeros(word ^ each(b'\r'));
  !blanks & TOPS
}

/// Whether `byte` cannot stand in a text as it is: a quote, a backslash or a control byte.
const fn is_stop(byte: u8) -> bool {
  matches!(byte, b'"' | b'\\' | 0..=0x1F)
}

/// Where a text stops, at or behind `at`: a quote, a backslash or a control byte.
pub(crate) fn text(bytes: &[u8], at: usize) -> usize {
  seek(bytes, at, stops, is_stop)
}

/// Scans up to 64 bytes from `at` for a quote, backslash, or control byte.
///
/// Returns `Some(stop_at)` if a stop or the end of `bytes` lies within 64 bytes, or `None` if all
/// 64 bytes are plain text characters (so the text extends past 64 bytes and takes the mask road).
#[inline(always)]
pub(crate) fn text_within_64(bytes: &[u8], at: usize) -> Option<usize> {
  let Some(chunk) = bytes.get(at..).and_then(|rest| rest.first_chunk::<64>()) else {
    return Some(text(bytes, at));
  };
  let (words, _) = chunk.as_chunks::<8>();
  for (idx, word) in words.iter().enumerate() {
    let marks = stops(u64::from_le_bytes(*word));
    if marks != 0 {
      return Some(at + idx * 8 + (marks.trailing_zeros() / 8) as usize);
    }
  }
  None
}

/// The place of the first quote, backslash or control byte among 16 bytes, without a branch that
/// depends on it.
#[inline(always)]
pub(crate) fn text_in(window: &[u8; 16]) -> Option<usize> {
  let ([low, high], _) = window.as_chunks::<8>() else {
    return None; // not reached: 16 bytes are two halves
  };
  let marks = u128::from(stops(u64::from_le_bytes(*high))) << 64
    | u128::from(stops(u64::from_le_bytes(*low)));
  (marks != 0).then(|| (marks.trailing_zeros() / 8) as usize)
}

/// The first byte at or behind `at` that is no digit.
pub(crate) fn digits(bytes: &[u8], at: usize) -> usize {
  seek(bytes, at, no_digits, |byte| !byte.is_ascii_digit())
}

/// The first byte at or behind `at` that is no white space.
#[inline]
pub(crate) fn blanks(bytes: &[u8], at: usize) -> usize {
  // Between most tokens there is none.
  if bytes.get(at).is_none_or(|&byte| byte > b' ') {
    return at;
  }
  seek(bytes, at, no_blanks, |byte| {
    !matches!(byte, b' ' | b'\t' | b'\n' | b'\r')
  })
}
