use core::iter::FusedIterator;

use crate::scan;

/// `text` as it stands between the quotes of a JSON text, piece by piece.
///
/// The pieces are stretches of `text`, lent, and between them the escapes: `\"`, `\\`, `\b`, `\f`,
/// `\n`, `\r` and `\t`, and `\u001f` in small letters for the other control characters. Nothing else
/// is escaped. The quotes are not among the pieces.
///
/// ```
/// let pieces: Vec<_> = jsonspan::escaped("say \"rain\"\n").collect();
/// assert_eq!(pieces, ["say ", "\\\"", "rain", "\\\"", "\\n"]);
/// ```
///
/// All pieces together have at most six times as many bytes as `text`.
#[inline]
pub const fn escaped(text: &str) -> Escaped<'_> {
  Escaped { rest: text }
}

/// The pieces of an escaped text. See [`escaped`].
#[derive(Clone, Debug)]
pub struct Escaped<'a> {
  rest: &'a str,
}

/// The escape of each control character, by its number.
const CONTROL: [&str; 32] = [
  "\\u0000", "\\u0001", "\\u0002", "\\u0003", "\\u0004", "\\u0005", "\\u0006", "\\u0007", "\\b",
  "\\t", "\\n", "\\u000b", "\\f", "\\r", "\\u000e", "\\u000f", "\\u0010", "\\u0011", "\\u0012",
  "\\u0013", "\\u0014", "\\u0015", "\\u0016", "\\u0017", "\\u0018", "\\u0019", "\\u001a",
  "\\u001b", "\\u001c", "\\u001d", "\\u001e", "\\u001f",
];

impl<'a> Iterator for Escaped<'a> {
  type Item = &'a str;

  fn next(&mut self) -> Option<&'a str> {
    let bytes = self.rest.as_bytes();
    let escape = match *bytes.first()? {
      b'"' => Some("\\\""),
      b'\\' => Some("\\\\"),
      first => CONTROL.get(usize::from(first)).copied(),
    };
    let (piece, behind) = match escape {
      Some(escape) => (escape, 1),
      None => {
        let stop = scan::text(bytes, 0);
        (self.rest.get(..stop)?, stop)
      }
    };
    self.rest = self.rest.get(behind..)?;
    Some(piece)
  }

  #[inline]
  fn size_hint(&self) -> (usize, Option<usize>) {
    (usize::from(!self.rest.is_empty()), Some(self.rest.len()))
  }
}

impl FusedIterator for Escaped<'_> {}

#[cfg(test)]
mod tests;
