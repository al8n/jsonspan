//! Random texts, valid and broken. Every name and every value is made up.

use jsonspan::Limits;

use super::Random;

/// Names as they are written. Some have escapes, some look like brackets, some nearly are another.
const NAMES: [&str; 15] = [
  "a",
  "mm",
  "mean",
  "first",
  "sensor",
  "rainfall24",
  "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxx",
  r#"a\"b"#,
  r"m\u0065an",
  r"k\\",
  "{",
  "]",
  "",
  "mea",
  "means",
];

/// How a text is written.
#[derive(Clone, Copy)]
struct Style {
  /// White space between tokens, in percent.
  blanks: usize,
  /// Escapes in texts, in percent.
  escapes: usize,
}

fn blanks(random: &mut Random, style: Style, out: &mut String) {
  if random.chance(style.blanks) {
    for _ in 0..random.pick(&[1, 1, 2, 5, 11]) {
      out.push(random.pick(&[' ', '\t', '\n', '\r']));
    }
  }
}

fn text(random: &mut Random, style: Style, out: &mut String) {
  let length = random.pick(&[0, 1, 2, 3, 5, 8, 8, 8, 13, 14, 15, 16, 17, 20, 60, 70, 180]);
  let end = out.len() + 1 + length;
  out.push('"');
  while out.len() < end {
    if random.chance(style.escapes) {
      match random.below(10) {
        0..=4 => {
          let run = if random.chance(10) { 40 } else { 3 };
          out.push_str(&r"\\".repeat(1 + random.below(run)));
        }
        5..=7 => out.push_str(random.pick(&[r#"\""#, r"\n", r"\/", r"\t"])),
        _ => out.push_str(random.pick(&[r"\u0041", r"\ud83d\ude00", r"\u00E9"])),
      }
    } else if random.chance(12) {
      out.push(random.pick(&['{', '}', '[', ']', ':', ',', 'é', '漢', '😀']));
    } else {
      out.push(random.pick(&['a', 'b', 'c', '0', '1', '9', '.', '_', '-', ' ']));
    }
  }
  out.push('"');
}

fn digits(random: &mut Random, count: usize, out: &mut String) {
  for _ in 0..count {
    out.push(random.pick(&['0', '1', '2', '3', '4', '5', '6', '7', '8', '9']));
  }
}

fn number(random: &mut Random, out: &mut String) {
  if random.chance(20) {
    out.push('-');
  }
  if random.chance(20) {
    out.push('0');
  } else {
    out.push(random.pick(&['1', '2', '5', '9']));
    let more = random.below(21);
    digits(random, more, out);
  }
  if random.chance(50) {
    out.push('.');
    let count = 1 + random.below(9);
    digits(random, count, out);
  }
  if random.chance(10) {
    out.push_str(random.pick(&["e", "E", "e+", "E-"]));
    let count = 1 + random.below(2);
    digits(random, count, out);
  }
}

fn value(random: &mut Random, style: Style, depth: usize, out: &mut String) {
  match random.below(100) {
    0..22 if depth > 0 => {
      out.push('[');
      for number in 0..random.pick(&[0, 1, 2, 3, 6]) {
        if number > 0 {
          out.push(',');
        }
        blanks(random, style, out);
        value(random, style, depth - 1, out);
        blanks(random, style, out);
      }
      out.push(']');
    }
    22..50 if depth > 0 => object(random, style, depth, out),
    0..72 => text(random, style, out),
    72..76 => {
      out.push('"');
      number(random, out);
      out.push('"');
    }
    76..93 => number(random, out),
    _ => out.push_str(random.pick(&["true", "false", "null"])),
  }
}

fn object(random: &mut Random, style: Style, depth: usize, out: &mut String) {
  out.push('{');
  blanks(random, style, out);
  for number in 0..random.pick(&[0, 1, 2, 3, 5, 9]) {
    if number > 0 {
      out.push(',');
    }
    blanks(random, style, out);
    if random.chance(80) {
      out.push('"');
      out.push_str(random.pick(&NAMES));
      out.push('"');
    } else {
      text(random, style, out);
    }
    blanks(random, style, out);
    out.push(':');
    blanks(random, style, out);
    value(random, style, depth - 1, out);
    blanks(random, style, out);
  }
  out.push('}');
}

/// Many levels and few bytes.
fn nest(random: &mut Random, levels: usize) -> String {
  if levels == 0 {
    return random.pick(&["0", "[]", "{}", r#""]""#, r#""{""#]).into();
  }
  let mut inside = nest(random, levels - 1);
  for _ in 0..random.pick(&[0, 0, 0, 1, 2]) {
    let other = random.pick(&["[]", "[[]]", "0", r#"{"b":[]}"#, r#""[""#]);
    inside = if random.chance(50) {
      format!("{other},{inside}")
    } else {
      format!("{inside},{other}")
    };
  }
  if random.chance(70) || inside.contains(",") {
    format!("[{inside}]")
  } else {
    format!("{{\"a\":{inside}}}")
  }
}

/// A valid text.
pub fn valid(random: &mut Random) -> String {
  if random.chance(12) {
    let levels = random.pick(&[2, 5, 12, 40, 70]);
    return nest(random, levels);
  }
  let style = Style {
    blanks: random.pick(&[0, 0, 10, 60]),
    escapes: random.pick(&[0, 0, 5, 40]),
  };
  let mut out = String::new();
  blanks(random, style, &mut out);
  if random.chance(80) {
    object(random, style, 4, &mut out);
  } else {
    value(random, style, 4, &mut out);
  }
  blanks(random, style, &mut out);
  out
}

/// `text` with one to three faults. What is left is text again, but not always broken.
pub fn broken(random: &mut Random, text: &str) -> String {
  let mut bytes = text.as_bytes().to_vec();
  for _ in 0..=random.below(3) {
    if bytes.is_empty() {
      break;
    }
    let at = random.below(bytes.len());
    match random.below(100) {
      0..35 => bytes[at] = random.pick(b"\"\\{}[]:, \nx1"),
      35..60 => {
        let end = bytes.len().min(at + random.pick(&[1, 1, 1, 7]));
        bytes.drain(at..end);
      }
      60..85 => {
        let count = random.pick(&[1, 1, 2, 65]);
        let added: Vec<_> = (0..count).map(|_| random.pick(b"\"\\{}[]:,x")).collect();
        drop(bytes.splice(at..at, added));
      }
      _ => bytes.truncate(at),
    }
  }
  String::from_utf8_lossy(&bytes).replace('\u{fffd}', "")
}

/// Mostly quotes, brackets and backslashes.
fn soup(random: &mut Random) -> String {
  let length = random.pick(&[1, 2, 3, 5, 9, 30, 70, 200]);
  let byte = |_| char::from(random.pick(b"\"\\{}[]\"\\{}[]:, x\n"));
  (0..length).map(byte).collect()
}

/// Any of them.
pub fn any(random: &mut Random) -> String {
  match random.below(100) {
    0..40 => valid(random),
    40..85 => {
      let text = valid(random);
      broken(random, &text)
    }
    _ => soup(random),
  }
}

/// Limits, tight ones often.
pub fn limits(random: &mut Random) -> Limits {
  const ANY: u32 = u32::MAX;
  Limits::new()
    .with_depth(random.pick(&[1, 2, 3, 5, 64, 64, 64, 5000]))
    .with_text(random.pick(&[ANY, ANY, ANY, ANY, 0, 3, 8, 14, 15, 16]))
    .with_number(random.pick(&[ANY, ANY, ANY, ANY, 1, 4, 14, 15, 16]))
}
