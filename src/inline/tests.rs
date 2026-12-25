use std::{format, string::String, vec::Vec};

use super::*;
use crate::{Limits, exact, limits::ANY};

/// Whatever an inline half accepts at any place of `text`, its exact half gives, too. An error of the
/// exact half is a finding here, and not an answer. Returns how many times one has accepted.
fn compare(text: &str) -> usize {
  let bytes = text.as_bytes();
  let mut accepted = 0;
  type Answer = Option<(usize, usize)>;
  let mut same = |half: &str, at: usize, inline: Answer, exact: Answer| {
    if inline.is_some() {
      assert_eq!(inline, exact, "{half} at {at} of {text:?}");
      accepted += 1;
    }
  };
  let none = Limits::new();
  for at in 0..=bytes.len() {
    let near = near(bytes, at).map(|(byte, place)| {
      assert_eq!(bytes[place], byte);
      (place, 0)
    });
    same("near", at, near, Some((scan::blanks(bytes, at), 0)));

    for object in [true, false] {
      // Behind a closing bracket the white space is still to be passed.
      let settled = |(inside, place): (bool, usize)| {
        let place = if inside {
          place
        } else {
          scan::blanks(bytes, place)
        };
        (usize::from(inside), place)
      };
      let as_numbers = |(inside, place): (bool, usize)| (usize::from(inside), place);
      let inline = enter(bytes, at, object).map(settled);
      let exact = exact::enter(bytes, at, object, 0, none)
        .ok()
        .map(as_numbers);
      same("enter", at, inline, exact);
      let inline = next(bytes, at, object).map(settled);
      let exact = exact::next(bytes, at, object, 1).ok().map(as_numbers);
      same("next", at, inline, exact);
    }

    for limit in [ANY, 0, 7, 8, 14, 15, 16] {
      let inline = self::text(bytes, at, limit).map(|end| (end, 0));
      let exact = exact::text(bytes, at, limit).ok();
      let exact = exact.map(|text| (text.end, usize::from(text.escaped)));
      same("text", at, inline, exact);
      let inline = key(bytes, at, limit);
      let exact = exact::key(bytes, at, limit).ok();
      let exact = exact.filter(|(name, _)| !name.escaped);
      same(
        "key",
        at,
        inline,
        exact.map(|(name, value)| (name.end, value)),
      );
    }

    for spelled in ["true", "false", "null"] {
      let inline = word(bytes, at, spelled.as_bytes()).map(|behind| (behind, 0));
      let exact = exact::literal(bytes, at).ok().map(|behind| (behind, 0));
      same(spelled, at, inline, exact);
    }

    let inline = empty(bytes, at).map(|behind| (behind, 0));
    let exact = exact::pass(bytes, at, 0, none)
      .ok()
      .map(|behind| (behind, 0));
    same("empty", at, inline, exact);
    let inline = close(bytes, at).map(|behind| (behind, 0));
    let exact = exact::close(bytes, at, 1, 1).ok().map(|behind| (behind, 0));
    same("close", at, inline, exact);
  }
  accepted
}

/// Pieces of texts. A row of them is seldom valid, and has every pair of tokens in it.
const PIECES: [&str; 30] = [
  "{",
  "}",
  "[",
  "]",
  ",",
  ":",
  "\"",
  "\"\"",
  "\"a\"",
  "\"mean\":",
  "\"mean\" :",
  "\"0123456\"",
  "\"01234567\"",
  "\"0123456789abcd\"",
  "\"0123456789abcde\"",
  "\"0123456789abcdef\"",
  "\"0123456789abcde\":",
  "\"\u{e9}\"",
  "\"\\n\"",
  "\"a\\\"b\"",
  "\"\n\"",
  "\\",
  " ",
  "  ",
  "\n",
  "\t",
  "true",
  "false",
  "null",
  "17",
];

#[test]
fn rows_of_tokens() {
  let mut state = 7u64;
  let mut below = |end: usize| {
    state = state.wrapping_mul(0x5851_F42D_4C95_7F2D).wrapping_add(1);
    (state >> 33) as usize % end
  };
  let mut accepted = 0;
  let rounds = if cfg!(miri) { 20 } else { 20_000 };
  for _ in 0..rounds {
    let length = 1 + below(12);
    let text: String = (0..length).map(|_| PIECES[below(PIECES.len())]).collect();
    accepted += compare(&text);
  }
  assert!(accepted > 20 * rounds, "{accepted}");
}

/// Texts of 0 to 20 bytes, each with 0 to 20 bytes behind it, and a byte in it that stops the scan at
/// every place. The inline half looks at 17 bytes, and takes what it can.
#[test]
fn every_window() {
  // Under Miri only the edges.
  let some = |edges: &[usize]| {
    let all = (0..=20).filter(|place| !cfg!(miri) || edges.contains(place));
    all.collect::<Vec<_>>()
  };
  for length in some(&[0, 15, 16]) {
    for behind in some(&[0, 1, 14, 15]) {
      let mut text = String::from("\"");
      text.push_str(&"x".repeat(length));
      text.push('"');
      text.push_str(&"y".repeat(behind));
      compare(&text);
      for limit in [ANY, 0, 10, 15] {
        let fits = length <= 15 && length + 2 + behind >= 17 && length as u32 <= limit;
        let expected = fits.then_some(length + 1);
        assert_eq!(
          self::text(text.as_bytes(), 0, limit),
          expected,
          "{text} with {limit}"
        );
      }
      for at in some(&[1, 8, 9, 16]) {
        if !(1..=length).contains(&at) {
          continue;
        }
        for stop in ["\\", "\"", "\n", "\u{7f}"] {
          text.replace_range(at..=at, stop);
          compare(&text);
        }
        text.replace_range(at..=at, "x");
      }
    }
  }
}

/// A reader that has the inline halves alone. The place behind the value, or `None` if one of them is
/// not sure.
fn read(bytes: &[u8]) -> Option<usize> {
  let mut open = Vec::new();
  let mut at = 0;
  loop {
    // A value stands here.
    at = match *bytes.get(at)? {
      bracket @ (b'{' | b'[') => {
        let object = bracket == b'{';
        let (inside, place) = enter(bytes, at, object)?;
        if inside {
          open.push(object);
          at = if object {
            key(bytes, place, ANY)?.1
          } else {
            place
          };
          continue;
        }
        place
      }
      b'"' => text(bytes, at, ANY)? + 1,
      _ => ["true", "false", "null"]
        .iter()
        .find_map(|spelled| word(bytes, at, spelled.as_bytes()))?,
    };
    // And here what follows it.
    loop {
      let Some(&object) = open.last() else {
        return Some(at);
      };
      let (more, place) = next(bytes, near(bytes, at)?.1, object)?;
      if more {
        at = if object {
          key(bytes, place, ANY)?.1
        } else {
          place
        };
        break;
      }
      at = place;
      open.pop();
    }
  }
}

/// An ordinary message goes the short way at every token. Otherwise the inline halves would be right
/// and of no use.
#[test]
fn an_ordinary_message() {
  for message in [
    r#"{"station":"gauge","body":{"sensor":"ABC","range":["14.3047","120.5"],"wet":true},"log":[]}"#,
    r#"{"station": "gauge", "body": {"sensor": "ABC", "range": ["14.3047", "120.5"], "wet": true}, "log": []}"#,
    r#"[[], {}, null, [false], {"a": "", "0123456789abcde": {"b": "0123456789abcde"}}]"#,
  ] {
    // The last 16 bytes of a text go the long way.
    let text = format!("{message}{:16}", "");
    assert_eq!(read(text.as_bytes()), Some(message.len()), "{message}");
  }
}

/// More than one blank, a longer text and an escape are for the exact halves.
#[test]
fn what_is_not_sure() {
  let behind = " ".repeat(20);
  let not_sure =
    |text: &str| assert_eq!(read(format!("{text}{behind}").as_bytes()), None, "{text}");
  for text in [
    "[  true]",
    "[\ttrue]",
    "[true  ]",
    "[true,  true]",
    "\"0123456789abcdef\"",
    "\"a\\n\"",
    "{\"a\" : null}",
    "{\"a\":  null}",
    "[7]",
  ] {
    not_sure(text);
  }
}
