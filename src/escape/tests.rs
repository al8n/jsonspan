use std::{format, string::String, vec::Vec};

use super::*;
use crate::{Cursor, Limits};

/// Character by character.
fn plain(text: &str) -> String {
  let mut out = String::new();
  for character in text.chars() {
    match character {
      '"' => out.push_str("\\\""),
      '\\' => out.push_str("\\\\"),
      '\u{8}' => out.push_str("\\b"),
      '\u{c}' => out.push_str("\\f"),
      '\n' => out.push_str("\\n"),
      '\r' => out.push_str("\\r"),
      '\t' => out.push_str("\\t"),
      '\0'..='\u{1f}' => out.push_str(&format!("\\u{:04x}", character as u32)),
      _ => out.push(character),
    }
  }
  out
}

fn compare(text: &str) {
  let pieces: Vec<_> = escaped(text).collect();
  let whole: String = pieces.concat();
  assert_eq!(whole, plain(text), "{text:?}");
  assert!(whole.len() <= 6 * text.len());
  // A reader has to get the same text back.
  let quoted = format!("\"{whole}\"");
  let mut cursor = Cursor::new(&quoted, Limits::new());
  assert!(cursor.text().unwrap().is(text), "{text:?}");
  cursor.end().unwrap();
}

#[test]
fn every_character_that_is_near_an_escape() {
  for character in ('\0'..='\u{100}').chain(['\u{2028}', '\u{ffff}', '\u{1f600}']) {
    compare(&String::from(character));
    compare(&format!("ab{character}cdefghijk{character}{character}l"));
  }
}

#[test]
fn stretches_of_every_length() {
  for length in 0..40 {
    let run = "x".repeat(length);
    compare(&run);
    compare(&format!("{run}\n{run}\"\\{run}"));
  }
}
