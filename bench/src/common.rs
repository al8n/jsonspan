use std::borrow::Cow;
use std::fmt;

use jsonspan::{Digits, Piece, Text};
use serde::de::{self, Deserialize, Deserializer, MapAccess, Visitor};

/// Borrowed-when-unescaped string wrapper that borrows even inside containers (`Vec`, arrays,
/// tuples) under `serde_json` and `sonic-rs`.
#[derive(Clone, Debug, PartialEq, Eq)]
#[repr(transparent)]
pub struct Str<'a>(pub Cow<'a, str>);

impl<'a> Str<'a> {
  #[inline]
  pub fn as_str(&self) -> &str {
    self.0.as_ref()
  }

  #[inline]
  pub fn is_borrowed(&self) -> bool {
    matches!(self.0, Cow::Borrowed(_))
  }
}

impl<'de: 'a, 'a> Deserialize<'de> for Str<'a> {
  #[inline]
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct StrVisitor;

    impl<'de> Visitor<'de> for StrVisitor {
      type Value = Str<'de>;

      fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a string")
      }

      #[inline]
      fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<Self::Value, E> {
        Ok(Str(Cow::Borrowed(v)))
      }

      #[inline]
      fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Ok(Str(Cow::Owned(v.to_owned())))
      }

      #[inline]
      fn visit_string<E: de::Error>(self, v: String) -> Result<Self::Value, E> {
        Ok(Str(Cow::Owned(v)))
      }
    }

    deserializer.deserialize_str(StrVisitor)
  }
}

/// Converts a `jsonspan::Text` to `Str<'a>`: borrowed when plain, decoded into a `String` when
/// escaped.
#[inline]
pub fn text_to_str<'a>(text: Text<'a>) -> Str<'a> {
  if let Some(plain) = text.plain() {
    return Str(Cow::Borrowed(plain));
  }
  text_to_str_escaped(text)
}

#[cold]
#[inline(never)]
fn text_to_str_escaped<'a>(text: Text<'a>) -> Str<'a> {
  let mut out = String::with_capacity(text.raw().len());
  for piece in text.pieces() {
    match piece {
      Piece::Run(run) => out.push_str(run),
      Piece::Char(ch) => out.push(ch),
    }
  }
  Str(Cow::Owned(out))
}

/// Converts a `proto::Text` to `Str<'a>`: borrowed when plain, decoded into a `String` when
/// escaped.
#[inline]
pub fn proto_text_to_str<'a>(text: jsonspan_bench::proto::Text<'a>) -> Str<'a> {
  if let Some(plain) = text.plain() {
    return Str(Cow::Borrowed(plain));
  }
  proto_text_to_str_escaped(text)
}

#[cold]
#[inline(never)]
fn proto_text_to_str_escaped<'a>(text: jsonspan_bench::proto::Text<'a>) -> Str<'a> {
  let mut out = String::with_capacity(text.raw().len());
  for piece in text.pieces() {
    match piece {
      jsonspan_bench::proto::Piece::Run(run) => out.push_str(run),
      jsonspan_bench::proto::Piece::Char(ch) => out.push(ch),
    }
  }
  Str(Cow::Owned(out))
}

/// A quoted decimal number (`digits * 10^-scale`, negated if `negative`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decimal {
  pub negative: bool,
  pub digits: u64,
  pub scale: i32,
}

impl Decimal {
  #[inline]
  pub const fn from_digits(d: Digits<u64>) -> Self {
    Self {
      negative: d.is_negative(),
      digits: d.digits(),
      scale: d.scale(),
    }
  }

  #[inline]
  pub const fn from_proto_digits(d: jsonspan_bench::proto::Digits<u64>) -> Self {
    Self {
      negative: d.is_negative(),
      digits: d.digits(),
      scale: d.scale(),
    }
  }

  /// One plain loop shared by `serde_json` and `sonic-rs`: optional `-`, digits, at most one `.`,
  /// no exponent.
  #[inline]
  pub fn parse_plain(s: &str) -> Option<Self> {
    let bytes = s.as_bytes();
    let mut i = 0;
    let negative = match bytes.first() {
      Some(&b'-') => {
        i = 1;
        true
      }
      Some(_) => false,
      None => return None,
    };
    let first = *bytes.get(i)?;
    if !first.is_ascii_digit() {
      return None;
    }
    let mut digits = u64::from(first - b'0');
    i += 1;
    if first == b'0' {
      if bytes.get(i).is_some_and(u8::is_ascii_digit) {
        return None;
      }
    } else {
      while let Some(&b) = bytes.get(i) {
        if !b.is_ascii_digit() {
          break;
        }
        digits = digits.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
        i += 1;
      }
    }
    let mut scale: i32 = 0;
    if bytes.get(i) == Some(&b'.') {
      i += 1;
      let frac_start = i;
      while let Some(&b) = bytes.get(i) {
        if !b.is_ascii_digit() {
          return None;
        }
        digits = digits.checked_mul(10)?.checked_add(u64::from(b - b'0'))?;
        scale = scale.checked_add(1)?;
        i += 1;
      }
      if i == frac_start {
        return None;
      }
    }
    if i != bytes.len() {
      return None;
    }
    Some(Self {
      negative,
      digits,
      scale,
    })
  }
}

impl<'de> Deserialize<'de> for Decimal {
  #[inline]
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct DecimalVisitor;

    impl Visitor<'_> for DecimalVisitor {
      type Value = Decimal;

      fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a quoted decimal number")
      }

      #[inline]
      fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
        Decimal::parse_plain(v).ok_or_else(|| E::custom("invalid decimal"))
      }
    }

    deserializer.deserialize_str(DecimalVisitor)
  }
}

/// Ordered key-value pairs for object-as-map shapes (`all-levels`), borrowing keys and values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairs<'a>(pub Vec<(Str<'a>, Str<'a>)>);

impl<'de: 'a, 'a> Deserialize<'de> for Pairs<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct PairsVisitor;

    impl<'de> Visitor<'de> for PairsVisitor {
      type Value = Pairs<'de>;

      fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of strings")
      }

      fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::new();
        while let Some((k, v)) = map.next_entry::<Str<'de>, Str<'de>>()? {
          out.push((k, v));
        }
        Ok(Pairs(out))
      }
    }

    deserializer.deserialize_map(PairsVisitor)
  }
}

/// Ordered key-decimal pairs for `all-levels` in `all-numbers`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumPairs<'a>(pub Vec<(Str<'a>, Decimal)>);

impl<'de: 'a, 'a> Deserialize<'de> for NumPairs<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    struct NumPairsVisitor;

    impl<'de> Visitor<'de> for NumPairsVisitor {
      type Value = NumPairs<'de>;

      fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a map of quoted decimals")
      }

      fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut out = Vec::new();
        while let Some((k, v)) = map.next_entry::<Str<'de>, Decimal>()? {
          out.push((k, v));
        }
        Ok(NumPairs(out))
      }
    }

    deserializer.deserialize_map(NumPairsVisitor)
  }
}

// ── Exact 64-bit FNV-1a hasher (matches bench/messages.py::CheckHasher)

const FNV_OFFSET: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01B3;

pub struct CheckHasher {
  h: u64,
}

impl CheckHasher {
  pub const fn new() -> Self {
    Self { h: FNV_OFFSET }
  }

  #[inline]
  pub fn feed_bytes(&mut self, bytes: &[u8]) {
    let mut h = self.h;
    for &b in bytes {
      h = (h ^ u64::from(b)).wrapping_mul(FNV_PRIME);
    }
    self.h = h;
  }

  #[inline]
  pub fn feed_tag(&mut self, b: u8) {
    self.h = (self.h ^ u64::from(b)).wrapping_mul(FNV_PRIME);
  }

  #[inline]
  pub fn feed_u64(&mut self, v: u64) {
    self.feed_tag(b'U');
    self.feed_bytes(&v.to_le_bytes());
  }

  #[inline]
  pub fn feed_str(&mut self, s: &str) {
    self.feed_tag(b'S');
    self.feed_u64(s.len() as u64);
    self.feed_bytes(s.as_bytes());
  }

  #[inline]
  pub fn feed_field(&mut self, name: &str) {
    self.feed_tag(b'K');
    self.feed_str(name);
  }

  #[inline]
  pub fn feed_dec(&mut self, d: Decimal) {
    self.feed_tag(b'D');
    self.feed_tag(u8::from(d.negative));
    self.feed_u64(d.digits);
    self.feed_bytes(&d.scale.to_le_bytes());
  }

  #[inline]
  pub fn feed_bool(&mut self, b: bool) {
    self.feed_tag(if b { b'T' } else { b'F' });
  }

  #[inline]
  pub fn feed_null(&mut self) {
    self.feed_tag(b'N');
  }

  #[inline]
  pub fn feed_num_raw(&mut self, s: &str) {
    self.feed_tag(b'M');
    self.feed_str(s);
  }

  #[inline]
  pub fn feed_seq_len(&mut self, n: usize) {
    self.feed_tag(b'A');
    self.feed_u64(n as u64);
  }

  #[inline]
  pub fn feed_obj_len(&mut self, n: usize) {
    self.feed_tag(b'O');
    self.feed_u64(n as u64);
  }

  pub fn finish_hex(&self) -> String {
    format!("{:016x}", self.h)
  }
}

// ── Fast fold used in the timed loop (identical across all contenders of a row)

#[inline(always)]
pub fn mix_u64(acc: u64, x: u64) -> u64 {
  acc
    .rotate_left(7)
    .wrapping_add(x)
    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

#[inline(always)]
pub fn fold_str(acc: u64, s: &str) -> u64 {
  let b = s.as_bytes();
  let first = b.first().copied().unwrap_or(0);
  let last = b.last().copied().unwrap_or(0);
  let tag = (b.len() as u64) ^ (u64::from(first) << 16) ^ (u64::from(last) << 24);
  mix_u64(acc, tag)
}

#[inline(always)]
pub fn fold_dec(acc: u64, d: Decimal) -> u64 {
  let v = d
    .digits
    .wrapping_add((d.scale as u32 as u64) << 32)
    .wrapping_add(u64::from(d.negative));
  mix_u64(acc, v)
}

/// Shared interface for structs produced by all contenders of a row.
pub trait BenchOutput {
  fn fast_fold(&self) -> u64;
  fn check_hash(&self, h: &mut CheckHasher);
  /// Verifies that every string that was expected to be unescaped is `Cow::Borrowed`.
  fn assert_expected_borrows(&self);
}
