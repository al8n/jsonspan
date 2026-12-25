use core::fmt;

use crate::{
  Checked, Digits, Error, ErrorKind, Int, Limits, Names, Text, Unsigned, Word,
  exact::{self, Closed, Number},
  inline,
  limits::ANY,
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

/// A place in a text of JSON.
///
/// It always stands on the first byte of a token, or at the end of the text: when it moves, it also
/// passes the white space behind.
///
/// **An operation that fails has not moved it.** So its caller can look at the place, or read it as
/// something else.
///
/// Everything that it lends borrows from the text and not from the cursor. A clone is a bookmark: it
/// goes on from the same place later, without a second look at anything.
///
/// # Reading
///
/// What a loop asks at each step comes back as a `bool`: whether another member or element follows.
///
/// ```
/// use jsonspan::{Cursor, Limits, Names};
///
/// static NAMES: Names<2> = Names::new(["sensor", "rain"]).unwrap();
///
/// let mut cursor = Cursor::new(r#"{"sensor": "north", "rain": [0.5, 12]}"#, Limits::new());
/// let (mut sensor, mut rain) = (None, Vec::new());
///
/// let mut member = cursor.enter_object()?;
/// while member {
///   let name = cursor.key()?;
///   match NAMES.index_of(&name) {
///     Some(0) => sensor = Some(cursor.text()?),
///     Some(_) => {
///       let mut element = cursor.enter_array()?;
///       while element {
///         rain.push(cursor.number()?);
///         element = cursor.next_element()?;
///       }
///     }
///     None => cursor.pass()?,
///   }
///   member = cursor.next_member()?;
/// }
/// cursor.end()?;
///
/// assert!(sensor.is_some_and(|sensor| sensor.is("north")));
/// assert_eq!(rain, ["0.5", "12"]);
/// # Ok::<(), jsonspan::Error>(())
/// ```
///
/// # Rules for a reader
///
/// - **Every row of [`key_is`](Self::key_is) or [`text_is`](Self::text_is) ends in
///   [`key`](Self::key) or [`text`](Self::text) and one look-up in [`Names`].** A `false` is about
///   the spelling, and the same name can be spelled in another way.
/// - **Names that come twice** are its own to judge. [`key`](Self::key) and [`find`](Self::find)
///   report every name that they stop at.
/// - **It counts the elements of an array itself,** if there may only be so many.
/// - **It must not begin an object again** after a guess has failed. Objects inside each other would
///   be read twice at each level, and at the usual limit of depth a sender can make that 2^64 times.
/// - **[`pass`](Self::pass) proves less than [`check`](Self::check),** and
///   [`finish`](Self::finish) does not say that the text was valid. Who cannot take a value back
///   passes over the whole text on a clone before the first value goes out.
///
/// # Several values in one text
///
/// When nothing is open any more, the cursor stands on the first byte of what follows. A reader of
/// several values goes on while [`at`](Self::at) is less than the length of the text; a reader of one
/// asks [`end`](Self::end).
///
/// # Wrong use
///
/// The cursor counts what is open, but it does not know whether that is an object or an array: its
/// caller does. To ask for an element inside an object gives an error or the wrong answer, but never
/// a panic.
#[derive(Clone)]
pub struct Cursor<'a> {
  text: &'a str,
  at: usize,
  depth: u32,
  limits: Limits,
}

impl<'a> Cursor<'a> {
  /// At the first token of `text`.
  #[inline]
  pub fn new(text: &'a str, limits: Limits) -> Self {
    Self {
      text,
      at: scan::blanks(text.as_bytes(), 0),
      depth: 0,
      limits,
    }
  }

  /// At the first token of `text`, which is checked for UTF-8 here, once and as a whole.
  ///
  /// # Errors
  ///
  /// [`InvalidUtf8`](ErrorKind::InvalidUtf8).
  pub fn from_utf8(text: &'a [u8], limits: Limits) -> Result<Self, Error> {
    let text = match memspan::ascii_str(text) {
      Some(text) => text,
      None => str::from_utf8(text)
        .map_err(|error| Error::new(ErrorKind::InvalidUtf8, error.valid_up_to()))?,
    };
    Ok(Self::new(text, limits))
  }

  #[inline(always)]
  const fn bytes(&self) -> &'a [u8] {
    self.text.as_bytes()
  }

  /// The text between two places. Both stand beside a byte of ASCII, so no character is cut.
  #[inline]
  fn between(&self, from: usize, to: usize) -> &'a str {
    self.text.get(from..to).unwrap_or_default()
  }

  /// Moves to the first token at or behind `at`.
  #[inline(always)]
  fn settle(&mut self, at: usize) {
    self.at = match inline::near(self.bytes(), at) {
      Some((_, at)) => at,
      None => scan::blanks(self.bytes(), at),
    };
  }

  // ── where it stands

  /// How many bytes of the text have been passed. The white space behind the last token is among
  /// them.
  #[inline]
  pub const fn at(&self) -> usize {
    self.at
  }

  /// How many arrays and objects are open.
  #[inline]
  pub const fn depth(&self) -> u32 {
    self.depth
  }

  /// The kind of the value that stands here, by its first byte.
  ///
  /// # Errors
  ///
  /// [`UnexpectedByte`](ErrorKind::UnexpectedByte) at a byte that begins no value, and
  /// [`UnexpectedEnd`](ErrorKind::UnexpectedEnd).
  #[inline]
  pub fn kind(&self) -> Result<Kind, Error> {
    exact::kind(self.bytes(), self.at)
  }

  /// Nothing is left of the text.
  ///
  /// # Errors
  ///
  /// [`TrailingContent`](ErrorKind::TrailingContent).
  #[inline]
  pub fn end(&self) -> Result<(), Error> {
    if self.at < self.text.len() {
      Err(Error::new(ErrorKind::TrailingContent, self.at))
    } else {
      Ok(())
    }
  }

  // ── objects and arrays

  /// Passes a `{`. `true`: it stands at the first member's name. `false`: the object is empty, and
  /// it is left again.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), [`WrongKind`](ErrorKind::WrongKind),
  /// [`TooDeep`](ErrorKind::TooDeep) at the bracket, and behind it
  /// [`UnexpectedByte`](ErrorKind::UnexpectedByte) at what is neither a name nor a `}`.
  #[inline]
  pub fn enter_object(&mut self) -> Result<bool, Error> {
    self.enter(true)
  }

  /// Behind a member's value: passes a `,` or a `}`. `true`: it stands at the next member's name.
  /// `false`: there is none, and the object is left.
  ///
  /// # Errors
  ///
  /// [`UnexpectedByte`](ErrorKind::UnexpectedByte) at anything else, which with nothing open is
  /// every byte, and at what follows the `,` if it is no name.
  /// [`UnexpectedEnd`](ErrorKind::UnexpectedEnd) if the text ends here or behind the `,`.
  #[inline]
  pub fn next_member(&mut self) -> Result<bool, Error> {
    self.next(true)
  }

  /// Passes a `[`. `true`: the first element has to stand here, and the next operation says whether
  /// it does. `false`: the array is empty, and it is left again.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), [`WrongKind`](ErrorKind::WrongKind) and
  /// [`TooDeep`](ErrorKind::TooDeep) at the bracket.
  #[inline]
  pub fn enter_array(&mut self) -> Result<bool, Error> {
    self.enter(false)
  }

  /// Behind an element: passes a `,` or a `]`. `true`: the next element has to stand here. `false`:
  /// there is none, and the array is left.
  ///
  /// # Errors
  ///
  /// [`UnexpectedByte`](ErrorKind::UnexpectedByte) at anything else, which with nothing open is
  /// every byte, and at a closing bracket behind the `,`.
  /// [`UnexpectedEnd`](ErrorKind::UnexpectedEnd) if the text ends here or behind the `,`.
  #[inline]
  pub fn next_element(&mut self) -> Result<bool, Error> {
    self.next(false)
  }

  // Every operation asks its inline half first. If that is not sure, the exact half answers for the
  // same token. It gets the text, the place and the limits by value and never the cursor, so that the
  // cursor can stay in registers.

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

  // ── names

  /// Passes `name` and its colon, if exactly `"name":` stands here. If not, nothing moves.
  ///
  /// **`false` does not say that it is another name.** It may be this one, with a blank in front of
  /// the colon or with an escape in it. [`key`](Self::key) and [`Names::index_of`] find that out.
  ///
  /// This is a guess for a reader that knows in which order the names usually come.
  #[inline]
  pub fn key_is(&mut self, name: &Word) -> bool {
    self.passes(name.as_key())
  }

  /// Passes a name and its colon.
  ///
  /// # Errors
  ///
  /// Those of [`text`](Self::text), and [`UnexpectedByte`](ErrorKind::UnexpectedByte) where the colon
  /// should stand.
  #[inline]
  pub fn key(&mut self) -> Result<Text<'a>, Error> {
    let limit = self.limits.text();
    let (name, value) = match inline::key(self.bytes(), self.at, limit) {
      Some((end, value)) => (Closed::plain(end), value),
      None => exact::key(self.bytes(), self.at, limit)?,
    };
    let name = self.lend(name);
    self.at = value;
    Ok(name)
  }

  // ── texts

  /// Passes `word`, if exactly `"word"` stands here. If not, nothing moves, and as with
  /// [`key_is`](Self::key_is) the text may still mean `word`.
  #[inline]
  pub fn text_is(&mut self, word: &Word) -> bool {
    self.passes(word.as_text())
  }

  /// Passes a text.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), [`WrongKind`](ErrorKind::WrongKind),
  /// [`ControlCharacter`](ErrorKind::ControlCharacter),
  /// [`InvalidEscape`](ErrorKind::InvalidEscape), [`LoneSurrogate`](ErrorKind::LoneSurrogate),
  /// [`UnexpectedEnd`](ErrorKind::UnexpectedEnd), and
  /// [`TextTooLong`](ErrorKind::TextTooLong) once the closing quote is found.
  #[inline]
  pub fn text(&mut self) -> Result<Text<'a>, Error> {
    let limit = self.limits.text();
    let closed = match inline::text(self.bytes(), self.at, limit) {
      Some(end) => Closed::plain(end),
      None => exact::text(self.bytes(), self.at, limit)?,
    };
    let text = self.lend(closed);
    self.settle(closed.end + 1);
    Ok(text)
  }

  // The word is nearly always a constant. Inline, the compiler sees its length and its bytes, and
  // the compare is one or two loads.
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

  /// The text whose opening quote stands here.
  #[inline]
  fn lend(&self, text: Closed) -> Text<'a> {
    Text::new(self.between(self.at + 1, text.end), self.at, text.escaped)
  }

  // ── literals

  /// Passes `true` or `false`.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), [`WrongKind`](ErrorKind::WrongKind), and
  /// [`UnexpectedByte`](ErrorKind::UnexpectedByte) at the first wrong letter.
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

  /// Passes a `null`. `false`: another value stands here, and nothing has moved.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), and [`UnexpectedByte`](ErrorKind::UnexpectedByte) at the first
  /// wrong letter of a word that begins like `null`.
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

  /// Passes a number and gives it as it is written. This is the way for numbers that no type holds.
  ///
  /// # Errors
  ///
  /// Those of [`kind`](Self::kind), [`WrongKind`](ErrorKind::WrongKind),
  /// [`InvalidNumber`](ErrorKind::InvalidNumber), and
  /// [`NumberTooLong`](ErrorKind::NumberTooLong) once its end is found.
  pub fn number(&mut self) -> Result<&'a str, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    self.settle(number.end);
    Ok(self.between(number.start, number.end))
  }

  /// Passes a number that is written as an integer.
  ///
  /// ```
  /// use jsonspan::{Cursor, ErrorKind, Limits};
  ///
  /// let mut cursor = Cursor::new("300", Limits::new());
  /// // An error moves nothing, so another type can be tried.
  /// assert_eq!(cursor.int::<u8>().unwrap_err().kind(), ErrorKind::OutOfRange);
  /// assert_eq!(cursor.int::<u16>()?, 300);
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  ///
  /// # Errors
  ///
  /// Those of [`number`](Self::number); [`NotAnInteger`](ErrorKind::NotAnInteger) if it has a point
  /// or a power, even if its value is whole; and [`OutOfRange`](ErrorKind::OutOfRange) if `T` does
  /// not have it, which for an unsigned type is so for `-0`, too.
  pub fn int<T: Int>(&mut self) -> Result<T, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    let int = self.to_int(number)?;
    self.settle(number.end);
    Ok(int)
  }

  /// Passes a number and gives its digits and its scale. Nothing is rounded.
  ///
  /// # Errors
  ///
  /// Those of [`number`](Self::number), and [`OutOfRange`](ErrorKind::OutOfRange) if `T` does not
  /// have the digits or `i32` does not have the scale.
  pub fn digits<T: Unsigned>(&mut self) -> Result<Digits<T>, Error> {
    let number = exact::number(self.bytes(), self.at, self.limits.number())?;
    let digits = self.to_digits(number)?;
    self.settle(number.end);
    Ok(digits)
  }

  /// Passes a number between quotes and gives it as it is written, without the quotes.
  ///
  /// # Errors
  ///
  /// Those of [`number`](Self::number). What stands between the quotes and is no number of RFC 8259
  /// is an [`InvalidNumber`](ErrorKind::InvalidNumber) at the byte that breaks it: the closing quote
  /// of `""`, the blank of `" 1"`, the backslash of an escape.
  pub fn quoted_number(&mut self) -> Result<&'a str, Error> {
    let number = exact::quoted(self.bytes(), self.at, self.limits.number())?;
    self.settle(number.end + 1);
    Ok(self.between(number.start, number.end))
  }

  /// As [`int`](Self::int), for a number between quotes.
  ///
  /// # Errors
  ///
  /// Those of [`quoted_number`](Self::quoted_number) and of [`int`](Self::int).
  pub fn quoted_int<T: Int>(&mut self) -> Result<T, Error> {
    let number = exact::quoted(self.bytes(), self.at, self.limits.number())?;
    let int = self.to_int(number)?;
    self.settle(number.end + 1);
    Ok(int)
  }

  /// As [`digits`](Self::digits), for a number between quotes.
  ///
  /// ```
  /// use jsonspan::{Cursor, Digits, Limits};
  ///
  /// let mean = Cursor::new(r#""14.3161""#, Limits::new()).quoted_digits::<u64>()?;
  /// assert_eq!(mean, Digits::new(false, 143161, 4));
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  ///
  /// # Errors
  ///
  /// Those of [`quoted_number`](Self::quoted_number) and of [`digits`](Self::digits).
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

  /// Passes over one value.
  ///
  /// Of an array or an object it looks at the quotes, the brackets and the depth, and at nothing
  /// else. **So it accepts faults in there:** a missing comma, an `[` that a `}` closes, a number
  /// that is none. A backslash takes the next byte with it wherever it stands, so `[\"]` is
  /// accepted, too, and no text begins in it. It proves that every text that does begin in the
  /// value is closed and that as many brackets close as open, and if the value is valid, it ends
  /// where [`check`](Self::check) ends. A value of another kind is read and checked, but for its
  /// limit.
  ///
  /// Who wants the place asks [`at`](Self::at) before and after.
  ///
  /// # Errors
  ///
  /// In an array or an object only [`TooDeep`](ErrorKind::TooDeep), at the bracket that goes too far,
  /// and [`UnexpectedEnd`](ErrorKind::UnexpectedEnd). Of other values those of their own operation.
  #[inline]
  pub fn pass(&mut self) -> Result<(), Error> {
    let bytes = self.bytes();
    let behind = if let Some(end) = inline::text(bytes, self.at, ANY) {
      end + 1
    } else if self.depth < self.limits.depth()
      && let Some(behind) = inline::empty(bytes, self.at)
    {
      behind
    } else {
      exact::pass(bytes, self.at, self.depth, self.limits)?
    };
    self.settle(behind);
    Ok(())
  }

  /// Passes over one value, checks everything in it, and gives it as it is written.
  ///
  /// # Errors
  ///
  /// The first one in the order of the text, of any kind that this value can have. A name that comes
  /// twice is none.
  pub fn check(&mut self) -> Result<Checked<'a>, Error> {
    let end = exact::check(self.bytes(), self.at, self.depth, self.limits)?;
    let value = Checked::proved(self.between(self.at, end));
    self.settle(end);
    Ok(value)
  }

  /// At a member's name: passes over members up to the next one, this one included, that is among
  /// `names` and `wanted`, and over its name. `Some(number)`: it stands at the value of
  /// `names[number]`. `None`: there is no such member any more, and the object is left.
  ///
  /// `wanted` is asked once for each name on the way that is among `names`, in the order of the text.
  /// So one table serves every selection of the same fields, and the selection is the caller's:
  ///
  /// ```
  /// use jsonspan::{Cursor, Limits, Names};
  ///
  /// static BODY: Names<4> = Names::new(["sensor", "mean", "first", "num"]).unwrap();
  ///
  /// let text = r#"{"num": 7, "sensor": "north", "first": [1, 2], "mean": 4}"#;
  /// let mut cursor = Cursor::new(text, Limits::new());
  /// let mut missing = 0b1010;
  /// let mut found = Vec::new();
  ///
  /// let mut member = cursor.enter_object()?;
  /// while member {
  ///   let Some(number) = cursor.find(&BODY, |number| missing >> number & 1 == 1)? else { break };
  ///   found.push((number, cursor.int::<u32>()?));
  ///   missing &= !(1 << number);
  ///   member = cursor.next_member()?;
  /// }
  /// assert_eq!(found, [(3, 7), (1, 4)]);
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  ///
  /// With a mask of what is missing, as here, the first of two members with the same name wins.
  ///
  /// The name that stands here is read as by [`key`](Self::key), but for the limit of its length.
  /// What is passed over is looked at as by [`pass`](Self::pass).
  ///
  /// # Errors
  ///
  /// Those of [`key`](Self::key) for the name that stands here; behind it only
  /// [`TooDeep`](ErrorKind::TooDeep) and [`UnexpectedEnd`](ErrorKind::UnexpectedEnd). With nothing
  /// open [`UnexpectedByte`](ErrorKind::UnexpectedByte).
  #[inline]
  pub fn find<const N: usize>(
    &mut self,
    names: &Names<N>,
    mut wanted: impl FnMut(usize) -> bool,
  ) -> Result<Option<usize>, Error> {
    let bytes = self.bytes();
    let (name, value) = match inline::key(bytes, self.at, ANY) {
      Some((end, value)) if self.depth > 0 => (Closed::plain(end), value),
      _ => exact::name(bytes, self.at, self.depth)?,
    };
    let here = names.index_of(&self.lend(name));
    let (number, at) = match here {
      Some(number) if wanted(number) => (here, value),
      _ => exact::find(
        bytes,
        value,
        self.depth,
        self.limits,
        names.table(),
        &mut wanted,
      )?,
    };
    self.at = at;
    self.depth -= u32::from(number.is_none());
    Ok(number)
  }

  /// Passes over the rest of the innermost array or object that is open, its bracket included.
  /// Nothing happens if none is.
  ///
  /// What is passed over is looked at as by [`pass`](Self::pass).
  ///
  /// # Errors
  ///
  /// [`TooDeep`](ErrorKind::TooDeep) and [`UnexpectedEnd`](ErrorKind::UnexpectedEnd).
  #[inline]
  pub fn leave(&mut self) -> Result<(), Error> {
    if self.depth > 0 {
      let behind = match inline::close(self.bytes(), self.at) {
        Some(behind) => behind,
        None => {
          let most = self.limits.depth() - self.depth + 1;
          exact::close(self.bytes(), self.at, 1, most)?
        }
      };
      self.settle(behind);
      self.depth -= 1;
    }
    Ok(())
  }

  /// The same for every array and object that is open. Then it stands behind the value that it began
  /// with, and [`at`](Self::at) is the place of whatever follows.
  ///
  /// It proves that the texts and the brackets of the rest close, not that the rest is valid.
  ///
  /// # Errors
  ///
  /// [`TooDeep`](ErrorKind::TooDeep) and [`UnexpectedEnd`](ErrorKind::UnexpectedEnd).
  #[inline]
  pub fn finish(&mut self) -> Result<(), Error> {
    let (mut at, mut left) = (self.at, self.depth);
    // Often all that is left are the closing brackets, side by side.
    while left > 0
      && let Some(behind) = inline::close(self.bytes(), at)
    {
      at = behind;
      left -= 1;
    }
    if left > 0 {
      at = exact::close(self.bytes(), at, left, self.limits.depth())?;
    }
    self.settle(at);
    self.depth = 0;
    Ok(())
  }
}

/// Its place, and not its text.
impl fmt::Debug for Cursor<'_> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.debug_struct("Cursor")
      .field("at", &self.at)
      .field("depth", &self.depth)
      .finish_non_exhaustive()
  }
}
