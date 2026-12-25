//! Tables that the compiler builds.
//!
//! It counts its steps while it computes a constant, and `long_running_const_eval` refuses one that
//! takes more than two million. Nothing here may need that lint to be off.
#![forbid(long_running_const_eval)]

mod thousand;

use jsonspan::{Cursor, Limits, Names};
use thousand::THOUSAND;

const fn first<const N: usize>() -> [&'static str; N] {
  let mut names = [""; N];
  let mut number = 0;
  while number < N {
    names[number] = THOUSAND[number];
    number += 1;
  }
  names
}

static ONE: Names<1> = Names::new(first()).unwrap();
static FORTY: Names<40> = Names::new(first()).unwrap();
static FORTY_ONE: Names<41> = Names::new(first()).unwrap();
static MANY: Names<255> = Names::new(first()).unwrap();
static ALL: Names<1000> = Names::new(THOUSAND).unwrap();

/// Every name is found in a text, by both ways, and those behind the table's are not.
fn check<const N: usize>(names: &Names<N>) {
  let step = if cfg!(miri) { 29 } else { 1 };
  for (number, name) in THOUSAND.into_iter().enumerate().step_by(step) {
    let expected = (number < N).then_some(number);
    let text = format!("{{\"{name}\":0}}");
    let mut cursor = Cursor::new(&text, Limits::new());
    assert_eq!(cursor.enter_object(), Ok(true));
    let mut finding = cursor.clone();
    assert_eq!(names.index_of(&cursor.key().unwrap()), expected, "{name}");
    assert_eq!(finding.find(names, |_| true), Ok(expected), "{name}");
  }
}

#[test]
fn every_name() {
  check(&ONE);
  check(&FORTY);
  check(&FORTY_ONE);
  check(&MANY);
  check(&ALL);
}

/// What the documentation says of its size.
#[test]
fn eighty_two_bytes_for_each() {
  assert_eq!(size_of::<Names<40>>(), 3328);
  assert_eq!(size_of::<Names<255>>(), 20_928);
  assert_eq!(size_of::<Names<1000>>(), 82_048);
}
