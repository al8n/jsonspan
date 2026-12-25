use core::fmt;

/// What is wrong with a text, and where.
///
/// It is eight bytes long, and so is the `Result` of a `bool`.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Error {
  kind: ErrorKind,
  /// The lowest byte first. No processor lets a program address more than 2^56 bytes, so seven are
  /// enough for a place in a text.
  offset: [u8; 7],
}

impl Error {
  pub(crate) const fn new(kind: ErrorKind, offset: usize) -> Self {
    let [a, b, c, d, e, f, g, _] = (offset as u64).to_le_bytes();
    Self {
      kind,
      offset: [a, b, c, d, e, f, g],
    }
  }

  /// What is wrong.
  #[inline]
  pub const fn kind(&self) -> ErrorKind {
    self.kind
  }

  /// The place in the text, in bytes from its beginning. [`ErrorKind`] says for each kind what
  /// stands there.
  #[inline]
  pub const fn offset(&self) -> usize {
    let [a, b, c, d, e, f, g] = self.offset;
    u64::from_le_bytes([a, b, c, d, e, f, g, 0]) as usize
  }
}

impl fmt::Debug for Error {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Error")
      .field("kind", &self.kind)
      .field("offset", &self.offset())
      .finish()
  }
}

impl fmt::Display for Error {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{} at byte {}", self.kind, self.offset())
  }
}

impl core::error::Error for Error {}

/// The kinds of [`Error`].
///
/// "The value's first byte" is the opening quote where a value has quotes, a number between quotes
/// included.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
  /// The text ends where more has to follow. The offset is the text's length.
  UnexpectedEnd,
  /// The grammar does not allow this byte here.
  UnexpectedByte,
  /// Something else than white space stands behind the value. The offset is its first byte.
  TrailingContent,
  /// Not a number of RFC 8259: a leading zero, or no digit where one has to stand. The offset is the
  /// byte that breaks the grammar; between quotes that can be the closing one.
  InvalidNumber,
  /// A byte below 0x20 stands inside a text without an escape. The offset is this byte.
  ControlCharacter,
  /// Not an escape of RFC 8259. The offset is its backslash.
  InvalidEscape,
  /// An escape names one half of a surrogate pair, and the other half does not stand beside it. The
  /// offset is the backslash of the half.
  LoneSurrogate,
  /// The bytes are not UTF-8. The offset is the first byte that is part of no character.
  InvalidUtf8,
  /// More arrays and objects are open at once than [`Limits::depth`](crate::Limits::depth) allows.
  /// The offset is the bracket that goes too far.
  TooDeep,
  /// The value is of another kind than the one asked for. The offset is the value's first byte.
  WrongKind,
  /// The number has a point or a power, and an integer was asked for. The offset is the value's
  /// first byte.
  NotAnInteger,
  /// The number does not fit the type asked for. The offset is the value's first byte.
  OutOfRange,
  /// The text is longer than [`Limits::text`](crate::Limits::text) allows. The offset is its opening
  /// quote.
  TextTooLong,
  /// The number has more characters than [`Limits::number`](crate::Limits::number) allows. The
  /// offset is the value's first byte.
  NumberTooLong,
}

impl fmt::Display for ErrorKind {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(match self {
      Self::UnexpectedEnd => "the text ends where more has to follow",
      Self::UnexpectedByte => "a byte that the grammar does not allow here",
      Self::TrailingContent => "more than white space behind the value",
      Self::InvalidNumber => "not a number of RFC 8259",
      Self::ControlCharacter => "a control character without an escape",
      Self::InvalidEscape => "not an escape of RFC 8259",
      Self::LoneSurrogate => "half of a surrogate pair",
      Self::InvalidUtf8 => "not UTF-8",
      Self::TooDeep => "more arrays and objects open at once than allowed",
      Self::WrongKind => "a value of another kind than the one asked for",
      Self::NotAnInteger => "a number that is not written as an integer",
      Self::OutOfRange => "a number that does not fit its type",
      Self::TextTooLong => "a text longer than allowed",
      Self::NumberTooLong => "a number with more characters than allowed",
    })
  }
}

#[cfg(test)]
mod tests;
