use core::fmt;

use crate::proto::{Cursor, Error, Limits};

/// One value that is known to be valid JSON, as it is written.
///
/// [`Cursor::check`] gives it for a value of its text, and [`new`](Self::new) for a text of one's
/// own. What a cursor has only passed over has no such type: it may be broken inside.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Checked<'a>(&'a str);

impl<'a> Checked<'a> {
  pub(crate) const fn proved(value: &'a str) -> Self {
    Self(value)
  }

  /// Checks `text`, which has to be one value with nothing but white space around it.
  ///
  /// ```
  /// use jsonspan::{Checked, Limits};
  ///
  /// let value = Checked::new(" [1, 2] ", Limits::new())?;
  /// assert_eq!(value.as_str(), "[1, 2]");
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  ///
  /// # Errors
  ///
  /// Those of [`Cursor::check`], and [`TrailingContent`](crate::proto::ErrorKind::TrailingContent) if more
  /// than one value stands in `text`.
  pub fn new(text: &'a str, limits: Limits) -> Result<Self, Error> {
    let mut cursor = Cursor::new(text, limits);
    let value = cursor.check()?;
    cursor.end()?;
    Ok(value)
  }

  /// The value, without the white space around it.
  #[inline]
  pub const fn as_str(&self) -> &'a str {
    self.0
  }
}

impl fmt::Display for Checked<'_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.0)
  }
}
