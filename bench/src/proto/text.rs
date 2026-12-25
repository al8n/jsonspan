use core::iter::FusedIterator;

use crate::proto::exact;

/// A text or a name that a [`Cursor`](crate::proto::Cursor) has read, as it stands between its quotes.
///
/// Its escapes have been checked. So whatever is asked of it here cannot fail.
#[derive(Clone, Copy, Debug)]
pub struct Text<'a> {
  raw: &'a str,
  offset: usize,
  escaped: bool,
}

impl<'a> Text<'a> {
  pub(crate) const fn new(raw: &'a str, offset: usize, escaped: bool) -> Self {
    Self {
      raw,
      offset,
      escaped,
    }
  }

  /// What stands between the quotes, escapes as they are written.
  #[inline]
  pub const fn raw(&self) -> &'a str {
    self.raw
  }

  /// The place of the opening quote, in bytes from the beginning of the cursor's text. An error about
  /// what the text means can point here.
  #[inline]
  pub const fn offset(&self) -> usize {
    self.offset
  }

  /// Whether something in it is written with an escape.
  #[inline]
  pub const fn is_escaped(&self) -> bool {
    self.escaped
  }

  /// The text itself, lent, if nothing in it is written with an escape.
  #[inline]
  pub const fn plain(&self) -> Option<&'a str> {
    if self.escaped { None } else { Some(self.raw) }
  }

  /// Whether it means `other`, however it is written.
  ///
  /// To find a name among many, ask [`Names::index_of`](crate::proto::Names::index_of) and not this in a
  /// row.
  ///
  /// ```
  /// use jsonspan::{Cursor, Limits};
  ///
  /// let text = Cursor::new(r#""rain\u0020gauge""#, Limits::new()).text()?;
  /// assert!(text.is("rain gauge"));
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  pub fn is(&self, other: &str) -> bool {
    if !self.escaped {
      return self.raw == other;
    }
    let mut rest = other;
    for piece in self.pieces() {
      let behind = match piece {
        Piece::Run(run) => rest.strip_prefix(run),
        Piece::Char(character) => rest.strip_prefix(character),
      };
      match behind {
        Some(behind) => rest = behind,
        None => return false,
      }
    }
    rest.is_empty()
  }

  /// What it means, piece by piece: the stretches without an escape, lent, and between them the
  /// characters that the escapes stand for.
  ///
  /// ```
  /// use jsonspan::{Cursor, Limits, Piece};
  ///
  /// let text = Cursor::new(r#""two\nlines""#, Limits::new()).text()?;
  /// let pieces: Vec<_> = text.pieces().collect();
  /// assert_eq!(pieces, [Piece::Run("two"), Piece::Char('\n'), Piece::Run("lines")]);
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  #[inline]
  pub const fn pieces(&self) -> Pieces<'a> {
    Pieces { rest: self.raw }
  }
}

/// One piece of a [`Text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece<'a> {
  /// A stretch that means what it says.
  Run(&'a str),
  /// The character that an escape stands for, or two of them that are a surrogate pair.
  Char(char),
}

/// The pieces of a [`Text`]. See [`Text::pieces`].
#[derive(Clone, Debug)]
pub struct Pieces<'a> {
  rest: &'a str,
}

impl<'a> Iterator for Pieces<'a> {
  type Item = Piece<'a>;

  fn next(&mut self) -> Option<Piece<'a>> {
    let bytes = self.rest.as_bytes();
    let (piece, behind) = if *bytes.first()? == b'\\' {
      let (character, behind) = exact::character(bytes, 0)?;
      (Piece::Char(character), behind)
    } else {
      let behind = memspan::skip_until(bytes, b'\\').unwrap_or(bytes.len());
      (Piece::Run(self.rest.get(..behind)?), behind)
    };
    self.rest = self.rest.get(behind..)?;
    Some(piece)
  }

  #[inline]
  fn size_hint(&self) -> (usize, Option<usize>) {
    (usize::from(!self.rest.is_empty()), Some(self.rest.len()))
  }
}

impl FusedIterator for Pieces<'_> {}
