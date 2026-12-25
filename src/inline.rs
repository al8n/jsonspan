//! The inline halves of the cursor's operations: a few compares for what nearly always stands at a
//! token.
//!
//! Each of them accepts or is not sure, and `None` means not sure. None makes an error. What one
//! accepts, its exact half gives, too: the same answer at the same place. The tests hold every one
//! against its exact half at every token.

use crate::{exact::closing, scan};

/// The next token's first byte and its place, if it stands at `at` or behind one blank. Behind a
/// comma and a colon many writers leave one.
#[inline(always)]
pub(crate) fn near(bytes: &[u8], at: usize) -> Option<(u8, usize)> {
  match *bytes.get(at)? {
    byte if byte > b' ' => Some((byte, at)),
    b' ' => match *bytes.get(at + 1)? {
      byte if byte > b' ' => Some((byte, at + 1)),
      _ => None,
    },
    _ => None,
  }
}

const fn opening(object: bool) -> u8 {
  if object { b'{' } else { b'[' }
}

/// Passes an opening bracket, for which a level has to be free. Whether something is inside, and its
/// place; or the place behind the closing bracket, where white space may stand.
#[inline(always)]
pub(crate) fn enter(bytes: &[u8], at: usize, object: bool) -> Option<(bool, usize)> {
  if *bytes.get(at)? != opening(object) {
    return None;
  }
  let (found, first) = near(bytes, at + 1)?;
  if found == closing(object) {
    Some((false, first + 1))
  } else if !object || found == b'"' {
    Some((true, first))
  } else {
    None
  }
}

/// Passes what stands behind a value, when something is open. Whether another one follows, and its
/// place; or the place behind the closing bracket, where white space may stand.
#[inline(always)]
pub(crate) fn next(bytes: &[u8], at: usize, object: bool) -> Option<(bool, usize)> {
  let found = *bytes.get(at)?;
  if found == b',' {
    let (found, next) = near(bytes, at + 1)?;
    let fits = if object {
      found == b'"'
    } else {
      !matches!(found, b'}' | b']')
    };
    fits.then_some((true, next))
  } else {
    (found == closing(object)).then_some((false, at + 1))
  }
}

/// The closing quote of a text that has no escape and at most `limit` bytes, if it stands among the
/// 16 bytes behind the opening one. So many have to be left, whether the text needs them or not.
#[inline(always)]
pub(crate) fn text(bytes: &[u8], at: usize, limit: u32) -> Option<usize> {
  let [b'"', window @ ..] = bytes.get(at..)?.first_chunk::<17>()? else {
    return None;
  };
  let length = scan::text_in(window)?;
  (window.get(length) == Some(&b'"') && length as u32 <= limit).then_some(at + 1 + length)
}

/// A name as [`text`], with the colon right behind it. Its closing quote, and the place of the
/// value.
#[inline(always)]
pub(crate) fn key(bytes: &[u8], at: usize, limit: u32) -> Option<(usize, usize)> {
  let end = text(bytes, at, limit)?;
  if *bytes.get(end + 1)? != b':' {
    return None;
  }
  let (_, value) = near(bytes, end + 2)?;
  Some((end, value))
}

/// The place behind `word`, if it stands here.
#[inline(always)]
pub(crate) fn word(bytes: &[u8], at: usize, word: &[u8]) -> Option<usize> {
  let here = bytes.get(at..)?.starts_with(word);
  here.then_some(at + word.len())
}

/// The place behind an array or an object with nothing inside, for which a level has to be free. It
/// is passed over, so any closing bracket will do.
#[inline(always)]
pub(crate) fn empty(bytes: &[u8], at: usize) -> Option<usize> {
  let brackets = bytes.get(at..)?.first_chunk::<2>()?;
  matches!(brackets, [b'{' | b'[', b'}' | b']']).then_some(at + 2)
}

/// The place behind the innermost bracket that is open, if it closes right here.
#[inline(always)]
pub(crate) fn close(bytes: &[u8], at: usize) -> Option<usize> {
  matches!(*bytes.get(at)?, b'}' | b']').then_some(at + 1)
}

#[cfg(test)]
mod tests;
