use core::fmt;

use crate::proto::{Text, exact};

/// The longest name, in bytes. With its two quotes and its colon it is 64 bytes long.
const LONGEST: usize = 61;

// ── one name

/// A name or a tag that a reader expects.
///
/// [`Cursor::key_is`](crate::proto::Cursor::key_is) and [`Cursor::text_is`](crate::proto::Cursor::text_is)
/// compare it with what stands in the text.
///
/// ```
/// use jsonspan::Word;
///
/// const SENSOR: Word = Word::new("sensor").unwrap();
/// ```
#[derive(Clone, Copy)]
pub struct Word {
  /// The name as it stands in a text, with its quotes and its colon.
  spelled: [u8; LONGEST + 3],
  length: u8,
}

impl Word {
  /// `None` if `name` is longer than 61 bytes or holds a byte that JSON has to escape: a quote, a
  /// backslash or a control byte.
  pub const fn new(name: &str) -> Option<Self> {
    let Some(name) = Name::new(name) else {
      return None;
    };
    let length = name.length();
    let mut spelled = [0; LONGEST + 3];
    spelled[0] = b'"';
    let mut at = 0;
    while at < length {
      spelled[at + 1] = name.0[at];
      at += 1;
    }
    spelled[length + 1] = b'"';
    spelled[length + 2] = b':';
    Some(Self {
      spelled,
      length: length as u8,
    })
  }

  /// The name between its quotes, with the colon.
  #[inline]
  pub(crate) fn as_key(&self) -> &[u8] {
    self
      .spelled
      .get(..usize::from(self.length) + 3)
      .unwrap_or_default()
  }

  /// The name between its quotes.
  #[inline]
  pub(crate) fn as_text(&self) -> &[u8] {
    self
      .spelled
      .get(..usize::from(self.length) + 2)
      .unwrap_or_default()
  }
}

impl fmt::Debug for Word {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str("Word(")?;
    f.write_str(str::from_utf8(self.as_text()).unwrap_or_default())?;
    f.write_str(")")
  }
}

// ── many names

/// The most names that a table takes: a name's number has 16 bits, and the last one means nobody.
const MOST: usize = NOBODY as usize;
const NOBODY: u16 = u16::MAX;
/// Up to so many names lie in a table with one seed. Above that each bucket of names has its own.
const ONE_SEED: usize = 40;
/// Slots for each name.
const SLOTS: usize = 4;
/// The largest bucket that is told from a larger one. One in 10^15 is larger.
const LARGEST: usize = 16;

/// A name with zeros behind it. The last byte is its length.
#[derive(Clone, Copy)]
#[repr(align(64))]
struct Name([u8; 64]);

impl Name {
  const EMPTY: Self = Self([0; 64]);

  /// `None` if `name` is too long or holds a byte that JSON has to escape.
  ///
  /// The compiler counts calls and turns of a loop while it computes a constant. So the loops from
  /// here to the finished table call as little as they can.
  const fn new(name: &str) -> Option<Self> {
    let name = name.as_bytes();
    let length = name.len();
    if length > LONGEST {
      return None;
    }
    let mut bytes = [0; 64];
    let mut at = 0;
    while at < length {
      let byte = name[at];
      if byte < 0x20 || byte == b'"' || byte == b'\\' {
        return None;
      }
      bytes[at] = byte;
      at += 1;
    }
    bytes[63] = length as u8;
    Some(Self(bytes))
  }

  const fn length(&self) -> usize {
    self.0[63] as usize
  }

  fn as_bytes(&self) -> &[u8] {
    self.0.get(..self.length()).unwrap_or_default()
  }

  /// The eight bytes at `at`, the first one lowest.
  const fn word(&self, at: usize) -> u64 {
    let b = &self.0;
    b[at] as u64
      | (b[at + 1] as u64) << 8
      | (b[at + 2] as u64) << 16
      | (b[at + 3] as u64) << 24
      | (b[at + 4] as u64) << 32
      | (b[at + 5] as u64) << 40
      | (b[at + 6] as u64) << 48
      | (b[at + 7] as u64) << 56
  }

  /// The same as [`hash`], for a constant.
  const fn hash(&self) -> u64 {
    let length = self.length();
    let mut hash = length as u64 + START;
    let mut at = 0;
    while at + 8 < length {
      hash = mix(hash, self.word(at));
      at += 8;
    }
    // Behind a name of fewer than eight bytes stand zeros.
    mix(hash, self.word(length.saturating_sub(8)))
  }
}

/// What a hash begins with, beside the length of the name.
///
/// Without it the hash of the empty name would be 0, and [`place`] has one slot for 0, whatever the
/// seed is. With it that hash is the factor of [`mix`]. No other name of up to eight bytes has the
/// hash 0 either: `mix` gives 0 for equal numbers alone, and every byte of a name is larger than
/// its length and one.
const START: u64 = 1;

/// The two halves of a product of 128 bits, one laid over the other.
#[inline(always)]
const fn mix(hash: u64, word: u64) -> u64 {
  // Odd, and its bits follow no order: 2^64 divided by the golden ratio.
  const FACTOR: u64 = 0x9E37_79B9_7F4A_7C15;
  let product = (hash ^ word) as u128 * FACTOR as u128;
  product as u64 ^ (product >> 64) as u64
}

/// The hash of a name, the same for every table. It begins with the length and [`START`], and takes
/// the words at 0, 8, 16 and so on, and the last eight bytes. Fewer than eight bytes are one word
/// with zeros above.
#[inline]
fn hash(name: &[u8]) -> u64 {
  let mut hash = name.len() as u64 + START;
  let Some(last) = name.last_chunk() else {
    let mut word = [0; 8];
    for (to, from) in word.iter_mut().zip(name) {
      *to = *from;
    }
    return mix(hash, u64::from_le_bytes(word));
  };
  let mut rest = name;
  while let Some((word, behind)) = rest.split_first_chunk()
    && !behind.is_empty()
  {
    hash = mix(hash, u64::from_le_bytes(*word));
    rest = behind;
  }
  mix(hash, u64::from_le_bytes(*last))
}

/// `hash` brought into `0..length`, without a division.
#[inline(always)]
const fn scale(hash: u64, length: usize) -> usize {
  ((hash as u128 * length as u128) >> 64) as usize
}

/// The slot of a hash. `seed` picks one of 65,536 odd factors.
#[inline(always)]
const fn place(hash: u64, seed: u16, slots: usize) -> usize {
  const FACTOR: u64 = 0xD6E8_FEB8_6659_FD93;
  let factor = FACTOR as u128 * (2 * seed as u128 + 1);
  scale((hash as u128 * (factor as u64) as u128) as u64, slots)
}

/// The place of one name in a table.
#[derive(Clone, Copy)]
struct Slot {
  /// The low bits of the name's hash. They tell nearly every other name apart.
  tag: u16,
  /// The name's number, or [`NOBODY`].
  name: u16,
}

impl Slot {
  const EMPTY: Self = Self {
    tag: 0,
    name: NOBODY,
  };
}

/// Up to 65,535 names, for [`Cursor::find`](crate::proto::Cursor::find) and [`index_of`](Self::index_of).
///
/// Whatever name stands in a text, one of these is compared with it and no more, so no sender can
/// choose names that make a look-up slow.
///
/// A table has 82 bytes for each name. Keep it in a `static`: a `const` would be copied to every
/// place that uses it.
///
/// ```
/// use jsonspan::Names;
///
/// static BODY: Names<3> = Names::new(["sensor", "range", "mean"]).unwrap();
/// ```
///
/// The compiler builds the table. It counts its steps while it computes a constant, and refuses one
/// that takes more than two million, unless the lint `long_running_const_eval` is off. The steps
/// grow with the number of the names and with their length: 1,000 names of 12 bytes take some
/// 40,000, and 1,000 names of 61 bytes some 105,000. So the lint has to be off from some 50,000
/// names of 12 bytes on, or from some 19,000 of 61.
#[derive(Clone)]
pub struct Names<const N: usize> {
  names: [Name; N],
  slots: [[Slot; SLOTS]; N],
  /// One seed for the whole table, the first of these, or one for each bucket.
  seeds: [u16; N],
}

impl<const N: usize> Names<N> {
  /// `None` if a name comes twice, is longer than 61 bytes or holds a byte that JSON has to escape,
  /// or if there are more than 65,535.
  ///
  /// It is also `None` if two names have the same hash of 64 bits, or if none of 65,536 seeds gives
  /// each name a slot of its own. Neither is to be expected: the second happens to one in two
  /// million tables of 40 names, and to tables of any other size more seldom.
  pub const fn new(names: [&str; N]) -> Option<Self> {
    if N > MOST {
      return None;
    }
    let mut table = Self {
      names: [Name::EMPTY; N],
      slots: [[Slot::EMPTY; SLOTS]; N],
      seeds: [0; N],
    };
    let mut hashes = [0; N];
    let mut number = 0;
    while number < N {
      let Some(name) = Name::new(names[number]) else {
        return None;
      };
      hashes[number] = name.hash();
      table.names[number] = name;
      number += 1;
    }
    let built = if N <= ONE_SEED {
      table.with_one_seed(&hashes)
    } else {
      table.with_buckets(&hashes)
    };
    if built { Some(table) } else { None }
  }

  /// Tries seeds until no two names share a slot. For 40 names one in 207 does.
  const fn with_one_seed(&mut self, hashes: &[u64; N]) -> bool {
    // A name that comes twice has its hash twice, and no seed would part the two.
    let mut one = 0;
    while one < N {
      let mut other = 0;
      while other < one {
        if hashes[one] == hashes[other] {
          return false;
        }
        other += 1;
      }
      one += 1;
    }
    let mut seed = 0;
    loop {
      let mut slots = [[Slot::EMPTY; SLOTS]; N];
      let mut number = 0;
      while number < N {
        let slot = place(hashes[number], seed, N * SLOTS);
        if slots[slot / SLOTS][slot % SLOTS].name != NOBODY {
          break;
        }
        slots[slot / SLOTS][slot % SLOTS] = Slot {
          tag: hashes[number] as u16,
          name: number as u16,
        };
        number += 1;
      }
      if number == N {
        self.slots = slots;
        if N > 0 {
          self.seeds[0] = seed;
        }
        return true;
      }
      if seed == u16::MAX {
        return false;
      }
      seed += 1;
    }
  }

  /// Sorts the names into `N` buckets by their hashes, and finds a seed for each bucket. The largest
  /// ones come first, while nearly all slots are free.
  const fn with_buckets(&mut self, hashes: &[u64; N]) -> bool {
    // Chains: `first[bucket]` is a name, `following[name]` the next one of the same bucket.
    let mut first = [NOBODY; N];
    let mut following = [NOBODY; N];
    let mut size = [0u16; N];
    let mut number = 0;
    while number < N {
      let bucket = scale(hashes[number], N);
      following[number] = first[bucket];
      first[bucket] = number as u16;
      size[bucket] += 1;
      number += 1;
    }
    // Chains again: buckets of the same size.
    let mut of_size = [NOBODY; LARGEST + 1];
    let mut behind = [NOBODY; N];
    let mut bucket = 0;
    while bucket < N {
      let size = if (size[bucket] as usize) < LARGEST {
        size[bucket] as usize
      } else {
        LARGEST
      };
      behind[bucket] = of_size[size];
      of_size[size] = bucket as u16;
      bucket += 1;
    }
    let mut size = LARGEST;
    while size > 0 {
      let mut bucket = of_size[size];
      while bucket != NOBODY {
        if !self.settle(bucket as usize, first[bucket as usize], &following, hashes) {
          return false;
        }
        bucket = behind[bucket as usize];
      }
      size -= 1;
    }
    true
  }

  /// Finds a seed that sends every name of a bucket to a free slot. `head` is its first name.
  const fn settle(
    &mut self,
    bucket: usize,
    head: u16,
    following: &[u16; N],
    hashes: &[u64; N],
  ) -> bool {
    // A name that comes twice has its hash twice, and no seed would part the two.
    let mut one = head;
    while one != NOBODY {
      let mut other = following[one as usize];
      while other != NOBODY {
        if hashes[one as usize] == hashes[other as usize] {
          return false;
        }
        other = following[other as usize];
      }
      one = following[one as usize];
    }
    let mut seed = 0;
    loop {
      let mut name = head;
      while name != NOBODY {
        let slot = place(hashes[name as usize], seed, N * SLOTS);
        if self.slots[slot / SLOTS][slot % SLOTS].name != NOBODY {
          break;
        }
        self.slots[slot / SLOTS][slot % SLOTS] = Slot {
          tag: hashes[name as usize] as u16,
          name,
        };
        name = following[name as usize];
      }
      if name == NOBODY {
        self.seeds[bucket] = seed;
        return true;
      }
      // Free what this seed has taken.
      let taken = name;
      name = head;
      while name != taken {
        let slot = place(hashes[name as usize], seed, N * SLOTS);
        self.slots[slot / SLOTS][slot % SLOTS] = Slot::EMPTY;
        name = following[name as usize];
      }
      if seed == u16::MAX {
        return false;
      }
      seed += 1;
    }
  }

  /// The number of the name that `text` means, escapes read.
  ///
  /// This is one look-up, whatever stands in the text. A row of [`Text::is`] is one for each name
  /// that is expected, and a sender who writes names with escapes makes a reader pay for it.
  ///
  /// ```
  /// use jsonspan::{Cursor, Limits, Names};
  ///
  /// static BODY: Names<2> = Names::new(["sensor", "mean"]).unwrap();
  ///
  /// let mut cursor = Cursor::new(r#"{"m\u0065an": 7}"#, Limits::new());
  /// cursor.enter_object()?;
  /// assert_eq!(BODY.index_of(&cursor.key()?), Some(1));
  /// # Ok::<(), jsonspan::Error>(())
  /// ```
  pub fn index_of(&self, text: &Text<'_>) -> Option<usize> {
    self.table().find(text.raw().as_bytes(), text.is_escaped())
  }

  pub(crate) const fn table(&self) -> Table<'_> {
    Table {
      names: &self.names,
      slots: self.slots.as_flattened(),
      seeds: &self.seeds,
    }
  }
}

impl<const N: usize> fmt::Debug for Names<N> {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    let names = self.names.iter().map(Name::as_bytes);
    f.debug_list()
      .entries(names.map(|name| str::from_utf8(name).unwrap_or_default()))
      .finish()
  }
}

/// A [`Names`] of any size.
#[derive(Clone, Copy)]
pub(crate) struct Table<'t> {
  names: &'t [Name],
  slots: &'t [Slot],
  seeds: &'t [u16],
}

impl Table<'_> {
  /// The number of the name that is written as `raw` between two quotes.
  pub(crate) fn find(&self, raw: &[u8], escaped: bool) -> Option<usize> {
    if escaped {
      let mut room = [0; LONGEST];
      self.find_plain(unescape(raw, &mut room)?)
    } else {
      self.find_plain(raw)
    }
  }

  fn find_plain(&self, name: &[u8]) -> Option<usize> {
    if name.len() > LONGEST {
      return None;
    }
    let hash = hash(name);
    let bucket = if self.names.len() > ONE_SEED {
      scale(hash, self.names.len())
    } else {
      0
    };
    let seed = *self.seeds.get(bucket)?;
    let slot = self.slots.get(place(hash, seed, self.slots.len()))?;
    if slot.tag != hash as u16 {
      return None;
    }
    // An empty slot has the number of nobody, which no table has.
    let number = usize::from(slot.name);
    (self.names.get(number)?.as_bytes() == name).then_some(number)
  }
}

/// What a name with escapes means. `None` if no table can hold it: if it is too long, if an escape
/// is broken, or if one stands for a byte that no name has. So a long or a hostile name costs no more
/// than a name can be long.
fn unescape<'r>(raw: &[u8], room: &'r mut [u8; LONGEST]) -> Option<&'r [u8]> {
  let (mut at, mut length) = (0, 0);
  while let Some(&byte) = raw.get(at) {
    if byte != b'\\' {
      *room.get_mut(length)? = byte;
      at += 1;
      length += 1;
      continue;
    }
    // Every short escape but this one stands for a quote, a backslash or a control byte.
    if !matches!(raw.get(at + 1), Some(b'/' | b'u')) {
      return None;
    }
    let (character, behind) = exact::character(raw, at)?;
    let encoded = room.get_mut(length..)?.get_mut(..character.len_utf8())?;
    character.encode_utf8(encoded);
    at = behind;
    length += encoded.len();
  }
  room.get(..length)
}
