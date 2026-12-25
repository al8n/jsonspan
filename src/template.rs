/// Whether `parts` are one JSON value, with something in the hole between each two of them.
///
/// In a hole goes a value; or a name, where a name has to stand; or the inside of a text, if the part
/// in front of it ends inside a text. This is for a program that writes the constant parts of a
/// message as they are. Beside them it stands in a constant, and then the compiler refuses parts that
/// do not balance:
///
/// ```
/// const PARTS: [&str; 3] = [r#"{"mean":""#, r#"","sum":"#, "}"];
/// const _: () = assert!(jsonspan::is_template(&PARTS));
/// ```
///
/// ```compile_fail
/// const PARTS: [&str; 3] = [r#"{"mean":""#, r#"","sum":"#, "]"];
/// const _: () = assert!(jsonspan::is_template(&PARTS));
/// ```
///
/// At most 64 arrays and objects may be open at once. One fault is not found: half of a surrogate
/// pair among the escapes.
pub const fn is_template(parts: &[&str]) -> bool {
  let mut balance = Balance::new();
  let mut number = 0;
  while number < parts.len() {
    if number > 0 && !balance.hole() {
      return false;
    }
    let part = parts[number].as_bytes();
    let mut at = 0;
    while at < part.len() {
      if !balance.byte(part[at]) {
        return false;
      }
      at += 1;
    }
    number += 1;
  }
  balance.is_whole()
}

/// What may stand at a place of a text.
#[derive(Clone, Copy)]
enum May {
  /// A value.
  Value,
  /// A value, or the `]` of an empty array.
  Element,
  /// A name, or the `}` of an empty object.
  FirstName,
  Name,
  Colon,
  /// What follows a value.
  Behind,
  /// More of a text, which is a name or not.
  Inside {
    name: bool,
  },
  /// The letter of an escape.
  Escape {
    name: bool,
  },
  /// `left` hexadecimal digits of an escape.
  Hex {
    name: bool,
    left: u8,
  },
  /// These letters of `true`, `false` or `null`, and then what follows a value.
  Letters(&'static [u8]),
  /// The digits of a number, behind its `-`.
  Digits,
  /// A point or a power, or what follows a value.
  PointOrPower {
    more_digits: bool,
  },
  /// The first digit behind the point.
  Part,
  /// A digit of the part, a power, or what follows a value.
  PartOrPower,
  /// The sign or the first digit of a power.
  Power,
  /// The first digit of a power, behind its sign.
  PowerDigit,
  /// A digit of the power, or what follows a value.
  PowerDigits,
}

/// One walk over the bytes of a text and the holes in it.
struct Balance {
  /// One bit for each bracket that is open, the innermost one lowest, set for an object.
  objects: u64,
  depth: u32,
  may: May,
}

impl Balance {
  const fn new() -> Self {
    Self {
      objects: 0,
      depth: 0,
      may: May::Value,
    }
  }

  /// Fills a hole. `false`: nothing can stand here.
  const fn hole(&mut self) -> bool {
    self.may = match self.may {
      May::Inside { name } => May::Inside { name },
      May::Value | May::Element => May::Behind,
      May::FirstName | May::Name => May::Colon,
      _ => return false,
    };
    true
  }

  /// Whether a value can end here, and none is open.
  const fn is_whole(&self) -> bool {
    self.depth == 0
      && matches!(
        self.may,
        May::Behind | May::PointOrPower { .. } | May::PartOrPower | May::PowerDigits
      )
  }

  /// Passes a byte. `false`: it cannot stand here.
  const fn byte(&mut self, byte: u8) -> bool {
    self.may = match self.may {
      // Inside a text.
      May::Inside { name } => match byte {
        b'"' => {
          if name {
            May::Colon
          } else {
            May::Behind
          }
        }
        b'\\' => May::Escape { name },
        0..=0x1F => return false,
        _ => May::Inside { name },
      },
      May::Escape { name } => match byte {
        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => May::Inside { name },
        b'u' => May::Hex { name, left: 4 },
        _ => return false,
      },
      May::Hex { name, left } => {
        if !byte.is_ascii_hexdigit() {
          return false;
        }
        if left > 1 {
          May::Hex {
            name,
            left: left - 1,
          }
        } else {
          May::Inside { name }
        }
      }
      // Inside a word.
      May::Letters(letters) => match letters {
        [last] if byte == *last => May::Behind,
        [first, more @ ..] if byte == *first => May::Letters(more),
        _ => return false,
      },
      // Inside a number, which ends where something else begins.
      May::Digits => match byte {
        b'0' => May::PointOrPower { more_digits: false },
        b'1'..=b'9' => May::PointOrPower { more_digits: true },
        _ => return false,
      },
      May::PointOrPower { more_digits } => match byte {
        b'0'..=b'9' if more_digits => May::PointOrPower { more_digits },
        b'.' => May::Part,
        b'e' | b'E' => May::Power,
        _ => return self.behind(byte),
      },
      May::Part => match byte {
        b'0'..=b'9' => May::PartOrPower,
        _ => return false,
      },
      May::PartOrPower => match byte {
        b'0'..=b'9' => May::PartOrPower,
        b'e' | b'E' => May::Power,
        _ => return self.behind(byte),
      },
      May::Power => match byte {
        b'+' | b'-' => May::PowerDigit,
        b'0'..=b'9' => May::PowerDigits,
        _ => return false,
      },
      May::PowerDigit => match byte {
        b'0'..=b'9' => May::PowerDigits,
        _ => return false,
      },
      May::PowerDigits => match byte {
        b'0'..=b'9' => May::PowerDigits,
        _ => return self.behind(byte),
      },
      // Between tokens.
      May::Behind => return self.behind(byte),
      between if matches!(byte, b' ' | b'\t' | b'\n' | b'\r') => between,
      May::Colon => match byte {
        b':' => May::Value,
        _ => return false,
      },
      May::Name => match byte {
        b'"' => May::Inside { name: true },
        _ => return false,
      },
      May::FirstName => match byte {
        b'"' => May::Inside { name: true },
        b'}' => return self.close(),
        _ => return false,
      },
      May::Element if byte == b']' => return self.close(),
      May::Element | May::Value => match byte {
        b'"' => May::Inside { name: false },
        b'{' => return self.open(true),
        b'[' => return self.open(false),
        b't' => May::Letters(b"rue"),
        b'f' => May::Letters(b"alse"),
        b'n' => May::Letters(b"ull"),
        b'-' => May::Digits,
        b'0' => May::PointOrPower { more_digits: false },
        b'1'..=b'9' => May::PointOrPower { more_digits: true },
        _ => return false,
      },
    };
    true
  }

  /// Passes a byte behind a value.
  const fn behind(&mut self, byte: u8) -> bool {
    let object = self.objects & 1 == 1;
    self.may = match byte {
      b' ' | b'\t' | b'\n' | b'\r' => May::Behind,
      _ if self.depth == 0 => return false,
      b',' if object => May::Name,
      b',' => May::Value,
      b'}' if object => return self.close(),
      b']' if !object => return self.close(),
      _ => return false,
    };
    true
  }

  const fn open(&mut self, object: bool) -> bool {
    if self.depth == u64::BITS {
      return false;
    }
    self.objects = (self.objects << 1) | object as u64;
    self.depth += 1;
    self.may = if object { May::FirstName } else { May::Element };
    true
  }

  const fn close(&mut self) -> bool {
    self.objects >>= 1;
    self.depth -= 1;
    self.may = May::Behind;
    true
  }
}

#[cfg(test)]
mod tests;
