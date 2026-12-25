use std::{format, string::String, vec::Vec};

use super::*;
use crate::{Checked, Limits};

/// The parts with something in each hole: `x` inside a text, and `"x"` where a value or a name has to
/// stand. What is inside a text is told by counting quotes.
fn filled(parts: &[&str]) -> String {
  let mut text = String::new();
  for (number, part) in parts.iter().enumerate() {
    if number > 0 {
      let (mut inside, mut taken) = (false, false);
      for byte in text.bytes() {
        match byte {
          _ if taken => taken = false,
          b'\\' if inside => taken = true,
          b'"' => inside = !inside,
          _ => {}
        }
      }
      text.push_str(if inside { "x" } else { "\"x\"" });
    }
    text.push_str(part);
  }
  text
}

fn compare(parts: &[&str]) {
  let filled = filled(parts);
  let valid = Checked::new(&filled, Limits::new()).is_ok();
  assert_eq!(is_template(parts), valid, "{parts:?} filled is {filled}");
}

const TEXTS: [&str; 12] = [
  r#"{"mean":"x","sum":1.5,"tags":["x",null,{}],"deep":[[],{"a":{"b":[true,false]}}]}"#,
  r#" [ 0 , -1 , 10.25 , 1e5 , 2E-7 , 0.0e+0 ] "#,
  r#"["\n\"\\\/\b\f\r\t\u00e9","x"]"#,
  r#"{"":{"":{}},"x":[[[0]]]}"#,
  r#"{"a":01}"#,
  r#"{"a":1,}"#,
  r#"[1,]"#,
  r#"{"a" 1}"#,
  r#"["\x"]"#,
  r#"[1 2]"#,
  r#"[tru]"#,
  r#"-"#,
];

/// Every text cut at every place, and at every two places, with holes there.
#[test]
fn cut_anywhere() {
  for text in TEXTS {
    compare(&[text]);
    let step = if cfg!(miri) { 7 } else { 1 };
    for one in (0..=text.len()).step_by(step) {
      let (first, rest) = text.split_at(one);
      compare(&[first, rest]);
      for two in (0..=rest.len()).step_by(step) {
        let (second, third) = rest.split_at(two);
        compare(&[first, second, third]);
        // Without the middle, which often leaves a hole where a token was.
        compare(&[first, third]);
      }
    }
  }
}

/// Every string of up to four bytes that the grammar knows, alone and with a hole in the middle.
#[test]
fn every_short_text() {
  const BYTES: &[u8] = b"{}[]\",:0-.e1t \\";
  let mut texts: Vec<String> = std::vec![String::new()];
  for _ in 0..if cfg!(miri) { 2 } else { 4 } {
    texts = texts
      .iter()
      .flat_map(|text| {
        BYTES
          .iter()
          .map(move |&byte| format!("{text}{}", char::from(byte)))
      })
      .collect();
    for text in &texts {
      compare(&[text]);
      let (first, second) = text.split_at(text.len() / 2);
      compare(&[first, second]);
    }
  }
}

#[test]
fn depth() {
  let brackets = |levels: usize| ("[".repeat(levels), "]".repeat(levels));
  let (open, close) = brackets(64);
  assert!(is_template(&[&open, &close]));
  let (open, close) = brackets(65);
  assert!(!is_template(&[&open, &close]));
  let objects = "{\"a\":".repeat(64);
  assert!(is_template(&[&objects, &"}".repeat(64)]));
}

#[test]
fn no_parts_are_no_value() {
  assert!(!is_template(&[]));
  assert!(!is_template(&[""]));
  assert!(is_template(&["", ""]));
}

/// The one fault that it does not find.
#[test]
fn half_of_a_pair() {
  assert!(is_template(&[r#""\ud83d""#]));
}

#[test]
fn a_constant() {
  const PARTS: [&str; 4] = [r#"{"mean":""#, r#"","sum":"#, r#",""#, r#"":0}"#];
  const _: () = assert!(is_template(&PARTS));
  const _: () = assert!(!is_template(&["{", "}"]));
}
