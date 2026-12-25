#![forbid(unsafe_code)]

use std::mem::size_of;

use jsonspan as w;
use jsonspan_bench::proto::{
  self, Closes, Cursor, Direct, DirectKnown, DirectTier, Ends, IndexBuf, Limits, Mode, NOWHERE,
  Names, Opens, Plain, PlainTier, StoredPlace, StoredQuotes, Words, close_by_masks, exact_close,
  exact_find_rest, exact_string, inside, look_64, mask_find_rest, string_by_masks,
};
use memspan::{ClassSpec, Scanner, Tier, TierKind, WithTier};

// ── deterministic xorshift64* PRNG

#[derive(Clone)]
struct Rng(u64);

impl Rng {
  fn new(seed: u64) -> Self {
    Self(seed | 1)
  }

  #[inline]
  fn next_u64(&mut self) -> u64 {
    let mut x = self.0;
    x ^= x >> 12;
    x ^= x << 25;
    x ^= x >> 27;
    self.0 = x;
    x.wrapping_mul(0x2545_F491_4F6C_DD1D)
  }

  #[inline]
  fn usize(&mut self, bound: usize) -> usize {
    (self.next_u64() as usize) % bound
  }

  #[inline]
  fn pct(&mut self, threshold: u64) -> bool {
    (self.next_u64() % 100) < threshold
  }
}

fn available_tiers() -> Vec<Tier> {
  let cur = Tier::current();
  let mut tiers = vec![cur];
  for kind in [
    TierKind::Avx2,
    TierKind::Sse2,
    TierKind::Neon,
    TierKind::Scalar,
  ] {
    let t = cur.at_most(kind);
    if !tiers.contains(&t) {
      tiers.push(t);
    }
  }
  tiers
}

fn err_code_w(e: w::Error) -> (u8, usize) {
  let k = match e.kind() {
    w::ErrorKind::UnexpectedEnd => 1,
    w::ErrorKind::UnexpectedByte => 2,
    w::ErrorKind::TrailingContent => 3,
    w::ErrorKind::InvalidNumber => 4,
    w::ErrorKind::ControlCharacter => 5,
    w::ErrorKind::InvalidEscape => 6,
    w::ErrorKind::LoneSurrogate => 7,
    w::ErrorKind::InvalidUtf8 => 8,
    w::ErrorKind::TooDeep => 9,
    w::ErrorKind::WrongKind => 10,
    w::ErrorKind::NotAnInteger => 11,
    w::ErrorKind::OutOfRange => 12,
    w::ErrorKind::TextTooLong => 13,
    w::ErrorKind::NumberTooLong => 14,
    _ => 255,
  };
  (k, e.offset())
}

fn err_code_p(e: proto::Error) -> (u8, usize) {
  let k = match e.kind() {
    proto::ErrorKind::UnexpectedEnd => 1,
    proto::ErrorKind::UnexpectedByte => 2,
    proto::ErrorKind::TrailingContent => 3,
    proto::ErrorKind::InvalidNumber => 4,
    proto::ErrorKind::ControlCharacter => 5,
    proto::ErrorKind::InvalidEscape => 6,
    proto::ErrorKind::LoneSurrogate => 7,
    proto::ErrorKind::InvalidUtf8 => 8,
    proto::ErrorKind::TooDeep => 9,
    proto::ErrorKind::WrongKind => 10,
    proto::ErrorKind::NotAnInteger => 11,
    proto::ErrorKind::OutOfRange => 12,
    proto::ErrorKind::TextTooLong => 13,
    proto::ErrorKind::NumberTooLong => 14,
    _ => 255,
  };
  (k, e.offset())
}

fn kind_code_w(k: w::Kind) -> u8 {
  match k {
    w::Kind::Object => 0,
    w::Kind::Array => 1,
    w::Kind::Text => 2,
    w::Kind::Number => 3,
    w::Kind::Bool => 4,
    w::Kind::Null => 5,
  }
}

fn kind_code_p(k: proto::Kind) -> u8 {
  match k {
    proto::Kind::Object => 0,
    proto::Kind::Array => 1,
    proto::Kind::Text => 2,
    proto::Kind::Number => 3,
    proto::Kind::Bool => 4,
    proto::Kind::Null => 5,
  }
}

fn compare_walks<const N: usize>(
  bytes: &[u8],
  at: usize,
  left: u32,
  most: u32,
  names: &Names<N>,
  tiers: &[Tier],
  idx: &mut IndexBuf,
) {
  let want_close = exact_close(bytes, at, left, most);
  let want_str = exact_string(bytes, at);
  let mut want_heard = Vec::new();
  let want_find = exact_find_rest(bytes, at, most, names, &mut |i| {
    want_heard.push(i);
    true
  });

  for &tier in tiers {
    idx.fill(bytes, tier);

    // D (kept)
    let mut d = DirectTier::new(tier);
    assert_eq!(
      close_by_masks(&mut d, bytes, at, left, most),
      want_close,
      "D close mismatch tier={:?} at={at} left={left} most={most}",
      tier.kind()
    );
    let mut d2 = DirectTier::new(tier);
    assert_eq!(
      string_by_masks(&mut d2, bytes, at),
      want_str,
      "D string mismatch tier={:?} at={at}",
      tier.kind()
    );
    let mut d3 = DirectTier::new(tier);
    let mut heard = Vec::new();
    let got_find = mask_find_rest(&mut d3, bytes, at, most, names, &mut |i| {
      heard.push(i);
      true
    });
    assert_eq!(
      got_find,
      want_find,
      "D find mismatch tier={:?} at={at} most={most}",
      tier.kind()
    );
    assert_eq!(heard, want_heard, "D find heard mismatch");

    // P (fresh)
    let mut p = PlainTier(tier);
    assert_eq!(
      close_by_masks(&mut p, bytes, at, left, most),
      want_close,
      "P close mismatch tier={:?}",
      tier.kind()
    );
    assert_eq!(
      string_by_masks(&mut p, bytes, at),
      want_str,
      "P string mismatch tier={:?}",
      tier.kind()
    );
    heard.clear();
    let got_find_p = mask_find_rest(&mut p, bytes, at, most, names, &mut |i| {
      heard.push(i);
      true
    });
    assert_eq!(got_find_p, want_find, "P find mismatch");
    assert_eq!(heard, want_heard, "P find heard mismatch");

    // S (stored)
    let mut s = StoredPlace::new(idx.as_slice(), tier);
    assert_eq!(
      close_by_masks(&mut s, bytes, at, left, most),
      want_close,
      "S close mismatch tier={:?}",
      tier.kind()
    );
    assert_eq!(
      string_by_masks(&mut s, bytes, at),
      want_str,
      "S string mismatch tier={:?}",
      tier.kind()
    );
    heard.clear();
    let got_find_s = mask_find_rest(&mut s, bytes, at, most, names, &mut |i| {
      heard.push(i);
      true
    });
    assert_eq!(got_find_s, want_find, "S find mismatch");
    assert_eq!(heard, want_heard, "S find heard mismatch");
  }
}

#[test]
fn cursor_sizes_classes_and_nowhere_sentinel() {
  #[cfg(target_pointer_width = "64")]
  {
    assert_eq!(size_of::<w::Cursor<'_>>(), 40);
    assert_eq!(size_of::<Cursor<'_, Plain>>(), 40);
    assert_eq!(size_of::<Cursor<'_, Direct>>(), 72);
    assert_eq!(size_of::<Cursor<'_, DirectKnown>>(), 72);
  }

  // Truth table of §3.1 for all 256 byte values.
  for b in 0u8..=255 {
    let e = Ends::CLASS.contains(b);
    let o = Opens::CLASS.contains(b);
    let c = Closes::CLASS.contains(b);
    let expected = match b {
      b'"' => (true, false, false),
      b'\\' => (true, true, false),
      0x00..=0x1F => (true, false, true),
      b'{' | b'[' => (false, true, false),
      b'}' | b']' => (false, false, true),
      _ => (false, false, false),
    };
    assert_eq!((e, o, c), expected, "byte {b:#04x}");
  }

  // Cross-tier kernel parity for every byte at every position.
  let tiers = available_tiers();
  struct Probe<'a>(&'a [u8; 64]);
  impl WithTier for Probe<'_> {
    type Output = Words;
    #[inline(always)]
    fn call<S: Scanner>(self, scan: S) -> Words {
      look_64(scan, self.0)
    }
  }
  for start in (0usize..256).step_by(17) {
    let mut blk = [0u8; 64];
    for (i, slot) in blk.iter_mut().enumerate() {
      *slot = ((start + i) & 0xFF) as u8;
    }
    let base = Tier::scalar().dispatch(Probe(&blk));
    for &t in &tiers {
      assert_eq!(t.dispatch(Probe(&blk)), base, "tier={:?}", t.kind());
    }
  }

  // NOWHERE sentinel must never match any valid offset.
  let mut rng = Rng::new(0x1234_5678);
  for at in 0..300 {
    assert!(!inside(at, NOWHERE), "at={at}");
  }
  for k in 0..300 {
    assert!(!inside(NOWHERE - 1 - k, NOWHERE));
  }
  for _ in 0..1000 {
    let at = (rng.next_u64() as usize) % NOWHERE;
    assert!(!inside(at, NOWHERE));
  }
}

#[test]
fn short_strings_over_block_edge() {
  static TABLE: Names<2> = Names::new(["a", "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"]).unwrap();
  const ALPH: [u8; 9] = [b'"', b'\\', b'{', b'[', b'}', b']', b',', b'0', 0x01];
  const TAIL: &[u8] = b"\":1,\"a\":2}]]}}";

  let tiers = available_tiers();
  let mut idx = IndexBuf::new();
  let mut buf = [b'x'; 192];
  let mut rng = Rng::new(0x5EED_ED6E);

  // Every string of length 1..=5 over the 9-byte alphabet laid over every cut of the 64-byte edge
  // in a 192-byte text (390,276 placements total).
  let mut count = 0usize;
  for len in 1..=5usize {
    let total = 9usize.pow(len as u32);
    for mut code in 0..total {
      let mut combo = [0u8; 5];
      for slot in &mut combo[..len] {
        *slot = ALPH[code % 9];
        code /= 9;
      }
      for cut in 0..=len {
        let pos = 64 - cut;
        buf.fill(b'x');
        buf[pos..pos + len].copy_from_slice(&combo[..len]);
        buf[pos + len..pos + len + TAIL.len()].copy_from_slice(TAIL);
        let left = 1 + (len as u32 & 1);
        let most = match count % 3 {
          0 => 2,
          1 => 3,
          _ => 64,
        };
        let tier_slice = if len <= 4 {
          &tiers[..]
        } else {
          let ti = rng.usize(tiers.len());
          &tiers[ti..=ti]
        };
        compare_walks(&buf, 0, left, most, &TABLE, tier_slice, &mut idx);
        count += 1;
      }
    }
  }
  assert_eq!(count, 390_276);

  // Escape & escape-fault sequences across the 64-byte edge.
  let escapes: &[&[u8]] = &[
    b"\\\"",
    b"\\\\",
    b"\\/",
    b"\\n",
    b"\\u0022",
    b"\\u005C",
    b"\\ud83d\\ude00",
    b"\\uDBFF\\uDFFF",
    b"\\x",
    b"\\u12\"4",
    b"\\ud83d",
    b"\\ud83d\\n",
    b"\\ud83d\\u0041",
    b"\\ude00",
    b"\\ud83d\\ud83d",
    b"\\u",
    b"\\ud83d\\u",
    b"\\ud83d\\ude0",
    b"\\ud83d\\ude\"0",
    b"\x1f",
    b"\\",
  ];
  let mores: &[&[u8]] = &[b"", b"\\\"", b"\\\\", b"\"", b"\\\\\\\""];
  let ends: &[&[u8]] = &[b"\"", b"x\"", b""];
  let mut scratch = Vec::with_capacity(256);
  for &esc in escapes {
    for lead in 45..=66 {
      for &more in mores {
        for &end in ends {
          scratch.clear();
          scratch.resize(lead, b'x');
          scratch.extend_from_slice(esc);
          scratch.extend_from_slice(more);
          scratch.extend_from_slice(end);
          compare_walks(&scratch, 0, 1, 64, &TABLE, &tiers, &mut idx);
        }
      }
    }
  }
}

#[test]
fn backslash_runs_over_block_edge() {
  static TABLE: Names<2> = Names::new(["a", "b"]).unwrap();
  let tiers = available_tiers();
  let mut idx = IndexBuf::new();
  let tails: &[&[u8]] = &[b"\"]", b"\"x]", b"\"\\]", b"\":1,\"a\":2}]]"];
  let mut buf = Vec::with_capacity(320);

  // Every run of 0..=130 backslashes at every place of a block edge (0..=64), with a quote behind.
  for run in 0..=130usize {
    for lead in 0..=64usize {
      for &tail in tails {
        buf.clear();
        buf.push(b'"');
        buf.resize(1 + lead, b'x');
        buf.resize(1 + lead + run, b'\\');
        buf.extend_from_slice(tail);
        buf.extend_from_slice(b"\"]]]");
        buf.resize(buf.len() + 64, b'x');
        let left = 1 + (run as u32 & 1);
        compare_walks(&buf, 0, left, 64, &TABLE, &tiers, &mut idx);
      }
    }
  }
}

#[test]
fn kept_block_boundaries_and_targeted_defects() {
  static TABLE: Names<2> = Names::new(["a", "b"]).unwrap();
  let tiers = available_tiers();
  let mut idx = IndexBuf::new();

  // 1. Backslash carry across bit 63 -> bit 64 (kills defect_drop_carry).
  for lead in 60..=66 {
    let mut s = String::from("\"");
    for _ in 0..lead {
      s.push('x');
    }
    s.push_str("\\\"}]\"]}");
    compare_walks(s.as_bytes(), 0, 1, 64, &TABLE, &tiers, &mut idx);
  }

  // 2. Depth boundary `most` exact (kills defect_most_plus_one).
  for lead in 0..=66 {
    for room in 0..=4u32 {
      let mut s = String::new();
      for _ in 0..lead {
        s.push('x');
      }
      for _ in 0..=room {
        s.push('[');
      }
      for _ in 0..=room + 2 {
        s.push(']');
      }
      compare_walks(s.as_bytes(), 0, 1, 1 + room, &TABLE, &tiers, &mut idx);
    }
  }

  // 3. Closing bracket inside a string (kills defect_closes_in_string).
  for text in [
    r#"["}"]"#,
    r#"["]"]"#,
    r#"{"a":"}","b":1}"#,
    r#"{"a":"]]]","b":"}}}","c":1}"#,
  ] {
    compare_walks(text.as_bytes(), 1, 1, 64, &TABLE, &tiers, &mut idx);
  }

  // 4. Kept words queried right at base+63, base+64, base+65 (kills defect_kept_outside).
  let mut arr = String::from("[");
  // Element 0: an array whose closing bracket lands right at offset 63 (`base = 2` or `base = 1`).
  // Test every exact length around 64 so `at == base + 64` is guaranteed to happen on the second `pass`.
  for pad in 50..=70 {
    arr.clear();
    arr.push('[');
    arr.push('[');
    for _ in 0..pad {
      arr.push('0');
      arr.push(',');
    }
    arr.push_str("0],[1,2,3],{\"a\":4}]");
    let bytes = arr.as_bytes();
    for &tier in &tiers {
      let mut cw = w::Cursor::new(&arr, w::Limits::new());
      let mut cd = Cursor::new_direct_tier(&arr, Limits::new(), tier);
      let mut cp = Cursor::new_plain_tier(&arr, Limits::new(), tier);
      idx.fill(bytes, tier);
      let mut csp = Cursor::with_stored_place(&arr, idx.as_slice(), Limits::new(), tier);
      let mut csq = Cursor::with_stored_quotes(&arr, idx.as_slice(), Limits::new(), tier);

      assert_eq!(cw.enter_array().unwrap(), true);
      assert_eq!(cd.enter_array().unwrap(), true);
      assert_eq!(cp.enter_array().unwrap(), true);
      assert_eq!(csp.enter_array().unwrap(), true);
      assert_eq!(csq.enter_array().unwrap(), true);

      // Pass over element 0, element 1, element 2 sequentially reusing kept block.
      for step_i in 0..3 {
        cw.pass().unwrap();
        cd.pass().unwrap();
        cp.pass().unwrap();
        csp.pass().unwrap();
        csq.pass().unwrap();
        assert_eq!(cd.at(), cw.at(), "pad={pad} step={step_i} D");
        assert_eq!(cp.at(), cw.at(), "pad={pad} step={step_i} P");
        assert_eq!(csp.at(), cw.at(), "pad={pad} step={step_i} S-place");
        assert_eq!(csq.at(), cw.at(), "pad={pad} step={step_i} S-quotes");
        let mw = cw.next_element().unwrap();
        assert_eq!(cd.next_element().unwrap(), mw);
        assert_eq!(cp.next_element().unwrap(), mw);
        assert_eq!(csp.next_element().unwrap(), mw);
        assert_eq!(csq.next_element().unwrap(), mw);
      }
      assert_eq!(cd.end().is_ok(), cw.end().is_ok());
      assert_eq!(cp.end().is_ok(), cw.end().is_ok());
      assert_eq!(csp.end().is_ok(), cw.end().is_ok());
      assert_eq!(csq.end().is_ok(), cw.end().is_ok());

      // Also direct `close_by_masks` reusing one `DirectTier` across `at = 0` then `at = 64`!
      let mut kept = DirectTier::new(tier);
      let mut big = [b'x'; 192];
      big[10] = b']';
      big[75] = b']';
      assert_eq!(close_by_masks(&mut kept, &big, 0, 1, 64), Ok(11));
      assert_eq!(
        close_by_masks(&mut kept, &big, 64, 1, 64),
        exact_close(&big, 64, 1, 64),
        "kept reuse at base+64 must not read previous block!"
      );
    }
  }
}

// ── random JSON / broken / soup generator for 2,000,000 random texts

const POOL_KEYS: &[&str] = &[
  "a",
  "b",
  "mm",
  "mean",
  "first",
  "sensor",
  "rainfall24",
  "k",
  "means",
  "nowhere",
  "",
  "x",
  "m\\u0065an",
  "\\/",
  "alpha",
  "beta",
];

fn gen_value(rng: &mut Rng, out: &mut String, depth: u32) {
  let pick = if depth >= 4 {
    rng.usize(6)
  } else {
    rng.usize(10)
  };
  match pick {
    0 => out.push_str("null"),
    1 => out.push_str(if rng.pct(50) { "true" } else { "false" }),
    2 => {
      if rng.pct(20) {
        out.push('-');
      }
      let n = rng.next_u64() % 100_000;
      use std::fmt::Write;
      let _ = write!(out, "{n}");
      if rng.pct(35) {
        let _ = write!(out, ".{}", rng.next_u64() % 10_000);
      }
    }
    3..=5 => gen_string(rng, out),
    6 | 7 => gen_array(rng, out, depth + 1),
    _ => gen_object(rng, out, depth + 1),
  }
}

fn gen_string(rng: &mut Rng, out: &mut String) {
  out.push('"');
  let mode = rng.usize(10);
  match mode {
    0 => {}
    1 => out.push_str("abc"),
    2 => out.push_str("a\\\"b\\\\c\\/d\\n"),
    3 => out.push_str("m\\u0065an"),
    4 => out.push_str("hello\\ud83d\\ude00world"),
    5 => {
      // Long plain text > 64 bytes (exercises string_by_masks on D/P!).
      let len = 65 + rng.usize(140);
      for _ in 0..len {
        out.push((b'a' + (rng.next_u64() % 26) as u8) as char);
      }
      if rng.pct(40) {
        out.push_str("\\\"tail");
      }
    }
    _ => {
      let len = rng.usize(24);
      for _ in 0..len {
        let ch = match rng.usize(20) {
          0 => '{',
          1 => '}',
          2 => '[',
          3 => ']',
          4 => ',',
          5 => ':',
          _ => (b'a' + (rng.next_u64() % 26) as u8) as char,
        };
        out.push(ch);
      }
    }
  }
  out.push('"');
}

fn gen_ws(rng: &mut Rng, out: &mut String) {
  match rng.usize(10) {
    0 => out.push(' '),
    1 => out.push_str("  \t\n"),
    _ => {}
  }
}

fn gen_array(rng: &mut Rng, out: &mut String, depth: u32) {
  out.push('[');
  let len = rng.usize(5);
  for i in 0..len {
    if i > 0 {
      out.push(',');
      gen_ws(rng, out);
    }
    gen_value(rng, out, depth);
  }
  out.push(']');
}

fn gen_object(rng: &mut Rng, out: &mut String, depth: u32) {
  out.push('{');
  let len = rng.usize(6);
  for i in 0..len {
    if i > 0 {
      out.push(',');
      gen_ws(rng, out);
    }
    out.push('"');
    out.push_str(POOL_KEYS[rng.usize(POOL_KEYS.len())]);
    out.push('"');
    gen_ws(rng, out);
    out.push(':');
    gen_ws(rng, out);
    gen_value(rng, out, depth);
  }
  out.push('}');
}

fn mutate_broken(rng: &mut Rng, s: &mut String) {
  let bytes = s.as_bytes();
  if bytes.is_empty() {
    return;
  }
  let mut out = bytes.to_vec();
  let kind = rng.usize(6);
  match kind {
    0 => {
      // Truncate
      let n = rng.usize(out.len());
      out.truncate(n);
    }
    1 => {
      // Replace one byte with a structural/control/escape byte
      let pos = rng.usize(out.len());
      const BAD: [u8; 10] = [b'"', b'\\', b'{', b'[', b'}', b']', b',', b':', 0x01, b'x'];
      out[pos] = BAD[rng.usize(BAD.len())];
    }
    2 => {
      // Delete one byte
      let pos = rng.usize(out.len());
      out.remove(pos);
    }
    3 => {
      // Insert backslash or quote
      let pos = rng.usize(out.len());
      out.insert(pos, if rng.pct(50) { b'\\' } else { b'"' });
    }
    4 => {
      // Append trailing garbage
      out.extend_from_slice(b" ]}");
    }
    _ => {
      // Deep bracket prefix
      let d = 2 + rng.usize(8);
      let mut v = vec![b'['; d];
      v.extend_from_slice(&out);
      out = v;
    }
  }
  *s = String::from_utf8(out).unwrap_or_default();
}

fn gen_soup(rng: &mut Rng, out: &mut String) {
  const TOKENS: &[&str] = &[
    "{", "}", "[", "]", "\"", "\\", "\\\"", "\\\\", ",", ":", "0", "a", " ", "\x01", "true",
    "null", "\"a\":",
  ];
  let n = 1 + rng.usize(32);
  for _ in 0..n {
    out.push_str(TOKENS[rng.usize(TOKENS.len())]);
  }
}

fn gen_text(rng: &mut Rng, out: &mut String, force_object: bool) {
  out.clear();
  let roll = rng.usize(100);
  if force_object {
    if roll < 70 {
      gen_object(rng, out, 0);
    } else if roll < 92 {
      gen_object(rng, out, 0);
      mutate_broken(rng, out);
    } else {
      out.push('{');
      gen_soup(rng, out);
    }
  } else if roll < 50 {
    gen_value(rng, out, 0);
  } else if roll < 90 {
    gen_value(rng, out, 0);
    mutate_broken(rng, out);
  } else {
    gen_soup(rng, out);
  }
}

// Macro to execute one identical cursor operation on W and on one proto Cursor<M>, asserting exact
// parity of answer, error kind+offset, `at()`, `depth()`, and non-mutation on error.
fn check_step_value<M: Mode>(
  rng_roll: usize,
  cw: &mut w::Cursor<'_>,
  cp: &mut Cursor<'_, M>,
  stack: &mut Vec<bool>,
) -> bool {
  let before_w = (cw.at(), cw.depth());
  let before_p = (cp.at(), cp.depth());
  assert_eq!(before_p, before_w);

  let kw = cw.kind();
  let kp = cp.kind();
  assert_eq!(
    kp.map(kind_code_p).map_err(err_code_p),
    kw.map(kind_code_w).map_err(err_code_w),
    "kind mismatch"
  );
  let Ok(k) = kw else {
    return false;
  };

  if rng_roll < 30 {
    let rw = cw.pass();
    let rp = cp.pass();
    assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "pass");
    if rw.is_err() {
      assert_eq!((cp.at(), cp.depth()), before_p, "pass moved on err");
      return false;
    }
    assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()), "pass pos");
    return false;
  }

  match k {
    w::Kind::Object => {
      let rw = cw.enter_object();
      let rp = cp.enter_object();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "enter_obj");
      if let Ok(more) = rw {
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        if more {
          stack.push(true);
          return true;
        }
      } else {
        assert_eq!((cp.at(), cp.depth()), before_p);
      }
      false
    }
    w::Kind::Array => {
      let rw = cw.enter_array();
      let rp = cp.enter_array();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "enter_arr");
      if let Ok(more) = rw {
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        if more {
          stack.push(false);
          return true;
        }
      } else {
        assert_eq!((cp.at(), cp.depth()), before_p);
      }
      false
    }
    w::Kind::Text => {
      let rw = cw.text();
      let rp = cp.text();
      match (rw, rp) {
        (Ok(tw), Ok(tp)) => {
          assert_eq!(tp.raw(), tw.raw());
          assert_eq!(tp.offset(), tw.offset());
          assert_eq!(tp.is_escaped(), tw.is_escaped());
          assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        }
        (Err(ew), Err(ep)) => {
          assert_eq!(err_code_p(ep), err_code_w(ew), "text err");
          assert_eq!((cp.at(), cp.depth()), before_p);
        }
        (rw, rp) => panic!("text mismatch: W={rw:?} P={rp:?}"),
      }
      false
    }
    w::Kind::Number => {
      let rw = cw.number();
      let rp = cp.number();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "number");
      assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      false
    }
    w::Kind::Bool => {
      let rw = cw.bool();
      let rp = cp.bool();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "bool");
      assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      false
    }
    w::Kind::Null => {
      let rw = cw.null();
      let rp = cp.null();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "null");
      assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      false
    }
  }
}

fn drive_pair<M: Mode>(
  seed: u64,
  text: &str,
  depth_limit: u32,
  text_limit: u32,
  mut cp: Cursor<'_, M>,
  w_names: &w::Names<4>,
  p_names: &Names<4>,
) {
  let mut rng = Rng::new(seed);
  let w_lim = w::Limits::new()
    .with_depth(depth_limit)
    .with_text(text_limit);
  let mut cw = w::Cursor::new(text, w_lim);
  let mut stack: Vec<bool> = Vec::new();

  let roll0 = rng.usize(100);
  let mut opened = check_step_value(roll0, &mut cw, &mut cp, &mut stack);
  let mut steps = 0usize;
  while !stack.is_empty() && steps < 64 {
    steps += 1;
    let obj = *stack.last().unwrap();
    let x = rng.usize(100);
    let before_p = (cp.at(), cp.depth());
    if x < 5 {
      let rw = cw.finish();
      let rp = cp.finish();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "finish");
      if rw.is_err() {
        assert_eq!((cp.at(), cp.depth()), before_p);
      } else {
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      }
      return;
    } else if x < 14 {
      let rw = cw.leave();
      let rp = cp.leave();
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "leave");
      if rw.is_err() {
        assert_eq!((cp.at(), cp.depth()), before_p);
        return;
      }
      assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      stack.pop();
      opened = false;
    } else if obj {
      if x < 38 {
        let mask = rng.next_u64() | 1;
        let mut hw = Vec::new();
        let mut hp = Vec::new();
        let rw = cw.find(w_names, |i| {
          hw.push(i);
          (mask >> i) & 1 == 1
        });
        let rp = cp.find(p_names, |i| {
          hp.push(i);
          (mask >> i) & 1 == 1
        });
        assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "find");
        assert_eq!(hp, hw, "find heard");
        if rw.is_err() {
          assert_eq!((cp.at(), cp.depth()), before_p);
          return;
        }
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        match rw.unwrap() {
          None => {
            stack.pop();
            opened = false;
          }
          Some(_) => {
            let r = rng.usize(100);
            opened = check_step_value(r, &mut cw, &mut cp, &mut stack);
          }
        }
      } else {
        let rw = cw.key();
        let rp = cp.key();
        match (rw, rp) {
          (Ok(tw), Ok(tp)) => {
            assert_eq!(tp.raw(), tw.raw());
            assert_eq!(tp.is_escaped(), tw.is_escaped());
            assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
          }
          (Err(ew), Err(ep)) => {
            assert_eq!(err_code_p(ep), err_code_w(ew), "key");
            assert_eq!((cp.at(), cp.depth()), before_p);
            return;
          }
          (rw, rp) => panic!("key mismatch W={rw:?} P={rp:?}"),
        }
        let r = rng.usize(100);
        opened = check_step_value(r, &mut cw, &mut cp, &mut stack);
      }
    } else {
      let r = rng.usize(100);
      opened = check_step_value(r, &mut cw, &mut cp, &mut stack);
    }

    while !opened && !stack.is_empty() {
      let obj_top = *stack.last().unwrap();
      let before_p = (cp.at(), cp.depth());
      if rng.pct(6) {
        let rw = cw.leave();
        let rp = cp.leave();
        assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "leave2");
        if rw.is_err() {
          assert_eq!((cp.at(), cp.depth()), before_p);
          return;
        }
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        stack.pop();
      } else {
        let (rw, rp) = if obj_top {
          (cw.next_member(), cp.next_member())
        } else {
          (cw.next_element(), cp.next_element())
        };
        assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "next");
        if rw.is_err() {
          assert_eq!((cp.at(), cp.depth()), before_p);
          return;
        }
        assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
        if rw.unwrap() {
          break;
        }
        stack.pop();
      }
    }
  }
  let rw = cw.finish();
  let rp = cp.finish();
  assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "end finish");
  assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
}

#[test]
fn two_million_random_accept_and_find() {
  static W_NAMES: w::Names<4> = w::Names::new(["first", "mean", "sensor", "rainfall24"]).unwrap();
  static P_NAMES: Names<4> = Names::new(["first", "mean", "sensor", "rainfall24"]).unwrap();
  static W_FIND: w::Names<8> =
    w::Names::new(["a", "mm", "mean", "first", "sensor", "rainfall24", "k", ""]).unwrap();
  static P_FIND: Names<8> =
    Names::new(["a", "mm", "mean", "first", "sensor", "rainfall24", "k", ""]).unwrap();

  const DEPTHS: [u32; 7] = [1, 2, 3, 5, 30, 64, 1024];
  const TEXT_LIMS: [u32; 4] = [u32::MAX, u32::MAX, 16, 64];

  let tiers = available_tiers();
  let mut rng = Rng::new(0xA11_2026_1225);
  let mut text = String::with_capacity(512);
  let mut idx = IndexBuf::new();

  // Part A: 1,000,000 random texts driven as check_accept.py across D, P, S-place, S-quotes vs W.
  for i in 0..1_000_000usize {
    gen_text(&mut rng, &mut text, false);
    let depth_limit = DEPTHS[rng.usize(DEPTHS.len())];
    let text_limit = TEXT_LIMS[rng.usize(TEXT_LIMS.len())];
    let tier = tiers[i % tiers.len()];
    let p_lim = Limits::new().with_depth(depth_limit).with_text(text_limit);
    let drive_seed = rng.next_u64();

    // Rotate D, P, S-place, S-quotes so every mode gets 250k+ full differential drives (and all 4
    // run on the first 20k cases!).
    let all_four = i < 20_000;
    if all_four || (i & 3) == 0 {
      drive_pair(
        drive_seed,
        &text,
        depth_limit,
        text_limit,
        Cursor::new_direct_tier(&text, p_lim, tier),
        &W_NAMES,
        &P_NAMES,
      );
    }
    if all_four || (i & 3) == 1 {
      drive_pair(
        drive_seed,
        &text,
        depth_limit,
        text_limit,
        Cursor::new_plain_tier(&text, p_lim, tier),
        &W_NAMES,
        &P_NAMES,
      );
    }
    if all_four || (i & 3) == 2 || (i & 3) == 3 {
      idx.fill(text.as_bytes(), tier);
      if all_four || (i & 3) == 2 {
        drive_pair(
          drive_seed,
          &text,
          depth_limit,
          text_limit,
          Cursor::with_stored_place(&text, idx.as_slice(), p_lim, tier),
          &W_NAMES,
          &P_NAMES,
        );
      }
      if all_four || (i & 3) == 3 {
        drive_pair(
          drive_seed,
          &text,
          depth_limit,
          text_limit,
          Cursor::with_stored_quotes(&text, idx.as_slice(), p_lim, tier),
          &W_NAMES,
          &P_NAMES,
        );
      }
    }
  }

  // Part B: 1,000,000 random objects driven as check_find.py across D, P, S-place, S-quotes vs W.
  for i in 0..1_000_000usize {
    gen_text(&mut rng, &mut text, true);
    let depth_limit = DEPTHS[rng.usize(DEPTHS.len())];
    let tier = tiers[i % tiers.len()];
    let mask = rng.next_u64() & 0xFF;
    let w_lim = w::Limits::new().with_depth(depth_limit);
    let p_lim = Limits::new().with_depth(depth_limit);

    let mut cw = w::Cursor::new(&text, w_lim);
    let enter_w = cw.enter_object();
    let mut cd = Cursor::new_direct_tier(&text, p_lim, tier);
    let mut cp = Cursor::new_plain_tier(&text, p_lim, tier);
    idx.fill(text.as_bytes(), tier);
    let mut csp = Cursor::with_stored_place(&text, idx.as_slice(), p_lim, tier);
    let mut csq = Cursor::with_stored_quotes(&text, idx.as_slice(), p_lim, tier);

    assert_eq!(
      cd.enter_object().map_err(err_code_p),
      enter_w.map_err(err_code_w)
    );
    assert_eq!(
      cp.enter_object().map_err(err_code_p),
      enter_w.map_err(err_code_w)
    );
    assert_eq!(
      csp.enter_object().map_err(err_code_p),
      enter_w.map_err(err_code_w)
    );
    assert_eq!(
      csq.enter_object().map_err(err_code_p),
      enter_w.map_err(err_code_w)
    );

    if !matches!(enter_w, Ok(true)) {
      continue;
    }

    let mut rem = mask;
    let mut guard = 0usize;
    while guard < 16 {
      guard += 1;
      let mut hw = Vec::new();
      let mut hd = Vec::new();
      let mut hp = Vec::new();
      let mut hsp = Vec::new();
      let mut hsq = Vec::new();
      let rw = cw.find(&W_FIND, |idx_n| {
        hw.push(idx_n);
        (rem >> idx_n) & 1 == 1
      });
      let rd = cd.find(&P_FIND, |idx_n| {
        hd.push(idx_n);
        (rem >> idx_n) & 1 == 1
      });
      let rp = cp.find(&P_FIND, |idx_n| {
        hp.push(idx_n);
        (rem >> idx_n) & 1 == 1
      });
      let rsp = csp.find(&P_FIND, |idx_n| {
        hsp.push(idx_n);
        (rem >> idx_n) & 1 == 1
      });
      let rsq = csq.find(&P_FIND, |idx_n| {
        hsq.push(idx_n);
        (rem >> idx_n) & 1 == 1
      });

      assert_eq!(rd.map_err(err_code_p), rw.map_err(err_code_w), "find D");
      assert_eq!(rp.map_err(err_code_p), rw.map_err(err_code_w), "find P");
      assert_eq!(
        rsp.map_err(err_code_p),
        rw.map_err(err_code_w),
        "find S-place"
      );
      assert_eq!(
        rsq.map_err(err_code_p),
        rw.map_err(err_code_w),
        "find S-quotes"
      );
      assert_eq!(hd, hw, "find heard D");
      assert_eq!(hp, hw, "find heard P");
      assert_eq!(hsp, hw, "find heard S-place");
      assert_eq!(hsq, hw, "find heard S-quotes");
      assert_eq!((cd.at(), cd.depth()), (cw.at(), cw.depth()));
      assert_eq!((cp.at(), cp.depth()), (cw.at(), cw.depth()));
      assert_eq!((csp.at(), csp.depth()), (cw.at(), cw.depth()));
      assert_eq!((csq.at(), csq.depth()), (cw.at(), cw.depth()));

      let Ok(Some(found)) = rw else {
        break;
      };
      rem &= !(1u64 << found);
      let pw = cw.pass();
      assert_eq!(cd.pass().map_err(err_code_p), pw.map_err(err_code_w));
      assert_eq!(cp.pass().map_err(err_code_p), pw.map_err(err_code_w));
      assert_eq!(csp.pass().map_err(err_code_p), pw.map_err(err_code_w));
      assert_eq!(csq.pass().map_err(err_code_p), pw.map_err(err_code_w));
      if pw.is_err() {
        break;
      }
      let nw = cw.next_member();
      assert_eq!(cd.next_member().map_err(err_code_p), nw.map_err(err_code_w));
      assert_eq!(cp.next_member().map_err(err_code_p), nw.map_err(err_code_w));
      assert_eq!(
        csp.next_member().map_err(err_code_p),
        nw.map_err(err_code_w)
      );
      assert_eq!(
        csq.next_member().map_err(err_code_p),
        nw.map_err(err_code_w)
      );
      if !matches!(nw, Ok(true)) {
        break;
      }
    }
  }
}
