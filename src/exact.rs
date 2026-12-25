//! What each operation of the cursor answers, as functions of the text, a place and the limits.
//!
//! They alone make errors, and none of them knows a cursor: it moves only when it has an answer.
//! A place is an offset in the text. One that lies behind the text's end stands for the end.

use crate::{Error, ErrorKind, Kind, Limits, limits::ANY, names::Table, scan};

pub(crate) type Result<T> = core::result::Result<T, Error>;

// ── bytes

#[cold]
fn end(bytes: &[u8]) -> Error {
  Error::new(ErrorKind::UnexpectedEnd, bytes.len())
}

#[inline]
fn byte(bytes: &[u8], at: usize) -> Result<u8> {
  bytes.get(at).copied().ok_or_else(|| end(bytes))
}

const fn unexpected(at: usize) -> Error {
  Error::new(ErrorKind::UnexpectedByte, at)
}

/// Passes `wanted`.
fn expect(bytes: &[u8], at: usize, wanted: u8) -> Result<usize> {
  if byte(bytes, at)? == wanted {
    Ok(at + 1)
  } else {
    Err(unexpected(at))
  }
}

#[inline]
pub(crate) fn kind(bytes: &[u8], at: usize) -> Result<Kind> {
  Ok(match byte(bytes, at)? {
    b'{' => Kind::Object,
    b'[' => Kind::Array,
    b'"' => Kind::Text,
    b'-' | b'0'..=b'9' => Kind::Number,
    b't' | b'f' => Kind::Bool,
    b'n' => Kind::Null,
    _ => return Err(unexpected(at)),
  })
}

fn want(bytes: &[u8], at: usize, wanted: Kind) -> Result<()> {
  if kind(bytes, at)? == wanted {
    Ok(())
  } else {
    Err(Error::new(ErrorKind::WrongKind, at))
  }
}

/// Holds a token to its limit once it is whole, so that what breaks the grammar is reported as that.
fn keep(length: usize, limit: u32, kind: ErrorKind, at: usize) -> Result<()> {
  if limit != ANY && length as u64 > u64::from(limit) {
    Err(Error::new(kind, at))
  } else {
    Ok(())
  }
}

// ── texts

/// A text whose closing quote is found.
#[derive(Clone, Copy)]
pub(crate) struct Closed {
  /// The place of the closing quote.
  pub(crate) end: usize,
  /// Whether a backslash stands between the quotes.
  pub(crate) escaped: bool,
}

impl Closed {
  /// One without a backslash.
  pub(crate) const fn plain(end: usize) -> Self {
    Self {
      end,
      escaped: false,
    }
  }
}

/// `count` hexadecimal digits at `from`, which belong to the escape whose backslash is at `at`.
fn hex(bytes: &[u8], at: usize, from: usize, count: usize) -> Result<u32> {
  let mut value = 0;
  for place in from..from + count {
    let Some(digit) = char::from(byte(bytes, place)?).to_digit(16) else {
      return Err(Error::new(ErrorKind::InvalidEscape, at));
    };
    value = (value << 4) | digit;
  }
  Ok(value)
}

/// The place behind the escape whose backslash is at `at`, both halves of a surrogate pair.
///
/// Each byte is judged in the order of the text. So the text's end is reported as an end only if
/// what stands in front of it could still go on.
fn escape(bytes: &[u8], at: usize) -> Result<usize> {
  match byte(bytes, at + 1)? {
    b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => return Ok(at + 2),
    b'u' => {}
    _ => return Err(Error::new(ErrorKind::InvalidEscape, at)),
  }
  let lone = Error::new(ErrorKind::LoneSurrogate, at);
  let lead = hex(bytes, at, at + 2, 2)?;
  if matches!(lead, 0xDC..=0xDF) {
    return Err(lone);
  }
  hex(bytes, at, at + 4, 2)?;
  if !matches!(lead, 0xD8..=0xDB) {
    return Ok(at + 6);
  }
  // A high half. The low one, `DC00` to `DFFF`, has to be the next escape.
  let low = at + 6;
  if byte(bytes, low)? != b'\\' || byte(bytes, low + 1)? != b'u' {
    return Err(lone);
  }
  if hex(bytes, low, low + 2, 1)? != 0xD || hex(bytes, low, low + 3, 1)? < 0xC {
    return Err(lone);
  }
  hex(bytes, low, low + 4, 2)?;
  Ok(low + 6)
}

/// The character of the escape whose backslash is at `at`, and the place behind the escape. `None`
/// if the escape is broken, which none is in a text that has been read.
pub(crate) fn character(bytes: &[u8], at: usize) -> Option<(char, usize)> {
  let behind = escape(bytes, at).ok()?;
  let character = match bytes.get(at + 1)? {
    b'b' => '\u{8}',
    b'f' => '\u{c}',
    b'n' => '\n',
    b'r' => '\r',
    b't' => '\t',
    b'u' => {
      let unit = hex(bytes, at, at + 2, 4).ok()?;
      let scalar = if behind == at + 12 {
        let low = hex(bytes, at, at + 8, 4).ok()?;
        0x1_0000 + ((unit & 0x3FF) << 10) + (low & 0x3FF)
      } else {
        unit
      };
      char::from_u32(scalar)?
    }
    &itself => char::from(itself),
  };
  Some((character, behind))
}

/// From behind the opening quote to the closing one.
fn string(bytes: &[u8], mut at: usize) -> Result<Closed> {
  let mut escaped = false;
  loop {
    at = scan::text(bytes, at);
    match byte(bytes, at)? {
      b'"' => return Ok(Closed { end: at, escaped }),
      b'\\' => {
        escaped = true;
        at = escape(bytes, at)?;
      }
      _ => return Err(Error::new(ErrorKind::ControlCharacter, at)),
    }
  }
}

pub(crate) fn text(bytes: &[u8], at: usize, limit: u32) -> Result<Closed> {
  want(bytes, at, Kind::Text)?;
  let text = string(bytes, at + 1)?;
  keep(text.end - at - 1, limit, ErrorKind::TextTooLong, at)?;
  Ok(text)
}

/// A name with its colon, and the place of its value.
pub(crate) fn key(bytes: &[u8], at: usize, limit: u32) -> Result<(Closed, usize)> {
  let name = text(bytes, at, limit)?;
  let colon = scan::blanks(bytes, name.end + 1);
  let value = scan::blanks(bytes, expect(bytes, colon, b':')?);
  Ok((name, value))
}

// ── numbers

/// The places of a number's parts.
#[derive(Clone, Copy)]
pub(crate) struct Number {
  /// Its first character, a digit or a `-`.
  pub(crate) start: usize,
  /// Behind the digits in front of the point.
  pub(crate) whole: usize,
  /// Behind the digits that follow the point. The same as `whole` if there is no point.
  pub(crate) part: usize,
  /// Behind its last character. The same as `part` if there is no power.
  pub(crate) end: usize,
}

/// At least one digit, and the place behind all that follow.
fn digits(bytes: &[u8], at: usize) -> Result<usize> {
  if byte(bytes, at)?.is_ascii_digit() {
    Ok(scan::digits(bytes, at + 1))
  } else {
    Err(Error::new(ErrorKind::InvalidNumber, at))
  }
}

/// The number that begins at `start`, by the grammar of RFC 8259.
fn grammar(bytes: &[u8], start: usize) -> Result<Number> {
  let first = if bytes.get(start) == Some(&b'-') {
    start + 1
  } else {
    start
  };
  let whole = digits(bytes, first)?;
  if whole > first + 1 && bytes.get(first) == Some(&b'0') {
    return Err(Error::new(ErrorKind::InvalidNumber, first + 1));
  }
  let part = if bytes.get(whole) == Some(&b'.') {
    digits(bytes, whole + 1)?
  } else {
    whole
  };
  let end = match (bytes.get(part), bytes.get(part + 1)) {
    (Some(b'e' | b'E'), Some(b'+' | b'-')) => digits(bytes, part + 2)?,
    (Some(b'e' | b'E'), _) => digits(bytes, part + 1)?,
    _ => part,
  };
  Ok(Number {
    start,
    whole,
    part,
    end,
  })
}

pub(crate) fn number(bytes: &[u8], at: usize, limit: u32) -> Result<Number> {
  want(bytes, at, Kind::Number)?;
  let number = grammar(bytes, at)?;
  keep(number.end - at, limit, ErrorKind::NumberTooLong, at)?;
  Ok(number)
}

/// A number between quotes. What is no number there is an [`ErrorKind::InvalidNumber`] at the byte
/// that breaks the grammar, which can be the closing quote.
pub(crate) fn quoted(bytes: &[u8], at: usize, limit: u32) -> Result<Number> {
  want(bytes, at, Kind::Text)?;
  let number = grammar(bytes, at + 1)?;
  if byte(bytes, number.end)? != b'"' {
    return Err(Error::new(ErrorKind::InvalidNumber, number.end));
  }
  keep(number.end - at - 1, limit, ErrorKind::NumberTooLong, at)?;
  Ok(number)
}

// ── literals

/// The place behind the word `true`, `false` or `null`, whose first letter stands at `at`.
pub(crate) fn literal(bytes: &[u8], mut at: usize) -> Result<usize> {
  let word: &[u8] = match byte(bytes, at)? {
    b't' => b"true",
    b'f' => b"false",
    _ => b"null",
  };
  for &letter in word {
    at = expect(bytes, at, letter)?;
  }
  Ok(at)
}

// ── objects and arrays

pub(crate) const fn closing(object: bool) -> u8 {
  if object { b'}' } else { b']' }
}

/// Passes an opening bracket. Whether something is inside, and the place of it; or the place behind
/// the closing bracket.
pub(crate) fn enter(
  bytes: &[u8],
  at: usize,
  object: bool,
  depth: u32,
  limits: Limits,
) -> Result<(bool, usize)> {
  want(bytes, at, if object { Kind::Object } else { Kind::Array })?;
  if depth >= limits.depth() {
    return Err(Error::new(ErrorKind::TooDeep, at));
  }
  let first = scan::blanks(bytes, at + 1);
  let found = byte(bytes, first)?;
  if found == closing(object) {
    return Ok((false, scan::blanks(bytes, first + 1)));
  }
  if object && found != b'"' {
    return Err(unexpected(first));
  }
  Ok((true, first))
}

/// Passes what stands behind a value. Whether another one follows, and its place; or the place
/// behind the closing bracket.
pub(crate) fn next(bytes: &[u8], at: usize, object: bool, depth: u32) -> Result<(bool, usize)> {
  let found = byte(bytes, at)?;
  // With nothing open, neither a comma nor a bracket belongs here.
  if depth > 0 {
    if found == closing(object) {
      return Ok((false, scan::blanks(bytes, at + 1)));
    }
    if found == b',' {
      let next = scan::blanks(bytes, at + 1);
      let fits = match byte(bytes, next)? {
        b'"' => true,
        b'}' | b']' => false,
        _ => !object,
      };
      return if fits {
        Ok((true, next))
      } else {
        Err(unexpected(next))
      };
    }
  }
  Err(unexpected(at))
}

// ── passing over

/// From behind an opening quote to the closing one, when the text is passed over: nothing in it is
/// looked at but what a backslash takes with it.
fn passed(bytes: &[u8], mut at: usize) -> Result<Closed> {
  let mut escaped = false;
  loop {
    at = scan::text(bytes, at);
    match byte(bytes, at)? {
      b'"' => return Ok(Closed { end: at, escaped }),
      b'\\' => {
        escaped = true;
        at += 2;
      }
      _ => at += 1,
    }
  }
}

/// From a place outside a text: the place behind the bracket that closes the last of `left`, which
/// is at least one. No more than `most` of them may be open at once.
///
/// Only quotes and brackets count. A backslash takes the next byte with it, wherever it stands.
pub(crate) fn close(bytes: &[u8], mut at: usize, mut left: u32, most: u32) -> Result<usize> {
  loop {
    match byte(bytes, at)? {
      b'\\' => at += 1,
      b'"' => at = passed(bytes, at + 1)?.end,
      b'{' | b'[' => {
        if left >= most {
          return Err(Error::new(ErrorKind::TooDeep, at));
        }
        left += 1;
      }
      b'}' | b']' => {
        left -= 1;
        if left == 0 {
          return Ok(at + 1);
        }
      }
      _ => {}
    }
    at += 1;
  }
}

/// Passes over one value. Of an array or an object only the quotes, the brackets and the depth are
/// looked at. Of all others the grammar is, because that costs nothing extra, but no limit.
pub(crate) fn pass(bytes: &[u8], at: usize, depth: u32, limits: Limits) -> Result<usize> {
  match kind(bytes, at)? {
    Kind::Object | Kind::Array => {
      if depth >= limits.depth() {
        return Err(Error::new(ErrorKind::TooDeep, at));
      }
      close(bytes, at + 1, 1, limits.depth() - depth)
    }
    kind => scalar(bytes, at, kind, Limits::new()),
  }
}

/// If the text from the quote at `open` is a name that the table knows: its number, and the place
/// of its value.
fn known(bytes: &[u8], open: usize, name: Closed, names: Table<'_>) -> Option<(usize, usize)> {
  let colon = scan::blanks(bytes, name.end + 1);
  if bytes.get(colon) != Some(&b':') {
    return None;
  }
  let number = names.find(bytes.get(open + 1..name.end)?, name.escaped)?;
  Some((number, scan::blanks(bytes, colon + 1)))
}

/// A name that is looked up and not handed out, so the limit of a text does not bind it. As [`key`].
pub(crate) fn name(bytes: &[u8], at: usize, depth: u32) -> Result<(Closed, usize)> {
  byte(bytes, at)?;
  if depth == 0 {
    return Err(unexpected(at));
  }
  key(bytes, at, ANY)
}

/// From a member's value to the next name that is known and wanted: its number, and the place of its
/// value. Without a number: the place behind the object.
///
/// Everything on the way is passed over. `wanted` is asked once for each known name, in the order of
/// the text.
pub(crate) fn find(
  bytes: &[u8],
  mut at: usize,
  depth: u32,
  limits: Limits,
  names: Table<'_>,
  wanted: &mut dyn FnMut(usize) -> bool,
) -> Result<(Option<usize>, usize)> {
  // As `close`, for the object's own bracket.
  let most = limits.depth() - depth + 1;
  let mut left = 1;
  loop {
    match byte(bytes, at)? {
      b'\\' => at += 1,
      b'"' => {
        let text = passed(bytes, at + 1)?;
        if left == 1
          && let Some((number, value)) = known(bytes, at, text, names)
          && wanted(number)
        {
          return Ok((Some(number), value));
        }
        at = text.end;
      }
      b'{' | b'[' => {
        if left >= most {
          return Err(Error::new(ErrorKind::TooDeep, at));
        }
        left += 1;
      }
      b'}' | b']' => {
        left -= 1;
        if left == 0 {
          return Ok((None, scan::blanks(bytes, at + 1)));
        }
      }
      _ => {}
    }
    at += 1;
  }
}

// ── the strict walk

/// Passes over one value and checks every byte and every limit in it.
pub(crate) fn check(bytes: &[u8], at: usize, depth: u32, limits: Limits) -> Result<usize> {
  match kind(bytes, at)? {
    Kind::Object | Kind::Array => nested(bytes, at, depth, limits),
    kind => scalar(bytes, at, kind, limits),
  }
}

/// A value that is neither an array nor an object.
fn scalar(bytes: &[u8], at: usize, kind: Kind, limits: Limits) -> Result<usize> {
  match kind {
    Kind::Text => Ok(text(bytes, at, limits.text())?.end + 1),
    Kind::Number => Ok(number(bytes, at, limits.number())?.end),
    _ => literal(bytes, at),
  }
}

/// A member's name and its colon. The place of the value.
fn member(bytes: &[u8], at: usize, limits: Limits) -> Result<usize> {
  if byte(bytes, at)? != b'"' {
    return Err(unexpected(at));
  }
  let (_, value) = key(bytes, at, limits.text())?;
  Ok(value)
}

/// The brackets that are open in [`nested`]: a bit for each, set for an object.
struct Open {
  objects: [u64; Limits::MAX_DEPTH as usize / 64],
  levels: u32,
}

impl Open {
  const NONE: Self = Self {
    objects: [0; Limits::MAX_DEPTH as usize / 64],
    levels: 0,
  };

  fn push(&mut self, object: bool) {
    let bit = 1 << (self.levels % 64);
    if let Some(word) = self.objects.get_mut(self.levels as usize / 64) {
      *word = if object { *word | bit } else { *word & !bit };
    }
    self.levels += 1;
  }

  /// Whether the innermost one is an object, or `None` if none is open.
  fn innermost(&self) -> Option<bool> {
    let level = self.levels.checked_sub(1)?;
    let word = self.objects.get(level as usize / 64)?;
    Some((word >> (level % 64)) & 1 == 1)
  }
}

/// An array or an object, without recursion.
fn nested(bytes: &[u8], mut at: usize, depth: u32, limits: Limits) -> Result<usize> {
  let mut open = Open::NONE;
  loop {
    // A value stands here.
    match kind(bytes, at)? {
      kind @ (Kind::Object | Kind::Array) => {
        if depth + open.levels >= limits.depth() {
          return Err(Error::new(ErrorKind::TooDeep, at));
        }
        let object = kind == Kind::Object;
        let first = scan::blanks(bytes, at + 1);
        if bytes.get(first) == Some(&closing(object)) {
          at = first + 1;
        } else {
          open.push(object);
          at = if object {
            member(bytes, first, limits)?
          } else {
            first
          };
          continue;
        }
      }
      kind => at = scalar(bytes, at, kind, limits)?,
    }
    // A value ends here. The brackets that close behind it are values that end, too.
    loop {
      let Some(object) = open.innermost() else {
        return Ok(at);
      };
      at = scan::blanks(bytes, at);
      let found = byte(bytes, at)?;
      if found == b',' {
        at = scan::blanks(bytes, at + 1);
        if object {
          at = member(bytes, at, limits)?;
        }
        break;
      }
      if found != closing(object) {
        return Err(unexpected(at));
      }
      open.levels -= 1;
      at += 1;
    }
  }
}
