use std::{
  collections::BTreeSet,
  format,
  string::{String, ToString as _},
  vec::Vec,
};

use super::*;

/// Names like those of a schema: a few words, and a number that parts them.
fn some_names<const N: usize>(salt: usize) -> [String; N] {
  const WORDS: [&str; 12] = [
    "mean", "first", "rain", "level", "mm", "wind", "dew", "soil", "gauge", "sum", "x", "sensor",
  ];
  core::array::from_fn(|number| {
    let mixed = number.wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA77);
    let words = (0..=mixed % 4).map(|word| WORDS[(mixed >> (word * 4)) % WORDS.len()]);
    words.chain([number.to_string().as_str()]).collect()
  })
}

fn table<const N: usize>(names: &[String; N]) -> Names<N> {
  Names::new(names.each_ref().map(|name| name.as_str())).unwrap()
}

fn check<const N: usize>(salt: usize) {
  check_names(&some_names::<N>(salt), salt);
}

fn check_names<const N: usize>(names: &[String; N], salt: usize) {
  let table = table(names);
  for (number, name) in names.iter().enumerate() {
    assert_eq!(
      table.table().find(name.as_bytes(), false),
      Some(number),
      "{name}"
    );
  }
  let known: BTreeSet<_> = names.iter().map(|name| name.as_str()).collect();
  for name in some_names::<200>(salt + 1000) {
    if !known.contains(name.as_str()) {
      assert_eq!(table.table().find(name.as_bytes(), false), None, "{name}");
    }
  }
}

#[test]
fn every_name_is_found_and_no_other() {
  for salt in 0..if cfg!(miri) { 1 } else { 40 } {
    check::<1>(salt);
    check::<2>(salt);
    check::<8>(salt);
    check::<40>(salt);
    check::<41>(salt);
    check::<100>(salt);
    check::<255>(salt);
  }
}

/// The empty name is one like any other, wherever it stands. With the hash 0 it could only have the
/// first slot, and with more than 40 names another one often has it already.
#[test]
fn the_empty_name_among_others() {
  fn check_with_empty<const N: usize>(salt: usize) {
    for place in [0, N / 2, N - 1] {
      let mut names = some_names::<N>(salt);
      names[place].clear();
      check_names(&names, salt);
    }
  }

  for salt in 0..if cfg!(miri) { 1 } else { 40 } {
    check_with_empty::<41>(salt);
    check_with_empty::<300>(salt);
  }
  // A table can be built by luck.
  assert_ne!(hash(b""), 0);
}

/// Built when the program runs, a table is copied over the stack a few times.
#[test]
#[cfg_attr(miri, ignore = "slow, and nothing here depends on the processor")]
fn large_tables() {
  let large = std::thread::Builder::new().stack_size(64 << 20);
  let checks = large.spawn(|| {
    check::<1000>(0);
    check::<5000>(1);
  });
  checks.unwrap().join().unwrap();
}

/// All other names are told apart by 16 bits of the hash, so no text ever needs the last compare.
/// Here the tables are changed until it does.
#[test]
fn the_last_compare_decides() {
  let names = some_names::<40>(7);
  let mut table = table(&names);
  for (name, other) in names.iter().zip(some_names::<40>(8)) {
    let hash = hash(other.as_bytes());
    let place = place(hash, table.seeds[0], 160);
    let number = names.iter().position(|one| one == name).unwrap();
    table.slots[place / SLOTS][place % SLOTS] = Slot {
      tag: hash as u16,
      name: number as u16,
    };
    let found = table.table().find(other.as_bytes(), false);
    assert_eq!(found, (*name == other).then_some(number), "{other}");
  }
}

#[test]
fn a_constant_has_the_same_hash() {
  let letters: String = ('a'..='z').chain('A'..='Z').chain('0'..='9').collect();
  for length in 0..=LONGEST {
    for start in (0..letters.len()).step_by(if cfg!(miri) { 23 } else { 1 }) {
      let name: String = letters.chars().cycle().skip(start).take(length).collect();
      let constant = Name::new(&name).unwrap();
      assert_eq!(constant.hash(), hash(name.as_bytes()), "{name}");
      assert_eq!(constant.as_bytes(), name.as_bytes());
    }
  }
}

#[test]
fn refused() {
  let longest = "a".repeat(LONGEST);
  assert!(Names::new([longest.as_str()]).is_some());
  assert!(Word::new(&longest).is_some());
  for name in [
    "a".repeat(LONGEST + 1).as_str(),
    "a\"b",
    "a\\b",
    "a\nb",
    "\u{1f}",
  ] {
    assert!(Names::new([name]).is_none(), "{name:?}");
    assert!(Word::new(name).is_none(), "{name:?}");
  }
  // A name that comes twice, in a small table and in a large one.
  let mut names = some_names::<30>(3);
  names[29] = names[4].clone();
  assert!(Names::new(names.each_ref().map(|name| name.as_str())).is_none());
  let mut names = some_names::<300>(3);
  names[299] = names[4].clone();
  assert!(Names::new(names.each_ref().map(|name| name.as_str())).is_none());
}

#[test]
fn the_empty_table_and_the_empty_name() {
  let none: Names<0> = Names::new([]).unwrap();
  assert_eq!(none.table().find(b"", false), None);
  let one = Names::new([""]).unwrap();
  assert_eq!(one.table().find(b"", false), Some(0));
  assert_eq!(one.table().find(b"a", false), None);
  let word = Word::new("").unwrap();
  assert_eq!(
    (word.as_key(), word.as_text()),
    (&b"\"\":"[..], &b"\"\""[..])
  );
}

#[test]
fn escapes_are_read() {
  let table = Names::new(["mean", "gr\u{fc}n/1", "\u{1f600}", "a"]).unwrap();
  for (raw, number) in [
    (r"mean", Some(0)),
    (r"m\u0065an", Some(0)),
    (r"\u006d\u0065\u0061\u006E", Some(0)),
    (r"gr\u00fcn\/1", Some(1)),
    (r"\ud83d\uDE00", Some(2)),
    ("\u{1f600}", Some(2)),
    // Other names, and names that no table can hold.
    (r"m\u0065ans", None),
    (r"\n", None),
    (r"mean\u0000", None),
    (r"\u0022", None),
    // Broken, which can stand in a name that is passed over.
    (r"m\u006", None),
    (r"\ud83d", None),
    (r"\ud83dx", None),
    (r"\q", None),
  ] {
    let found = table.table().find(raw.as_bytes(), raw.contains('\\'));
    assert_eq!(found, number, "{raw}");
  }
  // As long as a name can be, and one byte longer.
  let longest = "a".repeat(LONGEST);
  let table = Names::new([longest.as_str()]).unwrap();
  let raw = r"\u0061".repeat(LONGEST);
  assert_eq!(table.table().find(raw.as_bytes(), true), Some(0));
  assert_eq!(table.table().find(format!("{raw}a").as_bytes(), true), None);
}

#[test]
fn both_print_their_names() {
  assert_eq!(
    format!("{:?}", Word::new("mean").unwrap()),
    "Word(\"mean\")"
  );
  let names: Vec<&str> = std::vec!["a", "b"];
  assert_eq!(
    format!("{:?}", Names::new(["a", "b"]).unwrap()),
    format!("{names:?}")
  );
}
