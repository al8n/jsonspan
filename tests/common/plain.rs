//! RFC 8259 read in the plainest way: byte by byte, one function for each rule. It has the limits of
//! the crate, and reports the same errors at the same places.

use jsonspan::{ErrorKind, Limits};

/// What a text consists of. A place is the first byte, an end lies behind the last one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
  /// `{` or `[`
  Open(usize),
  /// `}` or `]`
  Close(usize),
  /// A member's name with its quotes.
  Name(usize, usize),
  /// A text with its quotes.
  Text(usize, usize),
  Number(usize, usize),
  /// `true`, `false` or `null`
  Word(usize, usize),
}

pub type Fault = (ErrorKind, usize);

/// The tokens of `text`, and what is wrong behind them.
pub fn read(text: &str, limits: Limits) -> (Vec<Token>, Option<Fault>) {
  let mut reader = Reader {
    text: text.as_bytes(),
    at: 0,
    tokens: Vec::new(),
    open: 0,
    limits,
  };
  let fault = reader.whole().err();
  (reader.tokens, fault)
}

struct Reader<'t> {
  text: &'t [u8],
  at: usize,
  tokens: Vec<Token>,
  open: u32,
  limits: Limits,
}

impl Reader<'_> {
  fn peek(&self) -> Option<u8> {
    self.text.get(self.at).copied()
  }

  fn take(&mut self) -> Result<u8, Fault> {
    let byte = self
      .peek()
      .ok_or((ErrorKind::UnexpectedEnd, self.text.len()))?;
    self.at += 1;
    Ok(byte)
  }

  fn blanks(&mut self) {
    while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.peek() {
      self.at += 1;
    }
  }

  fn expect(&mut self, wanted: &[u8]) -> Result<(), Fault> {
    for &byte in wanted {
      let at = self.at;
      if self.take()? != byte {
        return Err((ErrorKind::UnexpectedByte, at));
      }
    }
    Ok(())
  }

  fn whole(&mut self) -> Result<(), Fault> {
    self.blanks();
    self.value()?;
    self.blanks();
    match self.peek() {
      Some(_) => Err((ErrorKind::TrailingContent, self.at)),
      None => Ok(()),
    }
  }

  fn value(&mut self) -> Result<(), Fault> {
    let start = self.at;
    match self.take()? {
      first @ (b'{' | b'[') => self.nested(start, first == b'{'),
      b'"' => {
        let end = self.text(start)?;
        self.tokens.push(Token::Text(start, end));
        Ok(())
      }
      b'-' | b'0'..=b'9' => self.number(start),
      first @ (b't' | b'f' | b'n') => {
        self.expect(match first {
          b't' => b"rue",
          b'f' => b"alse",
          _ => b"ull",
        })?;
        self.tokens.push(Token::Word(start, self.at));
        Ok(())
      }
      _ => Err((ErrorKind::UnexpectedByte, start)),
    }
  }

  /// This one calls itself, at most as often as the limit of depth allows.
  fn nested(&mut self, start: usize, object: bool) -> Result<(), Fault> {
    if self.open == self.limits.depth() {
      return Err((ErrorKind::TooDeep, start));
    }
    self.open += 1;
    self.tokens.push(Token::Open(start));
    let close = if object { b'}' } else { b']' };
    self.blanks();
    if self.peek() != Some(close) {
      loop {
        self.blanks();
        if object {
          self.name()?;
        }
        self.value()?;
        self.blanks();
        if self.peek() != Some(b',') {
          break;
        }
        self.at += 1;
      }
    }
    let end = self.at;
    self.expect(&[close])?;
    self.tokens.push(Token::Close(end));
    self.open -= 1;
    Ok(())
  }

  fn name(&mut self) -> Result<(), Fault> {
    let start = self.at;
    self.expect(b"\"")?;
    let end = self.text(start)?;
    self.tokens.push(Token::Name(start, end));
    self.blanks();
    self.expect(b":")?;
    self.blanks();
    Ok(())
  }

  /// Behind the opening quote at `start`.
  fn text(&mut self, start: usize) -> Result<usize, Fault> {
    loop {
      let at = self.at;
      match self.take()? {
        b'"' => break,
        b'\\' => self.escape(at)?,
        0..=0x1F => return Err((ErrorKind::ControlCharacter, at)),
        _ => {}
      }
    }
    let length = (self.at - start - 2) as u64;
    if self.limits.text() != u32::MAX && length > u64::from(self.limits.text()) {
      return Err((ErrorKind::TextTooLong, start));
    }
    Ok(self.at)
  }

  fn escape(&mut self, at: usize) -> Result<(), Fault> {
    match self.take()? {
      b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => Ok(()),
      b'u' => {
        let lone = Err((ErrorKind::LoneSurrogate, at));
        // The first two digits say whether this is half of a pair.
        match (self.hex(at)?, self.hex(at)?) {
          (0xD, 0x8..=0xB) => {
            self.hex(at)?;
            self.hex(at)?;
            let low = self.at;
            if self.take()? != b'\\' || self.take()? != b'u' {
              return lone;
            }
            if self.hex(low)? != 0xD || self.hex(low)? < 0xC {
              return lone;
            }
            self.hex(low)?;
            self.hex(low)?;
            Ok(())
          }
          (0xD, 0xC..=0xF) => lone,
          _ => {
            self.hex(at)?;
            self.hex(at)?;
            Ok(())
          }
        }
      }
      _ => Err((ErrorKind::InvalidEscape, at)),
    }
  }

  fn hex(&mut self, at: usize) -> Result<u32, Fault> {
    let digit = char::from(self.take()?).to_digit(16);
    digit.ok_or((ErrorKind::InvalidEscape, at))
  }

  /// Behind the first character at `start`.
  fn number(&mut self, start: usize) -> Result<(), Fault> {
    self.at = start;
    if self.peek() == Some(b'-') {
      self.at += 1;
    }
    if self.peek() == Some(b'0') {
      self.at += 1;
      if let Some(b'0'..=b'9') = self.peek() {
        return Err((ErrorKind::InvalidNumber, self.at));
      }
    } else {
      self.digits()?;
    }
    if self.peek() == Some(b'.') {
      self.at += 1;
      self.digits()?;
    }
    if let Some(b'e' | b'E') = self.peek() {
      self.at += 1;
      if let Some(b'+' | b'-') = self.peek() {
        self.at += 1;
      }
      self.digits()?;
    }
    let length = (self.at - start) as u64;
    if self.limits.number() != u32::MAX && length > u64::from(self.limits.number()) {
      return Err((ErrorKind::NumberTooLong, start));
    }
    self.tokens.push(Token::Number(start, self.at));
    Ok(())
  }

  fn digits(&mut self) -> Result<(), Fault> {
    let at = self.at;
    if !self.take()?.is_ascii_digit() {
      return Err((ErrorKind::InvalidNumber, at));
    }
    while let Some(b'0'..=b'9') = self.peek() {
      self.at += 1;
    }
    Ok(())
  }
}
