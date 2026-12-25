/// Any length: what [`Limits::text`] and [`Limits::number`] are unless said otherwise.
pub(crate) const ANY: u32 = u32::MAX;

/// How deep a text may nest, and how long its texts and its numbers may be.
///
/// - **The depth** binds every bracket of the text, read or passed over. It is 64 unless said
///   otherwise.
/// - **The length of a text** counts the bytes between the quotes, as they are written.
/// - **The length of a number** counts its characters, without the quotes if it has some.
///
/// The two lengths bind what a [`Cursor`](crate::proto::Cursor) hands out and everything that
/// [`Cursor::check`](crate::proto::Cursor::check) looks at, but nothing that is passed over. `u32::MAX`,
/// which they are unless said otherwise, is any length.
///
/// A length is looked at when the text or the number is whole, so what breaks the grammar is
/// reported as that.
///
/// How many elements an array may have is not among them. The loop that reads the elements counts
/// them, and its error can name the field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
  depth: u32,
  text: u32,
  number: u32,
}

impl Limits {
  /// The most that [`with_depth`](Self::with_depth) takes: 1,024. The strict walk keeps one bit for
  /// each level, and these are 128 bytes of the stack.
  pub const MAX_DEPTH: u32 = 1024;

  /// Depth 64, and texts and numbers of any length.
  #[inline]
  pub const fn new() -> Self {
    Self {
      depth: 64,
      text: ANY,
      number: ANY,
    }
  }

  /// At most `levels` arrays and objects may be open at once, and never more than
  /// [`MAX_DEPTH`](Self::MAX_DEPTH): a larger number stops there.
  #[inline]
  #[must_use]
  pub const fn with_depth(self, levels: u32) -> Self {
    Self {
      depth: if levels < Self::MAX_DEPTH {
        levels
      } else {
        Self::MAX_DEPTH
      },
      ..self
    }
  }

  /// A text may have at most `bytes` between its quotes.
  #[inline]
  #[must_use]
  pub const fn with_text(self, bytes: u32) -> Self {
    Self {
      text: bytes,
      ..self
    }
  }

  /// A number may have at most `characters`.
  #[inline]
  #[must_use]
  pub const fn with_number(self, characters: u32) -> Self {
    Self {
      number: characters,
      ..self
    }
  }

  /// How many arrays and objects may be open at once.
  #[inline]
  pub const fn depth(&self) -> u32 {
    self.depth
  }

  /// How many bytes a text may have between its quotes.
  #[inline]
  pub const fn text(&self) -> u32 {
    self.text
  }

  /// How many characters a number may have.
  #[inline]
  pub const fn number(&self) -> u32 {
    self.number
  }
}

impl Default for Limits {
  #[inline]
  fn default() -> Self {
    Self::new()
  }
}
