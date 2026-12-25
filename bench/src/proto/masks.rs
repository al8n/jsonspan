//! SIMD 64-byte structural masks via `memspan`, shared by D, P, S, and D-known.
//!
//! Three words for 64 bytes classify each byte independently of context:
//! - `ends`:   `"` (`0x22`), `\` (`0x5C`), control (`0x00..=0x1F`)
//! - `opens`:  `{` (`0x7B`), `[` (`0x5B`), `\` (`0x5C`)
//! - `closes`: `}` (`0x7D`), `]` (`0x5D`), control (`0x00..=0x1F`)
//!
//! All variants share one kernel (`look_64`) and one walk per operation
//! (`close_by_masks`, `string_by_masks`, `find_by_masks`).

use core::ops::ControlFlow;

use memspan::{Class, ClassSpec, Scanner, Tier, WithTier};

use crate::proto::{
  Error, ErrorKind,
  exact::{self, Closed, Result},
  inline,
  names::Table,
  scan,
};

/// Three 64-bit mask words `[ends, opens, closes]` for one 64-byte block.
pub type Words = [u64; 3];

/// Sentinel block base when no block is kept: no valid slice reaches this offset, so
/// `at.wrapping_sub(NOWHERE) < 64` is false for every valid `at`.
pub const NOWHERE: usize = usize::MAX / 2 + 1;

const ODD: u64 = 0xAAAA_AAAA_AAAA_AAAA;

/// Bytes that stop a plain JSON string: `"`, `\`, and control bytes `0x00..=0x1F`.
pub struct Ends;

impl ClassSpec for Ends {
  const CLASS: Class = match Class::new(b"\"\\", &[(0x00, 0x1F)]) {
    Some(class) => class,
    None => panic!("Ends class ranges are ordered"),
  };
}

/// Bytes that open a container or escape the next byte: `{`, `[`, and `\`.
pub struct Opens;

impl ClassSpec for Opens {
  const CLASS: Class = match Class::new(b"{[\\", &[]) {
    Some(class) => class,
    None => panic!("Opens class is valid"),
  };
}

/// Bytes that close a container or mark control bytes: `}`, `]`, and `0x00..=0x1F`.
pub struct Closes;

impl ClassSpec for Closes {
  const CLASS: Class = match Class::new(b"}]", &[(0x00, 0x1F)]) {
    Some(class) => class,
    None => panic!("Closes class ranges are ordered"),
  };
}

/// Whether `at` lies inside the 64-byte block beginning at `base`.
#[inline(always)]
pub const fn inside(at: usize, base: usize) -> bool {
  #[cfg(feature = "defect_kept_outside")]
  {
    at.wrapping_sub(base) <= 64
  }
  #[cfg(not(feature = "defect_kept_outside"))]
  {
    at.wrapping_sub(base) < 64
  }
}

/// The single shared 64-byte mask kernel used by D, P, S, and D-known.
#[inline(always)]
pub fn look_64<S: Scanner>(scan: S, block: &[u8; 64]) -> Words {
  [
    scan.class_mask::<Ends>(block),
    scan.class_mask::<Opens>(block),
    scan.class_mask::<Closes>(block),
  ]
}

/// Computes `[ends, opens, closes]` for up to 64 bytes beginning at `at < bytes.len()`.
///
/// When fewer than 64 bytes remain in a slice of at least 64 bytes, loads the final 64 bytes and
/// shifts right so nothing is ever read past the slice and missing tail bits are zero.
#[inline(always)]
pub(crate) fn look_at<S: Scanner>(scan: S, bytes: &[u8], at: usize) -> Words {
  let left = bytes.len() - at;
  if let Some(chunk) = bytes.get(at..).and_then(|rest| rest.first_chunk::<64>()) {
    look_64(scan, chunk)
  } else if let Some(last) = bytes.last_chunk::<64>() {
    let [e, o, c] = look_64(scan, last);
    let shift = 64 - left;
    [e >> shift, o >> shift, c >> shift]
  } else {
    // Space (0x20) belongs to none of Ends, Opens, or Closes, so padding bits stay 0.
    let mut buf = [b' '; 64];
    let tail = &bytes[at..];
    buf[..tail.len()].copy_from_slice(tail);
    look_64(scan, &buf)
  }
}

/// Caller-owned reusable buffer holding the whole-text stored block index for `S`.
#[derive(Clone, Default)]
pub struct IndexBuf {
  buf: Vec<Words>,
  len: usize,
}

impl IndexBuf {
  /// Creates an empty reusable index buffer.
  pub const fn new() -> Self {
    Self {
      buf: Vec::new(),
      len: 0,
    }
  }

  /// Fills the buffer with the 64-byte mask blocks for `bytes` using `look_64` at `tier`.
  #[inline]
  pub fn fill(&mut self, bytes: &[u8], tier: Tier) {
    let blocks = bytes.len().div_ceil(64);
    if self.buf.len() < blocks {
      self.buf.resize(blocks, [0; 3]);
    }
    self.len = blocks;
    if blocks == 0 {
      return;
    }
    fill_blocks(bytes, &mut self.buf[..blocks], tier);
  }

  /// The filled slice of `[ends, opens, closes]` blocks for the most recent `fill`.
  #[inline]
  pub fn as_slice(&self) -> &[Words] {
    &self.buf[..self.len]
  }
}

/// Fills `out` (length `bytes.len().div_ceil(64)`) using the shared `look_64` kernel.
#[inline]
pub fn fill_blocks(bytes: &[u8], out: &mut [Words], tier: Tier) {
  struct Fill<'a> {
    bytes: &'a [u8],
    out: &'a mut [Words],
  }
  impl WithTier for Fill<'_> {
    type Output = ();

    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) {
      let (chunks, rem) = self.bytes.as_chunks::<64>();
      for (dst, chunk) in self.out.iter_mut().zip(chunks) {
        *dst = look_64(scan, chunk);
      }
      if !rem.is_empty()
        && let Some(last) = self.out.last_mut()
      {
        let mut buf = [b' '; 64];
        buf[..rem.len()].copy_from_slice(rem);
        *last = look_64(scan, &buf);
      }
    }
  }
  tier.dispatch(Fill { bytes, out });
}

/// Standalone non-inlined probe for inspecting the generated assembly of one 64-byte look.
#[inline(never)]
pub fn disasm_look_64_baseline(block: &[u8; 64]) -> Words {
  struct One<'a>(&'a [u8; 64]);
  impl WithTier for One<'_> {
    type Output = Words;

    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) -> Words {
      look_64(scan, self.0)
    }
  }
  Tier::baseline().dispatch(One(block))
}

/// Standalone non-inlined probe for inspecting the generated assembly of `S`'s index loop.
#[inline(never)]
pub fn disasm_fill_blocks_baseline(bytes: &[u8], out: &mut [Words]) {
  fill_blocks(bytes, out, Tier::baseline());
}

// ── block derivation and bracket stepping (shared by every variant)

/// Prefix XOR: bit `i` is the XOR of bits `0..=i` (six shifts).
#[inline(always)]
pub(crate) const fn prefix_xor(mut x: u64) -> u64 {
  x ^= x << 1;
  x ^= x << 2;
  x ^= x << 4;
  x ^= x << 8;
  x ^= x << 16;
  x ^= x << 32;
  x
}

/// Computes `(taken, next_carry)` for backslash runs within a 64-byte block.
#[inline(always)]
pub(crate) const fn escaped(back: u64, carry: u64) -> (u64, u64) {
  #[cfg(feature = "defect_drop_carry")]
  let carry = 0u64;

  let potential = back & !carry;
  let maybe = potential << 1;
  let even = (maybe | ODD).wrapping_sub(potential);
  let code = even ^ ODD;
  let taken = code ^ (back | carry);
  let escape = code & back;

  #[cfg(feature = "defect_drop_carry")]
  return (taken, 0);

  #[cfg(not(feature = "defect_drop_carry"))]
  (taken, escape >> 63)
}

#[derive(Clone, Copy)]
pub(crate) struct Derived {
  pub(crate) quote: u64,
  pub(crate) within: u64,
  pub(crate) opens: u64,
  pub(crate) closes: u64,
  pub(crate) back: u64,
  pub(crate) next_in_string: u64,
  pub(crate) next_carry: u64,
}

/// Derives unescaped quotes, string interiors, and brackets outside strings for one block.
#[inline(always)]
pub(crate) const fn derive(w: Words, keep: u64, in_string: u64, mut carry: u64) -> Derived {
  let e = w[0] & keep;
  let mut o = w[1] & keep;
  let mut c = w[2] & keep;
  let back = e & o;
  let mut quote = e & !o & !c;
  if (back | carry) != 0 {
    let (taken, next_carry) = escaped(back, carry);
    carry = next_carry;
    quote &= !taken;
    o &= !taken;
    c &= !taken;
  }
  let within = prefix_xor(quote) ^ in_string;
  let opens = o & !e & !within;
  #[cfg(feature = "defect_closes_in_string")]
  let closes = c & !e;
  #[cfg(not(feature = "defect_closes_in_string"))]
  let closes = c & !e & !within;
  let next_in_string = ((within as i64) >> 63) as u64;
  Derived {
    quote,
    within,
    opens,
    closes,
    back,
    next_in_string,
    next_carry: carry,
  }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
  On(u32),
  End(usize),
  Deep(usize),
}

/// Scans closing brackets one by one when a block may end the walk or exceed `most`.
#[inline(always)]
pub(crate) fn brackets(mut opens: u64, closes: u64, left: u32, most: u32) -> Step {
  let mut seen = 0u32;
  let mut rest = closes;
  loop {
    let low = rest & rest.wrapping_neg();
    let opens_before = (opens & low.wrapping_sub(1)).count_ones();
    let level = (left + opens_before).wrapping_sub(seen);
    if level > most {
      let drop_count = (most + seen).saturating_sub(left);
      for _ in 0..drop_count {
        opens &= opens.wrapping_sub(1);
      }
      return Step::Deep(opens.trailing_zeros() as usize);
    }
    if low == 0 {
      return Step::On(level);
    }
    seen += 1;
    if level == 1 {
      return Step::End(low.trailing_zeros() as usize);
    }
    rest ^= low;
  }
}

/// Advances bracket depth across one 64-byte block.
#[inline(always)]
pub(crate) fn step(opens: u64, closes: u64, left: u32, most: u32) -> Step {
  #[cfg(feature = "defect_most_plus_one")]
  let most = most.saturating_add(1);

  let o = opens.count_ones();
  let c = closes.count_ones();
  if c < left && left + o <= most {
    return Step::On(left + o - c);
  }
  brackets(opens, closes, left, most)
}

// ── cursor storage / dispatch modes (D, D-known, P, S-place, S-quotes)

/// Strategy determining where 64-byte blocks come from and how short strings are ended.
pub trait Mode: Clone {
  /// Pending state update committed only once a fast-path `text`/`key` succeeds.
  type TextCommit: Copy;

  /// Dispatch tier used when making fresh looks or walking multi-block runs.
  fn tier(&self) -> Tier;

  /// Returns precomputed words for `at` without a dispatch if available (D's kept block or S's
  /// stored block).
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)>;

  /// Whole-text stored blocks for `S`, or `None` for on-demand modes (`D`, `P`).
  fn stored_blocks(&self) -> Option<&[Words]>;

  /// Records the last looked block in `D`; no-op in `P` and `S`.
  fn save_kept(&mut self, words: Words, base: usize);

  /// Fast path for finding the closing quote of a plain text starting at `at`.
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, Self::TextCommit)>;

  /// Commits any sequential quote-cursor update from [`peek_text`](Self::peek_text).
  fn commit_text(&mut self, commit: Self::TextCommit);
}

/// Design `D`: keeps the last looked 64-byte block in the cursor (`Tier::current()`).
#[derive(Clone)]
pub struct Direct {
  words: Words,
  base: usize,
}

impl Direct {
  #[inline(always)]
  pub const fn new() -> Self {
    Self {
      words: [0; 3],
      base: NOWHERE,
    }
  }
}

impl Default for Direct {
  fn default() -> Self {
    Self::new()
  }
}

impl Mode for Direct {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    Tier::current()
  }

  #[inline(always)]
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)> {
    if inside(at, self.base) {
      let shift = (at.wrapping_sub(self.base) & 63) as u32;
      Some((self.words, self.base, u64::MAX << shift))
    } else {
      None
    }
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    None
  }

  #[inline(always)]
  fn save_kept(&mut self, words: Words, base: usize) {
    self.words = words;
    self.base = base;
  }

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    inline::text(bytes, at, limit).map(|end| (end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// Design `D, known CPU`: `D` with `Tier::baseline()` (no runtime dispatch).
#[derive(Clone)]
pub struct DirectKnown {
  words: Words,
  base: usize,
}

impl DirectKnown {
  #[inline(always)]
  pub const fn new() -> Self {
    Self {
      words: [0; 3],
      base: NOWHERE,
    }
  }
}

impl Default for DirectKnown {
  fn default() -> Self {
    Self::new()
  }
}

impl Mode for DirectKnown {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    Tier::baseline()
  }

  #[inline(always)]
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)> {
    if inside(at, self.base) {
      let shift = (at.wrapping_sub(self.base) & 63) as u32;
      Some((self.words, self.base, u64::MAX << shift))
    } else {
      None
    }
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    None
  }

  #[inline(always)]
  fn save_kept(&mut self, words: Words, base: usize) {
    self.words = words;
    self.base = base;
  }

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    inline::text(bytes, at, limit).map(|end| (end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// `D` pinned to an explicit `Tier` (for multi-tier testing and explicit SSE2 evaluation).
#[derive(Clone)]
pub struct DirectTier {
  words: Words,
  base: usize,
  tier: Tier,
}

impl DirectTier {
  #[inline(always)]
  pub const fn new(tier: Tier) -> Self {
    Self {
      words: [0; 3],
      base: NOWHERE,
      tier,
    }
  }
}

impl Mode for DirectTier {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    self.tier
  }

  #[inline(always)]
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)> {
    if inside(at, self.base) {
      let shift = (at.wrapping_sub(self.base) & 63) as u32;
      Some((self.words, self.base, u64::MAX << shift))
    } else {
      None
    }
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    None
  }

  #[inline(always)]
  fn save_kept(&mut self, words: Words, base: usize) {
    self.words = words;
    self.base = base;
  }

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    inline::text(bytes, at, limit).map(|end| (end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// Design `P`: `D` without kept words (zero extra cursor storage; 5-word cursor).
#[derive(Clone, Copy, Default)]
pub struct Plain;

impl Mode for Plain {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    Tier::current()
  }

  #[inline(always)]
  fn try_avail(&self, _at: usize) -> Option<(Words, usize, u64)> {
    None
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    None
  }

  #[inline(always)]
  fn save_kept(&mut self, _words: Words, _base: usize) {}

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    inline::text(bytes, at, limit).map(|end| (end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// `P` pinned to an explicit `Tier` (for multi-tier testing and explicit SSE2 evaluation).
#[derive(Clone, Copy)]
pub struct PlainTier(pub Tier);

impl Mode for PlainTier {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    self.0
  }

  #[inline(always)]
  fn try_avail(&self, _at: usize) -> Option<(Words, usize, u64)> {
    None
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    None
  }

  #[inline(always)]
  fn save_kept(&mut self, _words: Words, _base: usize) {}

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    inline::text(bytes, at, limit).map(|end| (end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// Design `S` (form 1): whole-text stored index, finding each text's end by its place in `ends`.
#[derive(Clone, Copy)]
pub struct StoredPlace<'b> {
  blocks: &'b [Words],
  tier: Tier,
}

impl<'b> StoredPlace<'b> {
  #[inline(always)]
  pub const fn new(blocks: &'b [Words], tier: Tier) -> Self {
    Self { blocks, tier }
  }
}

impl Mode for StoredPlace<'_> {
  type TextCommit = ();

  #[inline(always)]
  fn tier(&self) -> Tier {
    self.tier
  }

  #[inline(always)]
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)> {
    let blk = at >> 6;
    let w = *self.blocks.get(blk)?;
    Some((w, blk << 6, u64::MAX << (at & 63)))
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    Some(self.blocks)
  }

  #[inline(always)]
  fn save_kept(&mut self, _words: Words, _base: usize) {}

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, ())> {
    if *bytes.get(at)? != b'"' {
      return None;
    }
    let start = at + 1;
    let blk = start >> 6;
    let ends = self.blocks.get(blk)?[0];
    let shifted = ends >> (start & 63);
    if shifted == 0 {
      return None;
    }
    let len = shifted.trailing_zeros() as usize;
    let end = start + len;
    (bytes.get(end) == Some(&b'"') && (len as u64) <= u64::from(limit)).then_some((end, ()))
  }

  #[inline(always)]
  fn commit_text(&mut self, (): ()) {}
}

/// Design `S` (form 2): whole-text stored index, consuming `ends` quotes sequentially in order.
#[derive(Clone, Copy)]
pub struct StoredQuotes<'b> {
  blocks: &'b [Words],
  tier: Tier,
  q_blk: usize,
  q_mask: u64,
}

impl<'b> StoredQuotes<'b> {
  #[inline(always)]
  pub const fn new(blocks: &'b [Words], tier: Tier) -> Self {
    let q_mask = if blocks.is_empty() { 0 } else { blocks[0][0] };
    Self {
      blocks,
      tier,
      q_blk: 0,
      q_mask,
    }
  }
}

impl Mode for StoredQuotes<'_> {
  type TextCommit = (usize, u64);

  #[inline(always)]
  fn tier(&self) -> Tier {
    self.tier
  }

  #[inline(always)]
  fn try_avail(&self, at: usize) -> Option<(Words, usize, u64)> {
    let blk = at >> 6;
    let w = *self.blocks.get(blk)?;
    Some((w, blk << 6, u64::MAX << (at & 63)))
  }

  #[inline(always)]
  fn stored_blocks(&self) -> Option<&[Words]> {
    Some(self.blocks)
  }

  #[inline(always)]
  fn save_kept(&mut self, _words: Words, _base: usize) {}

  #[inline(always)]
  fn peek_text(&self, bytes: &[u8], at: usize, limit: u32) -> Option<(usize, (usize, u64))> {
    if *bytes.get(at)? != b'"' {
      return None;
    }
    let start = at + 1;
    // Sequential fast path: the opening quote is the lowest remaining set bit in `q_mask`.
    if self.q_mask != 0 && (self.q_blk << 6) + (self.q_mask.trailing_zeros() as usize) == at {
      let rest = self.q_mask & (self.q_mask - 1);
      if rest != 0 {
        let end = (self.q_blk << 6) + (rest.trailing_zeros() as usize);
        if bytes.get(end) == Some(&b'"') && ((end - start) as u64) <= u64::from(limit) {
          return Some((end, (self.q_blk, rest & (rest - 1))));
        }
      }
      return None;
    }
    // Resync after skipped quotes (`key_is`, `pass`, `find`, escapes) or block boundary crossing.
    let blk = start >> 6;
    let mask = if blk == self.q_blk {
      self.q_mask & (u64::MAX << (start & 63))
    } else {
      self.blocks.get(blk)?[0] & (u64::MAX << (start & 63))
    };
    if mask == 0 {
      return None;
    }
    let end = (blk << 6) + (mask.trailing_zeros() as usize);
    if bytes.get(end) == Some(&b'"') && ((end - start) as u64) <= u64::from(limit) {
      return Some((end, (blk, mask & (mask - 1))));
    }
    None
  }

  #[inline(always)]
  fn commit_text(&mut self, (blk, mask): (usize, u64)) {
    self.q_blk = blk;
    self.q_mask = mask;
  }
}

// ── shared walks (ONE implementation each for D, D-known, P, S-place, S-quotes)

#[inline(always)]
fn close_one_block(
  w: Words,
  keep: u64,
  base: usize,
  in_string: &mut u64,
  carry: &mut u64,
  left: &mut u32,
  most: u32,
) -> ControlFlow<Result<usize>> {
  let d = derive(w, keep, *in_string, *carry);
  match step(d.opens, d.closes, *left, most) {
    Step::End(bit) => ControlFlow::Break(Ok(base + bit + 1)),
    Step::Deep(bit) => ControlFlow::Break(Err(Error::new(ErrorKind::TooDeep, base + bit))),
    Step::On(v) => {
      *in_string = d.next_in_string;
      *carry = d.next_carry;
      *left = v;
      ControlFlow::Continue(())
    }
  }
}

/// Shared container-closing walk (`pass`, `leave`, `finish`) over 64-byte masks.
pub fn close_by_masks<M: Mode>(
  mode: &mut M,
  bytes: &[u8],
  mut p: usize,
  mut left: u32,
  most: u32,
) -> Result<usize> {
  if p >= bytes.len() {
    return Err(exact::end(bytes));
  }
  let mut in_string = 0u64;
  let mut carry = 0u64;

  // Use kept or first stored block without dispatch.
  if let Some((w, base, keep)) = mode.try_avail(p) {
    match close_one_block(w, keep, base, &mut in_string, &mut carry, &mut left, most) {
      ControlFlow::Break(res) => return res,
      ControlFlow::Continue(()) => {
        p = base + 64;
        if p >= bytes.len() {
          return Err(exact::end(bytes));
        }
      }
    }
  }

  struct Walk<'a, M> {
    mode: &'a mut M,
    bytes: &'a [u8],
    p: usize,
    in_string: u64,
    carry: u64,
    left: u32,
    most: u32,
  }

  impl<M: Mode> WithTier for Walk<'_, M> {
    type Output = Result<usize>;

    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) -> Result<usize> {
      let mut p = self.p;
      let mut in_string = self.in_string;
      let mut carry = self.carry;
      let mut left = self.left;
      let mut last: Option<(Words, usize)> = None;
      while p < self.bytes.len() {
        let (w, base, keep) = if let Some(blocks) = self.mode.stored_blocks() {
          let blk = p >> 6;
          (blocks[blk], blk << 6, u64::MAX << (p & 63))
        } else {
          let w = look_at(scan, self.bytes, p);
          last = Some((w, p));
          (w, p, u64::MAX)
        };
        if let ControlFlow::Break(res) = close_one_block(
          w,
          keep,
          base,
          &mut in_string,
          &mut carry,
          &mut left,
          self.most,
        ) {
          if res.is_ok()
            && let Some((lw, lb)) = last
          {
            self.mode.save_kept(lw, lb);
          }
          return res;
        }
        p = base + 64;
      }
      Err(exact::end(self.bytes))
    }
  }

  let tier = mode.tier();
  tier.dispatch(Walk {
    mode,
    bytes,
    p,
    in_string,
    carry,
    left,
    most,
  })
}

enum StringStep {
  Done(Closed),
  Next(usize),
}

#[inline(always)]
fn string_one_block(
  e: u64,
  keep: u64,
  base: usize,
  bytes: &[u8],
  escaped: &mut bool,
) -> Result<StringStep> {
  let mut m = e & keep;
  while m != 0 {
    let q = base + m.trailing_zeros() as usize;
    match exact::byte(bytes, q)? {
      b'"' => {
        return Ok(StringStep::Done(Closed {
          end: q,
          escaped: *escaped,
        }));
      }
      b'\\' => {
        *escaped = true;
        let behind = exact::escape(bytes, q)?;
        if behind - base >= 64 {
          return Ok(StringStep::Next(behind));
        }
        m &= u64::MAX << (behind - base);
      }
      _ => return Err(Error::new(ErrorKind::ControlCharacter, q)),
    }
  }
  Ok(StringStep::Next(base + 64))
}

/// Shared string-closing walk (escapes checked via `exact::escape`) over 64-byte masks.
pub fn string_by_masks<M: Mode>(mode: &mut M, bytes: &[u8], mut p: usize) -> Result<Closed> {
  if p >= bytes.len() {
    return Err(exact::end(bytes));
  }
  let mut escaped = false;

  if let Some((w, base, keep)) = mode.try_avail(p) {
    match string_one_block(w[0], keep, base, bytes, &mut escaped)? {
      StringStep::Done(closed) => return Ok(closed),
      StringStep::Next(next_p) => {
        p = next_p;
        if p >= bytes.len() {
          return Err(exact::end(bytes));
        }
      }
    }
  }

  struct Walk<'a, M> {
    mode: &'a mut M,
    bytes: &'a [u8],
    p: usize,
    escaped: bool,
  }

  impl<M: Mode> WithTier for Walk<'_, M> {
    type Output = Result<Closed>;

    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) -> Result<Closed> {
      let mut p = self.p;
      let mut escaped = self.escaped;
      let mut last: Option<(Words, usize)> = None;
      while p < self.bytes.len() {
        let (w, base, keep) = if let Some(blocks) = self.mode.stored_blocks() {
          let blk = p >> 6;
          (blocks[blk], blk << 6, u64::MAX << (p & 63))
        } else {
          let w = look_at(scan, self.bytes, p);
          last = Some((w, p));
          (w, p, u64::MAX)
        };
        match string_one_block(w[0], keep, base, self.bytes, &mut escaped)? {
          StringStep::Done(closed) => {
            if let Some((lw, lb)) = last {
              self.mode.save_kept(lw, lb);
            }
            return Ok(closed);
          }
          StringStep::Next(next_p) => p = next_p,
        }
      }
      Err(exact::end(self.bytes))
    }
  }

  let tier = mode.tier();
  tier.dispatch(Walk {
    mode,
    bytes,
    p,
    escaped,
  })
}

enum FindStep {
  Found(Option<usize>, usize),
  Next,
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn find_one_block(
  w: Words,
  keep: u64,
  base: usize,
  bytes: &[u8],
  in_string: &mut u64,
  carry: &mut u64,
  left: &mut u32,
  open_at: &mut usize,
  open_back: &mut bool,
  most: u32,
  names: Table<'_>,
  wanted: &mut dyn FnMut(usize) -> bool,
) -> Result<FindStep> {
  let d = derive(w, keep, *in_string, *carry);
  let st = step(d.opens, d.closes, *left, most);
  let before = match st {
    Step::On(_) => u64::MAX,
    Step::End(v) | Step::Deep(v) => (1u64 << v) - 1,
  };
  let mut shut = d.quote & !d.within & before;
  let flat = ((d.opens | d.closes) & before) == 0;
  if *left == 1 || !flat {
    let starts = d.quote & d.within;
    while shut != 0 {
      let low = shut & shut.wrapping_neg();
      shut ^= low;
      let lo_mask = low - 1;
      if !flat {
        let depth_here = (*left + (d.opens & lo_mask).count_ones())
          .wrapping_sub((d.closes & lo_mask).count_ones());
        if depth_here != 1 {
          continue;
        }
      }
      let e = base + low.trailing_zeros() as usize;
      let start = starts & lo_mask;
      let (a, has_back) = if start != 0 {
        let bit = 63 - start.leading_zeros() as usize;
        (base + bit, ((d.back & lo_mask) >> bit) != 0)
      } else {
        (*open_at, *open_back || (d.back & lo_mask) != 0)
      };
      if let Some((num, val)) = exact::known(
        bytes,
        a,
        Closed {
          end: e,
          escaped: has_back,
        },
        names,
      ) && wanted(num)
      {
        return Ok(FindStep::Found(Some(num), val));
      }
    }
  }
  match st {
    Step::End(v) => Ok(FindStep::Found(None, scan::blanks(bytes, base + v + 1))),
    Step::Deep(v) => Err(Error::new(ErrorKind::TooDeep, base + v)),
    Step::On(v) => {
      *left = v;
      if d.next_in_string != 0 {
        let start = d.quote & d.within;
        let close_q = d.quote & !d.within;
        if start != 0 && start.leading_zeros() < close_q.leading_zeros() {
          let bit = 63 - start.leading_zeros() as usize;
          *open_at = base + bit;
          *open_back = (d.back >> bit) != 0;
        } else {
          *open_back |= d.back != 0;
        }
      }
      *in_string = d.next_in_string;
      *carry = d.next_carry;
      Ok(FindStep::Next)
    }
  }
}

/// Shared member-search walk (`find`, after the name under the cursor) over 64-byte masks.
pub fn find_by_masks<M: Mode>(
  mode: &mut M,
  bytes: &[u8],
  mut p: usize,
  most: u32,
  names: Table<'_>,
  wanted: &mut dyn FnMut(usize) -> bool,
) -> Result<(Option<usize>, usize)> {
  if p >= bytes.len() {
    return Err(exact::end(bytes));
  }
  let mut in_string = 0u64;
  let mut carry = 0u64;
  let mut left = 1u32;
  let mut open_at = 0usize;
  let mut open_back = false;

  if let Some((w, base, keep)) = mode.try_avail(p) {
    match find_one_block(
      w,
      keep,
      base,
      bytes,
      &mut in_string,
      &mut carry,
      &mut left,
      &mut open_at,
      &mut open_back,
      most,
      names,
      wanted,
    )? {
      FindStep::Found(num, at) => return Ok((num, at)),
      FindStep::Next => {
        p = base + 64;
        if p >= bytes.len() {
          return Err(exact::end(bytes));
        }
      }
    }
  }

  struct Walk<'a, 't, 'w, M> {
    mode: &'a mut M,
    bytes: &'a [u8],
    p: usize,
    in_string: u64,
    carry: u64,
    left: u32,
    open_at: usize,
    open_back: bool,
    most: u32,
    names: Table<'t>,
    wanted: &'w mut dyn FnMut(usize) -> bool,
  }

  impl<M: Mode> WithTier for Walk<'_, '_, '_, M> {
    type Output = Result<(Option<usize>, usize)>;

    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) -> Result<(Option<usize>, usize)> {
      let mut p = self.p;
      let mut in_string = self.in_string;
      let mut carry = self.carry;
      let mut left = self.left;
      let mut open_at = self.open_at;
      let mut open_back = self.open_back;
      let mut last: Option<(Words, usize)> = None;
      while p < self.bytes.len() {
        let (w, base, keep) = if let Some(blocks) = self.mode.stored_blocks() {
          let blk = p >> 6;
          (blocks[blk], blk << 6, u64::MAX << (p & 63))
        } else {
          let w = look_at(scan, self.bytes, p);
          last = Some((w, p));
          (w, p, u64::MAX)
        };
        match find_one_block(
          w,
          keep,
          base,
          self.bytes,
          &mut in_string,
          &mut carry,
          &mut left,
          &mut open_at,
          &mut open_back,
          self.most,
          self.names,
          self.wanted,
        )? {
          FindStep::Found(num, at) => {
            if let Some((lw, lb)) = last {
              self.mode.save_kept(lw, lb);
            }
            return Ok((num, at));
          }
          FindStep::Next => p = base + 64,
        }
      }
      Err(exact::end(self.bytes))
    }
  }

  let tier = mode.tier();
  tier.dispatch(Walk {
    mode,
    bytes,
    p,
    in_string,
    carry,
    left,
    open_at,
    open_back,
    most,
    names,
    wanted,
  })
}
