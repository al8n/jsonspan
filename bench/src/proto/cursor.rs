use core::fmt;

use memspan::Tier;

use crate::proto::{
  Checked, Digits, Error, ErrorKind, Int, Limits, Names, Text, Unsigned, Word,
  exact::{self, Closed, Number},
  inline,
  limits::ANY,
  masks::{
    self, Direct, DirectKnown, DirectTier, Mode, Plain, PlainTier, StoredPlace, StoredQuotes, Words,
  },
  scan,
};

/// The kinds of a JSON value. RFC 8259 has these six and no more.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
  /// `{…}`
  Object,
  /// `[…]`
  Array,
  /// `"…"`
  Text,
  /// A number, which stands without quotes.
  Number,
  /// `true` or `false`
  Bool,
  /// `null`
  Null,
}

/// Prototype cursor parameterized by block-mask strategy `M` (`D`, `D-known`, `P`, `S-place`,
/// `S-quotes`).
#[derive(Clone)]
pub struct Cursor<'a, M = Direct> {
  text: &'a str,
  at: usize,
  depth: u32,
  limits: Limits,
  mode: M,
}

impl<'a> Cursor<'a, Direct> {
  /// Design `D`: keeps the last 64-byte block of masks in the cursor (`Tier::current()`).
  #[inline]
  pub fn new(text: &'a str, limits: Limits) -> Self {
    Self::with_mode(text, limits, Direct::new())
  }

  /// Checks UTF-8 once via `memspan::ascii_str` / `core::str::from_utf8` and constructs `D`.
  pub fn from_utf8(text: &'a [u8], limits: Limits) -> Result<Self, Error> {
    let text = match memspan::ascii_str(text) {
      Some(text) => text,
      None => str::from_utf8(text)
        .map_err(|error| Error::new(ErrorKind::InvalidUtf8, error.valid_up_to()))?,
    };
    Ok(Self::new(text, limits))
  }
}

impl<'a> Cursor<'a, DirectKnown> {
  /// Design `D, known CPU`: `Tier::baseline()`, zero runtime dispatch.
  #[inline]
  pub fn new_known(text: &'a str, limits: Limits) -> Self {
    Self::with_mode(text, limits, DirectKnown::new())
  }
}

impl<'a> Cursor<'a, DirectTier> {
  /// Design `D` pinned to an explicit `Tier`.
  #[inline]
  pub fn new_direct_tier(text: &'a str, limits: Limits, tier: Tier) -> Self {
    Self::with_mode(text, limits, DirectTier::new(tier))
  }
}

impl<'a> Cursor<'a, Plain> {
  /// Design `P`: `D` without kept words (5-word cursor).
  #[inline]
  pub fn new_plain(text: &'a str, limits: Limits) -> Self {
    Self::with_mode(text, limits, Plain)
  }
}

impl<'a> Cursor<'a, PlainTier> {
  /// Design `P` pinned to an explicit `Tier`.
  #[inline]
  pub fn new_plain_tier(text: &'a str, limits: Limits, tier: Tier) -> Self {
    Self::with_mode(text, limits, PlainTier(tier))
  }
}

impl<'a, 'b> Cursor<'a, StoredPlace<'b>> {
  /// Design `S` (form 1): whole-text stored index, end of text by place in `ends`.
  #[inline]
  pub fn with_stored_place(text: &'a str, blocks: &'b [Words], limits: Limits, tier: Tier) -> Self {
    Self::with_mode(text, limits, StoredPlace::new(blocks, tier))
  }
}

impl<'a, 'b> Cursor<'a, StoredQuotes<'b>> {
  /// Design `S` (form 2): whole-text stored index, quotes consumed sequentially in order.
  #[inline]
  pub fn with_stored_quotes(
    text: &'a str,
    blocks: &'b [Words],
    limits: Limits,
    tier: Tier,
  ) -> Self {
    Self::with_mode(text, limits, StoredQuotes::new(blocks, tier))
  }
}

impl<'a, M: Mode> Cursor<'a, M> {
  #[inline]
  fn with_mode(text: &'a str, limits: Limits, mode: M) -> Self {
    Self {
      text,
      at: scan::blanks(text.as_bytes(), 0),
      depth: 0,
      limits,
      mode,
    }
  }

  #[inline(always)]
  const fn bytes(&self) -> &'a [u8] {
    self.text.as_bytes()
  }

  #[inline]
  fn between(&self, from: usize, to: usize) -> &'a str {
    self.text.get(from..to).unwrap_or_default()
  }

  #[inline(always)]
  fn settle(&mut self, at: usize) {
    self.at = match inline::near(self.bytes(), at) {
      Some((_, at)) => at,
      None => scan::blanks(self.bytes(), at),
    };
  }

  // ── where it stands

  #[inline]
  pub const fn at(&self) -> usize {
    self.at
  }

  #[inline]
  pub const fn depth(&self) -> u32 {
    self.depth
  }

  #[inline]
  pub fn kind(&self) -> Result<Kind, Error> {
    exact::kind(self.bytes(), self.at)
  }

  #[inline]
  pub fn end(&self) -> Result<(), Error> {
    if self.at < self.text.len() {
      Err(Error::new(ErrorKind::TrailingContent, self.at))
    } else {
      Ok(())
    }
  }

  // ── objects and arrays

  #[inline]
  pub fn enter_object(&mut self) -> Result<bool, Error> {
    self.enter(true)
  }

  #[inline]
  pub fn next_member(&mut self) -> Result<bool, Error> {
    self.next(true)
  }

  #[inline]
  pub fn enter_array(&mut self) -> Result<bool, Error> {
    self.enter(false)
  }

  #[inline]
  pub fn next_element(&mut self) -> Result<bool, Error> {
    self.next(false)
  }

  #[inline(always)]
  fn enter(&mut self, object: bool) -> Result<bool, Error> {
    if self.depth < self.limits.depth()
      && let Some((inside, at)) = inline::enter(self.bytes(), self.at, object)
    {
      if inside {
        self.at = at;
        self.depth += 1;
      } else {
        self.settle(at);
      }
      return Ok(inside);
    }
    let (inside, at) = exact::enter(self.bytes(), self.at, object, self.depth, self.limits)?;
    self.at = at;
    self.depth += u32::from(inside);
    Ok(inside)
  }

  #[inline(always)]
  fn next(&mut self, object: bool) -> Result<bool, Error> {
    if self.depth > 0
      && let Some((more, at)) = inline::next(self.bytes(), self.at, object)
    {
      if more {
        self.at = at;
      } else {
        self.settle(at);
        self.depth -= 1;
      }
      return Ok(more);
    }
    let (more, at) = exact::next(self.bytes(), self.at, object, self.depth)?;
    self.at = at;
    self.depth -= u32::from(!more);
    Ok(more)
  }

  // ── names and texts

  /// Slow path for a string starting at `self.at`, enforcing `limit`.
  ///
  /// For `S` (stored blocks) or `D` with a kept block covering `at + 1`, uses `string_by_masks`.
  /// For `D` and `P` otherwise, scans up to 64 bytes with the exact scanner and switches to
  /// `string_by_masks` only for texts longer than 64 bytes.
  fn text_slow(&mut self, limit: u32) -> Result<Closed, Error> {
    let bytes = self.bytes();
    let at = self.at;
    exact::want(bytes, at, Kind::Text)?;
    let start = at + 1;
    let closed = if self.mode.stored_blocks().is_some() || self.mode.try_avail(start).is_some() {
      masks::string_by_masks(&mut self.mode, bytes, start)?
    } else if let Some(stop) = scan::text_within_64(bytes, start) {
      match exact::byte(bytes, stop)? {
        b'"' => Closed::plain(stop),
        b'\\' => {
          let after = exact::escape(bytes, stop)?;
          let rest = exact::string(bytes, after)?;
          Closed {
            end: rest.end,
            escaped: true,
          }
        }
        _ => return Err(Error::new(ErrorKind::ControlCharacter, stop)),
      }
    } else {
      // First 64 bytes after `"` had no quote, backslash, or control byte.
      masks::string_by_masks(&mut self.mode, bytes, start + 64)?
    };
    exact::keep(closed.end - start, limit, ErrorKind::TextTooLong, at)?;
    Ok(closed)
  }

  fn key_slow(&mut self, limit: u32) -> Result<(Closed, usize), Error> {
    let name = self.text_slow(limit)?;
    let bytes = self.bytes();
    let colon = scan::blanks(bytes, name.end + 1);
    let value = scan::blanks(bytes, exact::expect(bytes, colon, b':')?);
    Ok((name, value))
  }

  #[inline]
  pub fn key_is(&mut self, name: &Word) -> bool {
    self.passes(name.as_key())
  }

  #[inline]
  pub fn key(&mut self) -> Result<Text<'a>, Error> {
    let bytes = self.bytes();
    let limit = self.limits.text();
    if let Some((end, commit)) = self.mode.peek_text(bytes, self.at, limit)
      && bytes.get(end + 1) == Some(&b':')
      && let Some((_, value)) = inline::near(bytes, end + 2)
    {
      let name = self.lend(Closed::plain(end));
      self.mode.commit_text(commit);
      self.at = value;
      return Ok(name);
    }
    let (name, value) = self.key_slow(limit)?;
    let name = self.lend(name);
    self.at = value;
    Ok(name)
  }

  #[inline]
  pub fn text_is(&mut self, word: &Word) -> bool {
    self.passes(word.as_text())
  }

  #[inline]
  pub fn text(&mut self) -> Result<Text<'a>, Error> {
    let bytes = self.bytes();
    let limit = self.limits.text();
    if let Some((end, commit)) = self.mode.peek_text(bytes, self.at, limit) {
      let text = self.lend(Closed::plain(end));
      self.mode.commit_text(commit);
      self.settle(end + 1);
      return Ok(text);
    }
    let closed = self.text_slow(limit)?;
    let text = self.lend(closed);
    self.settle(closed.end + 1);
    Ok(text)
  }

  #[inline(always)]
  fn passes(&mut self, spelled: &[u8]) -> bool {
    match inline::word(self.bytes(), self.at, spelled) {
      Some(behind) => {
        self.settle(behind);
        true
      }
      None => false,
    }
  }

  #[inline]
  fn lend(&self, text: Closed) -> Text<'a> {
    Text::new(self.between(self.at + 1, text.end), self.at, text.escaped)
  }

  // ── literals

  #[inline]
  pub fn bool(&mut self) -> Result<bool, Error> {
    for (value, word) in [(true, "true"), (false, "false")] {
      if let Some(behind) = inline::word(self.bytes(), self.at, word.as_bytes()) {
        self.settle(behind);
        return Ok(value);
      }
    }
    if self.kind()? != Kind::Bool {
      return Err(Error::new(ErrorKind::WrongKind, self.at));
    }
    let value = self.bytes().get(self.at) == Some(&b't');
    self.settle(exact::literal(self.bytes(), self.at)?);
    Ok(value)
  }

  #[inline]
  pub fn null(&mut self) -> Result<bool, Error> {
    if let Some(behind) = inline::word(self.bytes(), self.at, b"null") {
      self.settle(behind);
      return Ok(true);
    }
    if self.kind()? != Kind::Null {
      return Ok(false);
    }
    self.settle(exact::literal(self.bytes(), self.at)?);
    Ok(true)
  }

  // ── numbers

  pub fn number(&mut self) -> Result<&'a str, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    self.settle(number.end);
    Ok(self.between(number.start, number.end))
  }

  pub fn int<T: Int>(&mut self) -> Result<T, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    let int = self.to_int(number)?;
    self.settle(number.end);
    Ok(int)
  }

  pub fn digits<T: Unsigned>(&mut self) -> Result<Digits<T>, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    let digits = self.to_digits(number)?;
    self.settle(number.end);
    Ok(digits)
  }

  pub fn quoted_number(&mut self) -> Result<&'a str, Error> {
    let number = exact::quoted(self.bytes(), self.at, self.limits.number())?;
    self.settle(number.end + 1);
    Ok(self.between(number.start, number.end))
  }

  pub fn quoted_int<T: Int>(&mut self) -> Result<T, Error> {
    let number = exact::quoted(self.bytes(), self.at, self.limits.number())?;
    let int = self.to_int(number)?;
    self.settle(number.end + 1);
    Ok(int)
  }

  pub fn quoted_digits<T: Unsigned>(&mut self) -> Result<Digits<T>, Error> {
    let number = exact::quoted(self.bytes(), self.at, self.limits.number())?;
    let digits = self.to_digits(number)?;
    self.settle(number.end + 1);
    Ok(digits)
  }

  fn to_int<T: Int>(&self, number: Number) -> Result<T, Error> {
    if !number.is_integer() {
      return Err(Error::new(ErrorKind::NotAnInteger, self.at));
    }
    let int = number.to_int(self.bytes());
    int.ok_or(Error::new(ErrorKind::OutOfRange, self.at))
  }

  fn to_digits<T: Unsigned>(&self, number: Number) -> Result<Digits<T>, Error> {
    let digits = number.to_digits(self.bytes());
    digits.ok_or(Error::new(ErrorKind::OutOfRange, self.at))
  }

  // ── passing over

  #[inline]
  pub fn pass(&mut self) -> Result<(), Error> {
    let bytes = self.bytes();
    if let Some((end, commit)) = self.mode.peek_text(bytes, self.at, ANY) {
      self.mode.commit_text(commit);
      self.settle(end + 1);
      return Ok(());
    }
    if self.depth < self.limits.depth()
      && let Some(behind) = inline::empty(bytes, self.at)
    {
      self.settle(behind);
      return Ok(());
    }
    let behind = match exact::kind(bytes, self.at)? {
      Kind::Object | Kind::Array => {
        if self.depth >= self.limits.depth() {
          return Err(Error::new(ErrorKind::TooDeep, self.at));
        }
        masks::close_by_masks(
          &mut self.mode,
          bytes,
          self.at + 1,
          1,
          self.limits.depth() - self.depth,
        )?
      }
      Kind::Text => self.text_slow(ANY)?.end + 1,
      kind => exact::scalar(bytes, self.at, kind, Limits::new())?,
    };
    self.settle(behind);
    Ok(())
  }

  pub fn check(&mut self) -> Result<Checked<'a>, Error> {
    let end = exact::check(self.bytes(), self.at, self.depth, self.limits)?;
    let value = Checked::proved(self.between(self.at, end));
    self.settle(end);
    Ok(value)
  }

  #[inline]
  pub fn find<const N: usize>(
    &mut self,
    names: &Names<N>,
    mut wanted: impl FnMut(usize) -> bool,
  ) -> Result<Option<usize>, Error> {
    let bytes = self.bytes();
    let (name, value, commit) = if self.depth > 0
      && let Some((end, commit)) = self.mode.peek_text(bytes, self.at, ANY)
      && bytes.get(end + 1) == Some(&b':')
      && let Some((_, value)) = inline::near(bytes, end + 2)
    {
      (Closed::plain(end), value, Some(commit))
    } else {
      let (name, value) = exact::name(bytes, self.at, self.depth)?;
      (name, value, None)
    };
    let here = names.index_of(&self.lend(name));
    let (number, at) = match here {
      Some(number) if wanted(number) => (here, value),
      _ => {
        let most = self.limits.depth() - self.depth + 1;
        masks::find_by_masks(
          &mut self.mode,
          bytes,
          value,
          most,
          names.table(),
          &mut wanted,
        )?
      }
    };
    if let Some(commit) = commit {
      self.mode.commit_text(commit);
    }
    self.at = at;
    self.depth -= u32::from(number.is_none());
    Ok(number)
  }

  #[inline]
  pub fn leave(&mut self) -> Result<(), Error> {
    if self.depth > 0 {
      let bytes = self.bytes();
      let behind = match inline::close(bytes, self.at) {
        Some(behind) => behind,
        None => {
          let most = self.limits.depth() - self.depth + 1;
          masks::close_by_masks(&mut self.mode, bytes, self.at, 1, most)?
        }
      };
      self.settle(behind);
      self.depth -= 1;
    }
    Ok(())
  }

  #[inline]
  pub fn finish(&mut self) -> Result<(), Error> {
    let bytes = self.bytes();
    let (mut at, mut left) = (self.at, self.depth);
    while left > 0
      && let Some(behind) = inline::close(bytes, at)
    {
      at = behind;
      left -= 1;
    }
    if left > 0 {
      at = masks::close_by_masks(&mut self.mode, bytes, at, left, self.limits.depth())?;
    }
    self.settle(at);
    self.depth = 0;
    Ok(())
  }
}

impl<M> fmt::Debug for Cursor<'_, M> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Cursor")
      .field("at", &self.at)
      .field("depth", &self.depth)
      .finish_non_exhaustive()
  }
}
