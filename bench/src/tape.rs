//! Tape reader over `jsonspan::Cursor` matching `graphql_proto::json::read`:
//! same entries, same decoded arena, same O(k log k) duplicate-key check on object close.

use jsonspan::{Cursor, Error, Kind, Limits, Piece};

use crate::common::{CheckHasher, fold_str, mix_u64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapeError {
  Json(Error),
  DuplicateKey(usize),
}

impl From<Error> for TapeError {
  #[inline]
  fn from(e: Error) -> Self {
    Self::Json(e)
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoTapeError {
  Json(jsonspan_bench::proto::Error),
  DuplicateKey(usize),
}

impl From<jsonspan_bench::proto::Error> for ProtoTapeError {
  #[inline]
  fn from(e: jsonspan_bench::proto::Error) -> Self {
    Self::Json(e)
  }
}

#[derive(Debug, Clone, Copy)]
struct Span {
  start: usize,
  end: usize,
}

#[derive(Debug, Clone, Copy)]
struct Extent {
  end: usize,
  len: usize,
}

#[derive(Debug, Clone, Copy)]
enum Entry {
  Null,
  Bool(bool),
  Number(Span),
  String(Span),
  Array(Extent),
  Object(Extent),
}

struct Frame {
  entry: usize,
  len: usize,
  object: bool,
  names: usize,
}

#[derive(Clone, Copy)]
struct Name {
  span: Span,
  at: usize,
}

#[derive(Debug, Clone)]
pub struct Tape {
  entries: Vec<Entry>,
  arena: String,
}

impl Tape {
  #[inline]
  fn after(&self, index: usize) -> usize {
    match self.entries[index] {
      Entry::Array(e) | Entry::Object(e) => e.end,
      Entry::Null | Entry::Bool(_) | Entry::Number(_) | Entry::String(_) => index + 1,
    }
  }

  #[inline]
  fn text(&self, span: Span) -> &str {
    &self.arena[span.start..span.end]
  }

  /// Lightweight O(1) root fold matching `fold_smear_tape`.
  pub fn fast_fold(&self) -> u64 {
    let mut acc = 0u64;
    match self.entries[0] {
      Entry::Null => mix_u64(acc, 1),
      Entry::Bool(b) => mix_u64(acc, 2 + u64::from(b)),
      Entry::Number(s) => fold_str(mix_u64(acc, 4), self.text(s)),
      Entry::String(s) => fold_str(mix_u64(acc, 5), self.text(s)),
      Entry::Array(e) => {
        acc = mix_u64(acc, 6 ^ (e.len as u64));
        if e.len > 0 {
          acc = fold_entry_shallow(self, 1, acc);
        }
        acc
      }
      Entry::Object(e) => {
        acc = mix_u64(acc, 7 ^ (e.len as u64));
        if e.len > 0 {
          if let Entry::String(k) = self.entries[1] {
            acc = fold_str(acc, self.text(k));
          }
          acc = fold_entry_shallow(self, 2, acc);
        }
        acc
      }
    }
  }

  pub fn check_hash(&self, h: &mut CheckHasher) {
    hash_entry(self, 0, h);
  }
}

fn fold_entry_shallow(tape: &Tape, idx: usize, acc: u64) -> u64 {
  match tape.entries[idx] {
    Entry::Null => mix_u64(acc, 10),
    Entry::Bool(b) => mix_u64(acc, 11 + u64::from(b)),
    Entry::Number(s) => fold_str(mix_u64(acc, 13), tape.text(s)),
    Entry::String(s) => fold_str(mix_u64(acc, 14), tape.text(s)),
    Entry::Array(e) => mix_u64(acc, 15 ^ (e.len as u64)),
    Entry::Object(e) => mix_u64(acc, 16 ^ (e.len as u64)),
  }
}

fn hash_entry(tape: &Tape, idx: usize, h: &mut CheckHasher) {
  match tape.entries[idx] {
    Entry::Null => h.feed_null(),
    Entry::Bool(b) => h.feed_bool(b),
    Entry::Number(s) => h.feed_num_raw(tape.text(s)),
    Entry::String(s) => h.feed_str(tape.text(s)),
    Entry::Array(e) => {
      h.feed_seq_len(e.len);
      let mut cur = idx + 1;
      for _ in 0..e.len {
        hash_entry(tape, cur, h);
        cur = tape.after(cur);
      }
    }
    Entry::Object(e) => {
      h.feed_obj_len(e.len);
      let mut cur = idx + 1;
      for _ in 0..e.len {
        let Entry::String(name) = tape.entries[cur] else {
          panic!("corrupt tape: expected key string");
        };
        h.feed_field(tape.text(name));
        let val = cur + 1;
        hash_entry(tape, val, h);
        cur = tape.after(val);
      }
    }
  }
}

/// Read JSON into a `Tape` using `jsonspan::Cursor`.
pub fn read_jsonspan(input: &str, max_depth: u32) -> Result<Tape, TapeError> {
  let mut c = Cursor::new(input, Limits::new().with_depth(max_depth));
  let mut entries = Vec::new();
  let mut arena = String::with_capacity(input.len());
  let mut stack: Vec<Frame> = Vec::new();
  let mut names: Vec<Name> = Vec::new();

  'value: loop {
    match c.kind()? {
      Kind::Array => {
        let entry = entries.len();
        if c.enter_array()? {
          entries.push(Entry::Array(Extent { end: 0, len: 0 }));
          stack.push(Frame {
            entry,
            len: 0,
            object: false,
            names: names.len(),
          });
          continue 'value;
        }
        entries.push(Entry::Array(Extent {
          end: entry + 1,
          len: 0,
        }));
      }
      Kind::Object => {
        let entry = entries.len();
        if c.enter_object()? {
          entries.push(Entry::Object(Extent { end: 0, len: 0 }));
          stack.push(Frame {
            entry,
            len: 0,
            object: true,
            names: names.len(),
          });
          push_key(&mut c, &mut entries, &mut arena, &mut names)?;
          continue 'value;
        }
        entries.push(Entry::Object(Extent {
          end: entry + 1,
          len: 0,
        }));
      }
      Kind::Text => {
        let span = push_text(c.text()?, &mut arena);
        entries.push(Entry::String(span));
      }
      Kind::Number => {
        let num = c.number()?;
        let start = arena.len();
        arena.push_str(num);
        entries.push(Entry::Number(Span {
          start,
          end: arena.len(),
        }));
      }
      Kind::Bool => {
        entries.push(Entry::Bool(c.bool()?));
      }
      Kind::Null => {
        let _ = c.null()?;
        entries.push(Entry::Null);
      }
    }

    loop {
      let Some(frame) = stack.last_mut() else {
        c.end()?;
        return Ok(Tape { entries, arena });
      };
      frame.len += 1;
      let object = frame.object;
      if object {
        if c.next_member()? {
          push_key(&mut c, &mut entries, &mut arena, &mut names)?;
          continue 'value;
        }
        let frame = stack.pop().unwrap();
        check_duplicates(&mut names[frame.names..], &arena)?;
        names.truncate(frame.names);
        entries[frame.entry] = Entry::Object(Extent {
          end: entries.len(),
          len: frame.len,
        });
      } else {
        if c.next_element()? {
          continue 'value;
        }
        let frame = stack.pop().unwrap();
        entries[frame.entry] = Entry::Array(Extent {
          end: entries.len(),
          len: frame.len,
        });
      }
    }
  }
}

#[inline(always)]
fn push_text(text: jsonspan::Text<'_>, arena: &mut String) -> Span {
  let start = arena.len();
  if let Some(plain) = text.plain() {
    arena.push_str(plain);
  } else {
    push_text_escaped(text, arena);
  }
  Span {
    start,
    end: arena.len(),
  }
}

#[cold]
#[inline(never)]
fn push_text_escaped(text: jsonspan::Text<'_>, arena: &mut String) {
  for piece in text.pieces() {
    match piece {
      Piece::Run(run) => arena.push_str(run),
      Piece::Char(ch) => arena.push(ch),
    }
  }
}

#[inline(always)]
fn push_key(
  c: &mut Cursor<'_>,
  entries: &mut Vec<Entry>,
  arena: &mut String,
  names: &mut Vec<Name>,
) -> Result<(), TapeError> {
  let key = c.key()?;
  let at = key.offset();
  let span = push_text(key, arena);
  entries.push(Entry::String(span));
  names.push(Name { span, at });
  Ok(())
}

fn check_duplicates(names: &mut [Name], arena: &str) -> Result<(), TapeError> {
  if names.len() < 2 {
    return Ok(());
  }
  let text = |name: &Name| &arena[name.span.start..name.span.end];
  names.sort_unstable_by(|a, b| text(a).cmp(text(b)).then(a.at.cmp(&b.at)));
  let mut first: Option<usize> = None;
  for pair in names.windows(2) {
    if text(&pair[0]) == text(&pair[1]) {
      first = Some(first.map_or(pair[1].at, |at| at.min(pair[1].at)));
    }
  }
  match first {
    Some(at) => Err(TapeError::DuplicateKey(at)),
    None => Ok(()),
  }
}

/// Read JSON into a `Tape` using any `proto::Cursor<'_, M>` (`D`, `P`, `S-place`, `S-quotes`,
/// `D-known`).
#[inline(always)]
pub fn read_proto_cursor<M: jsonspan_bench::proto::Mode>(
  mut c: jsonspan_bench::proto::Cursor<'_, M>,
  input_len: usize,
) -> Result<Tape, ProtoTapeError> {
  use jsonspan_bench::proto::Kind as PK;

  let mut entries = Vec::new();
  let mut arena = String::with_capacity(input_len);
  let mut stack: Vec<Frame> = Vec::new();
  let mut names: Vec<Name> = Vec::new();

  'value: loop {
    match c.kind()? {
      PK::Array => {
        let entry = entries.len();
        if c.enter_array()? {
          entries.push(Entry::Array(Extent { end: 0, len: 0 }));
          stack.push(Frame {
            entry,
            len: 0,
            object: false,
            names: names.len(),
          });
          continue 'value;
        }
        entries.push(Entry::Array(Extent {
          end: entry + 1,
          len: 0,
        }));
      }
      PK::Object => {
        let entry = entries.len();
        if c.enter_object()? {
          entries.push(Entry::Object(Extent { end: 0, len: 0 }));
          stack.push(Frame {
            entry,
            len: 0,
            object: true,
            names: names.len(),
          });
          push_proto_key(&mut c, &mut entries, &mut arena, &mut names)?;
          continue 'value;
        }
        entries.push(Entry::Object(Extent {
          end: entry + 1,
          len: 0,
        }));
      }
      PK::Text => {
        let span = push_proto_text(c.text()?, &mut arena);
        entries.push(Entry::String(span));
      }
      PK::Number => {
        let num = c.number()?;
        let start = arena.len();
        arena.push_str(num);
        entries.push(Entry::Number(Span {
          start,
          end: arena.len(),
        }));
      }
      PK::Bool => {
        entries.push(Entry::Bool(c.bool()?));
      }
      PK::Null => {
        let _ = c.null()?;
        entries.push(Entry::Null);
      }
    }

    loop {
      let Some(frame) = stack.last_mut() else {
        c.end()?;
        return Ok(Tape { entries, arena });
      };
      frame.len += 1;
      let object = frame.object;
      if object {
        if c.next_member()? {
          push_proto_key(&mut c, &mut entries, &mut arena, &mut names)?;
          continue 'value;
        }
        let frame = stack.pop().unwrap();
        check_proto_duplicates(&mut names[frame.names..], &arena)?;
        names.truncate(frame.names);
        entries[frame.entry] = Entry::Object(Extent {
          end: entries.len(),
          len: frame.len,
        });
      } else {
        if c.next_element()? {
          continue 'value;
        }
        let frame = stack.pop().unwrap();
        entries[frame.entry] = Entry::Array(Extent {
          end: entries.len(),
          len: frame.len,
        });
      }
    }
  }
}

#[inline(always)]
fn push_proto_text(text: jsonspan_bench::proto::Text<'_>, arena: &mut String) -> Span {
  let start = arena.len();
  if let Some(plain) = text.plain() {
    arena.push_str(plain);
  } else {
    push_proto_text_escaped(text, arena);
  }
  Span {
    start,
    end: arena.len(),
  }
}

#[cold]
#[inline(never)]
fn push_proto_text_escaped(text: jsonspan_bench::proto::Text<'_>, arena: &mut String) {
  for piece in text.pieces() {
    match piece {
      jsonspan_bench::proto::Piece::Run(run) => arena.push_str(run),
      jsonspan_bench::proto::Piece::Char(ch) => arena.push(ch),
    }
  }
}

#[inline(always)]
fn push_proto_key<M: jsonspan_bench::proto::Mode>(
  c: &mut jsonspan_bench::proto::Cursor<'_, M>,
  entries: &mut Vec<Entry>,
  arena: &mut String,
  names: &mut Vec<Name>,
) -> Result<(), ProtoTapeError> {
  let key = c.key()?;
  let at = key.offset();
  let span = push_proto_text(key, arena);
  entries.push(Entry::String(span));
  names.push(Name { span, at });
  Ok(())
}

fn check_proto_duplicates(names: &mut [Name], arena: &str) -> Result<(), ProtoTapeError> {
  if names.len() < 2 {
    return Ok(());
  }
  let text = |name: &Name| &arena[name.span.start..name.span.end];
  names.sort_unstable_by(|a, b| text(a).cmp(text(b)).then(a.at.cmp(&b.at)));
  let mut first: Option<usize> = None;
  for pair in names.windows(2) {
    if text(&pair[0]) == text(&pair[1]) {
      first = Some(first.map_or(pair[1].at, |at| at.min(pair[1].at)));
    }
  }
  match first {
    Some(at) => Err(ProtoTapeError::DuplicateKey(at)),
    None => Ok(()),
  }
}

// ── Helpers for `graphql_proto::json::Tape` (identical fold + full equality + full check_hash)

fn fold_smear_value_shallow(val: graphql_proto::json::Value<'_>, acc: u64) -> u64 {
  use graphql_proto::json::Value;
  match val {
    Value::Null => mix_u64(acc, 10),
    Value::Bool(b) => mix_u64(acc, 11 + u64::from(b)),
    Value::Number(n) => fold_str(mix_u64(acc, 13), n.as_str()),
    Value::String(s) => fold_str(mix_u64(acc, 14), s),
    Value::Array(a) => mix_u64(acc, 15 ^ (a.len() as u64)),
    Value::Object(o) => mix_u64(acc, 16 ^ (o.len() as u64)),
  }
}

pub fn fold_smear_tape(tape: &graphql_proto::json::Tape) -> u64 {
  use graphql_proto::json::Value;
  let mut acc = 0u64;
  match tape.root() {
    Value::Null => mix_u64(acc, 1),
    Value::Bool(b) => mix_u64(acc, 2 + u64::from(b)),
    Value::Number(n) => fold_str(mix_u64(acc, 4), n.as_str()),
    Value::String(s) => fold_str(mix_u64(acc, 5), s),
    Value::Array(mut a) => {
      acc = mix_u64(acc, 6 ^ (a.len() as u64));
      if let Some(first) = a.next() {
        acc = fold_smear_value_shallow(first, acc);
      }
      acc
    }
    Value::Object(mut o) => {
      acc = mix_u64(acc, 7 ^ (o.len() as u64));
      if let Some((k, v)) = o.next() {
        acc = fold_str(acc, k);
        acc = fold_smear_value_shallow(v, acc);
      }
      acc
    }
  }
}

pub fn check_hash_smear_tape(tape: &graphql_proto::json::Tape, h: &mut CheckHasher) {
  hash_smear_value(tape.root(), h);
}

fn hash_smear_value(val: graphql_proto::json::Value<'_>, h: &mut CheckHasher) {
  use graphql_proto::json::Value;
  match val {
    Value::Null => h.feed_null(),
    Value::Bool(b) => h.feed_bool(b),
    Value::Number(n) => h.feed_num_raw(n.as_str()),
    Value::String(s) => h.feed_str(s),
    Value::Array(a) => {
      h.feed_seq_len(a.len());
      for item in a {
        hash_smear_value(item, h);
      }
    }
    Value::Object(o) => {
      h.feed_obj_len(o.len());
      for (k, v) in o {
        h.feed_field(k);
        hash_smear_value(v, h);
      }
    }
  }
}

/// Deep node-by-node equality check between our `Tape` and `graphql_proto::json::Tape`.
pub fn assert_eq_tapes(ours: &Tape, theirs: &graphql_proto::json::Tape) {
  assert_eq_node(ours, 0, theirs.root());
}

fn assert_eq_node(ours: &Tape, idx: usize, theirs: graphql_proto::json::Value<'_>) {
  use graphql_proto::json::Value;
  match (ours.entries[idx], theirs) {
    (Entry::Null, Value::Null) => {}
    (Entry::Bool(a), Value::Bool(b)) => assert_eq!(a, b),
    (Entry::Number(a), Value::Number(b)) => assert_eq!(ours.text(a), b.as_str()),
    (Entry::String(a), Value::String(b)) => assert_eq!(ours.text(a), b),
    (Entry::Array(a), Value::Array(b)) => {
      assert_eq!(a.len, b.len());
      let mut cur = idx + 1;
      for item in b {
        assert_eq_node(ours, cur, item);
        cur = ours.after(cur);
      }
    }
    (Entry::Object(a), Value::Object(b)) => {
      assert_eq!(a.len, b.len());
      let mut cur = idx + 1;
      for (k, v) in b {
        let Entry::String(our_k) = ours.entries[cur] else {
          panic!("corrupt tape: expected key string");
        };
        assert_eq!(ours.text(our_k), k);
        let val = cur + 1;
        assert_eq_node(ours, val, v);
        cur = ours.after(val);
      }
    }
    (a, b) => panic!("tape mismatch: ours={a:?}, theirs={b:?}"),
  }
}
