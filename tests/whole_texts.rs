//! The cursor on whole texts, against the plain reader and against `serde_json`.

mod common;

use common::{
  Random, documents,
  plain::{self, Token},
  rounds,
};
use jsonspan::{Checked, Cursor, Error, ErrorKind, Kind, Limits, Names};

/// Runs an operation. One that fails must not have moved the cursor.
fn run<'a, T>(
  cursor: &mut Cursor<'a>,
  operation: impl FnOnce(&mut Cursor<'a>) -> Result<T, Error>,
) -> Result<T, Error> {
  let before = (cursor.at(), cursor.depth());
  let result = operation(cursor);
  if result.is_err() {
    assert_eq!((cursor.at(), cursor.depth()), before, "failed and moved");
  }
  result
}

fn fault(error: Error) -> (ErrorKind, usize) {
  (error.kind(), error.offset())
}

/// The last byte in front of `at` that is no white space.
fn last(text: &str, at: usize) -> usize {
  text[..at].trim_end_matches([' ', '\t', '\n', '\r']).len() - 1
}

/// Reads the value that stands here as a reader without a schema does.
fn read(text: &str, cursor: &mut Cursor<'_>, tokens: &mut Vec<Token>) -> Result<(), Error> {
  let mut open = Vec::new();
  loop {
    let start = cursor.at();
    let kind = cursor.kind()?;
    let mut more = false;
    match kind {
      Kind::Object | Kind::Array => {
        tokens.push(Token::Open(start));
        let object = kind == Kind::Object;
        more = run(cursor, |cursor| {
          if object {
            cursor.enter_object()
          } else {
            cursor.enter_array()
          }
        })?;
        if more {
          open.push(object);
        } else {
          tokens.push(Token::Close(last(text, cursor.at())));
        }
      }
      Kind::Text => {
        let value = run(cursor, Cursor::text)?;
        assert_eq!(value.offset(), start);
        tokens.push(Token::Text(start, start + value.raw().len() + 2));
      }
      Kind::Number => {
        let value = run(cursor, Cursor::number)?;
        tokens.push(Token::Number(start, start + value.len()));
      }
      Kind::Bool => {
        let value = run(cursor, Cursor::bool)?;
        tokens.push(Token::Word(start, start + if value { 4 } else { 5 }));
      }
      Kind::Null => {
        assert!(run(cursor, Cursor::null)?);
        tokens.push(Token::Word(start, start + 4));
      }
    }
    while !more {
      let Some(&object) = open.last() else {
        return Ok(());
      };
      let at = cursor.at();
      more = run(cursor, |cursor| {
        if object {
          cursor.next_member()
        } else {
          cursor.next_element()
        }
      })?;
      if !more {
        tokens.push(Token::Close(at));
        open.pop();
      }
    }
    if open.last() == Some(&true) {
      let name = run(cursor, Cursor::key)?;
      let start = name.offset();
      tokens.push(Token::Name(start, start + name.raw().len() + 2));
    }
  }
}

/// The same tokens, or the same kind of error at the same byte.
#[test]
fn every_token_and_every_error() {
  let mut random = Random::new(1);
  let mut kinds = Vec::new();
  let mut accepted = 0;
  for _ in 0..rounds(60_000) {
    let text = documents::any(&mut random);
    let limits = documents::limits(&mut random);
    let (expected, broken) = plain::read(&text, limits);

    let mut cursor = Cursor::new(&text, limits);
    let mut tokens = Vec::new();
    let result = read(&text, &mut cursor, &mut tokens).and_then(|()| cursor.end());
    assert_eq!(result.err().map(fault), broken, "{text:?} with {limits:?}");
    let common = tokens.len().min(expected.len());
    assert_eq!(
      tokens[..common],
      expected[..common],
      "{text:?} with {limits:?}"
    );

    // One operation for all of it gives the same answer.
    let checked = Checked::new(&text, limits);
    assert_eq!(checked.err().map(fault), broken, "{text:?} with {limits:?}");

    match broken {
      Some((kind, _)) if !kinds.contains(&kind) => kinds.push(kind),
      Some(_) => {}
      None => {
        assert_eq!(tokens, expected, "{text:?}");
        assert_eq!(
          checked.unwrap().as_str(),
          text.trim_matches([' ', '\t', '\n', '\r'])
        );
        accepted += 1;
      }
    }
  }
  if !cfg!(miri) {
    // The texts have reached every kind of error that this way of reading has.
    assert_eq!(kinds.len(), 10, "{kinds:?}");
    assert!(accepted > 3000, "{accepted}");
  }
}

/// Where `check` accepts a value, `pass` ends at the same place. A value that nests too deep is too
/// deep for both, at the same bracket.
#[test]
fn passing_over_against_checking() {
  let mut random = Random::new(2);
  let mut unseen = 0;
  for _ in 0..rounds(40_000) {
    let text = documents::any(&mut random);
    let depth = random.pick(&[1, 2, 3, 5, 64]);
    let limits = Limits::new().with_depth(depth);
    let mut cursor = Cursor::new(&text, limits);
    // At the values that a reader of the whole text meets.
    loop {
      let mut passed = cursor.clone();
      let mut checked = cursor.clone();
      match (
        run(&mut passed, Cursor::pass),
        run(&mut checked, Cursor::check),
      ) {
        (result, Ok(value)) => {
          assert_eq!(result, Ok(()), "{text:?}");
          assert_eq!(
            (passed.at(), passed.depth()),
            (checked.at(), checked.depth()),
            "{text:?}"
          );
          assert_eq!(
            value.as_str().as_bytes().first(),
            text.as_bytes().get(cursor.at())
          );
        }
        (result, Err(error)) if error.kind() == ErrorKind::TooDeep => {
          assert_eq!(result, Err(error), "{text:?}");
        }
        (Ok(()), Err(_)) => unseen += 1,
        (Err(_), Err(_)) => {}
      }
      let inside = match cursor.kind() {
        Ok(Kind::Object) => cursor.enter_object().and_then(|more| {
          if more {
            cursor.key()?;
          }
          Ok(more)
        }),
        Ok(Kind::Array) => cursor.enter_array(),
        _ => break,
      };
      if inside != Ok(true) {
        break;
      }
    }
  }
  assert!(cfg!(miri) || unseen > 1000, "{unseen}");
}

static NAMES: Names<8> = Names::new([
  "a",
  "mm",
  "mean",
  "first",
  "sensor",
  "rainfall24",
  "",
  "k\u{e9}",
])
.unwrap();

/// `find` against a walk member by member, on valid texts: the same place, and `wanted` is asked for
/// every known name on the way, once and in order.
#[test]
fn finding_against_every_member() {
  let mut random = Random::new(3);
  let (mut found, mut left) = (0, 0);
  for _ in 0..rounds(60_000) {
    let text = documents::valid(&mut random);
    let depth = random.pick(&[2, 4, 64, 1024]);
    let mut cursor = Cursor::new(&text, Limits::new().with_depth(depth));
    // To the names of some object in the text.
    let mut at_name = false;
    for _ in 0..random.below(4) {
      at_name = false;
      match cursor.kind() {
        Ok(Kind::Object) => at_name = cursor.enter_object() == Ok(true),
        Ok(Kind::Array) if cursor.enter_array() == Ok(true) => continue,
        _ => {}
      }
      if !at_name || random.chance(50) {
        break;
      }
      cursor.key().unwrap();
      at_name = false;
    }
    if !at_name {
      continue;
    }

    let selection = random.next();
    let wanted = |number: usize| selection >> number & 1 == 1;

    let mut plain = cursor.clone();
    let mut expected_asked = Vec::new();
    let expected = loop {
      let name = plain.key().unwrap();
      if let Some(number) = NAMES.index_of(&name) {
        expected_asked.push(number);
        if wanted(number) {
          break Ok(Some(number));
        }
      }
      if let Err(error) = plain.check() {
        break Err(error);
      }
      if !plain.next_member().unwrap() {
        break Ok(None);
      }
    };

    let mut asked = Vec::new();
    let result = run(&mut cursor, |cursor| {
      cursor.find(&NAMES, |number| {
        asked.push(number);
        wanted(number)
      })
    });
    assert_eq!(result, expected, "{text:?}");
    assert_eq!(asked, expected_asked, "{text:?}");
    if result.is_ok() {
      assert_eq!(
        (cursor.at(), cursor.depth()),
        (plain.at(), plain.depth()),
        "{text:?}"
      );
    }
    match result {
      Ok(Some(_)) => found += 1,
      _ => left += 1,
    }
  }
  assert!(cfg!(miri) || found > 5000 && left > 5000, "{found} {left}");
}

/// A name with an escape means what it means, for `index_of` and for `Text::is`.
#[test]
fn names_by_their_meaning() {
  for (raw, number) in [
    ("mean", Some(2)),
    (r"m\u0065an", Some(2)),
    (r"k\u00e9", Some(7)),
    ("k", None),
  ] {
    let text = format!("{{\"{raw}\" : 1}}");
    let mut cursor = Cursor::new(&text, Limits::new());
    cursor.enter_object().unwrap();
    let mut found = cursor.clone();
    let name = cursor.key().unwrap();
    assert_eq!(NAMES.index_of(&name), number, "{raw}");
    assert_eq!(name.is("mean"), number == Some(2), "{raw}");
    for other in ["", "m", "mea", "moan", "means", "meaN"] {
      assert!(!name.is(other), "{raw} is not {other}");
    }
    assert_eq!(found.find(&NAMES, |_| true), Ok(number), "{raw}");
  }
}

/// What a random reader has kept of a text.
struct Kept {
  /// The text, with everything cut out that was passed over: a value becomes `null`, and names and
  /// elements go.
  text: String,
  open: Vec<bool>,
}

impl Kept {
  fn close(&mut self) {
    let object = self.open.pop().unwrap();
    self.text.push(if object { '}' } else { ']' });
  }

  /// In place of the members or elements that were passed over.
  fn cut(&mut self) {
    let object = *self.open.last().unwrap();
    self
      .text
      .push_str(if object { "\"\":null" } else { "null" });
  }
}

/// Reads, passes over, searches, leaves and finishes at random.
fn read_somehow(
  random: &mut Random,
  cursor: &mut Cursor<'_>,
  kept: &mut Kept,
) -> Result<(), Error> {
  loop {
    // At a value.
    let kind = cursor.kind()?;
    let mut inside = false;
    if random.chance(30) {
      run(cursor, Cursor::pass)?;
      kept.text.push_str("null");
    } else {
      match kind {
        Kind::Object | Kind::Array => {
          let object = kind == Kind::Object;
          kept.text.push(if object { '{' } else { '[' });
          kept.open.push(object);
          inside = run(cursor, |cursor| {
            if object {
              cursor.enter_object()
            } else {
              cursor.enter_array()
            }
          })?;
          if !inside {
            kept.close();
          }
        }
        Kind::Number => kept.text.push_str(run(cursor, Cursor::number)?),
        _ => kept.text.push_str(run(cursor, Cursor::check)?.as_str()),
      }
    }
    // Behind a value, until another one stands here.
    loop {
      if !inside {
        let Some(&object) = kept.open.last() else {
          return Ok(());
        };
        if random.chance(5) {
          run(cursor, Cursor::leave)?;
          kept.close();
          continue;
        }
        let more = run(cursor, |cursor| {
          if object {
            cursor.next_member()
          } else {
            cursor.next_element()
          }
        })?;
        if !more {
          kept.close();
          continue;
        }
        kept.text.push(',');
      }
      inside = false;
      // At a name or at an element.
      let object = kept.open.last() == Some(&true);
      match random.below(100) {
        0..4 => {
          run(cursor, Cursor::finish)?;
          kept.cut();
          while !kept.open.is_empty() {
            kept.close();
          }
          return Ok(());
        }
        4..12 => {
          run(cursor, Cursor::leave)?;
          kept.cut();
          kept.close();
          continue;
        }
        12..30 if object => {
          let selection = random.next();
          let wanted = |number: usize| selection >> number & 1 == 1;
          if run(cursor, |cursor| cursor.find(&NAMES, wanted))?.is_none() {
            kept.cut();
            kept.close();
            continue;
          }
          kept.text.push_str("\"found\":");
        }
        _ if object => {
          let name = run(cursor, Cursor::key)?;
          kept.text.push_str(&format!("\"{}\":", name.raw()));
        }
        _ => {}
      }
      break;
    }
  }
}

/// What an accepted text has proved, whatever was passed over in it.
///
/// - On any text: what is left when all that was passed over is cut out is valid JSON.
/// - On a valid text: it is refused only if it nests too deep, and then at the bracket where the
///   strict reader refuses it.
#[test]
fn what_is_accepted() {
  let mut random = Random::new(4);
  let (mut sound, mut unseen) = (0, 0);
  for _ in 0..rounds(80_000) {
    let text = documents::any(&mut random);
    let limits = Limits::new().with_depth(random.pick(&[1, 2, 3, 5, 30, 64, 1024]));
    let (_, broken) = plain::read(&text, limits.with_depth(1024));
    let (_, too_deep) = plain::read(&text, limits);

    let mut cursor = Cursor::new(&text, limits);
    let mut kept = Kept {
      text: String::new(),
      open: Vec::new(),
    };
    let result = read_somehow(&mut random, &mut cursor, &mut kept);
    if broken.is_none() {
      assert_eq!(result.err().map(fault), too_deep, "{text:?}");
    }
    if result.is_ok() {
      assert_eq!(cursor.depth(), 0);
      let rest = Checked::new(&kept.text, limits);
      assert!(rest.is_ok(), "{text:?} leaves {:?}: {rest:?}", kept.text);
      match broken {
        None => {
          assert_eq!(cursor.at(), text.len(), "{text:?}");
          sound += 1;
        }
        // `at` is where the reader has stopped, and the fault may lie behind it.
        Some((_, at)) => unseen += usize::from(at < cursor.at()),
      }
    }
  }
  assert!(
    cfg!(miri) || sound > 10_000 && unseen > 1000,
    "{sound} {unseen}"
  );
}

/// Several values in one text. Each is read in its own way, and then the cursor stands on the next.
#[test]
fn several_values() {
  let mut random = Random::new(5);
  for _ in 0..rounds(20_000) {
    let mut text = String::new();
    let mut starts = Vec::new();
    for _ in 0..2 + random.below(4) {
      let value = documents::valid(&mut random);
      let value = value.trim_matches([' ', '\t', '\n', '\r']);
      // A number or a word would run into the next one.
      if value.starts_with(['{', '[', '"']) {
        starts.push(text.len());
        text.push_str(value);
        text.push_str(random.pick(&["", "", " ", "\n", " \r\n\t "]));
      }
    }
    let whole = text.len();
    // A broken one behind them spoils none.
    if random.chance(50) {
      text.push_str(random.pick(&["\"", "{\"a", "[\"\\", "}", "x"]));
    }
    let mut cursor = Cursor::new(&text, Limits::new().with_depth(1024));
    for &start in &starts {
      assert_eq!((cursor.at(), cursor.depth()), (start, 0), "{text:?}");
      match random.below(4) {
        0 => cursor.pass().unwrap(),
        1 => {
          cursor.check().unwrap();
        }
        2 => read(&text, &mut cursor, &mut Vec::new()).unwrap(),
        _ => {
          for _ in 0..random.below(4) {
            let more = match cursor.kind().unwrap() {
              Kind::Object => cursor.enter_object().unwrap() && cursor.key().is_ok(),
              Kind::Array => cursor.enter_array().unwrap(),
              _ => false,
            };
            if !more {
              break;
            }
          }
          if cursor.at() == start {
            cursor.pass().unwrap();
          }
          cursor.finish().unwrap();
        }
      }
    }
    assert_eq!((cursor.at(), cursor.depth()), (whole, 0), "{text:?}");
  }
}

/// Any operation at any place: an error or an answer, and never a panic. This runs with checks for
/// an overflow, which a count below zero would be.
#[test]
fn wrong_use() {
  let mut random = Random::new(6);
  for _ in 0..rounds(60_000) {
    let text = documents::any(&mut random);
    let limits = documents::limits(&mut random);
    let mut cursor = Cursor::new(&text, limits);
    for _ in 0..16 {
      let result = run(&mut cursor, |cursor| match random.below(21) {
        0 => cursor.enter_object().map(drop),
        1 => cursor.enter_array().map(drop),
        2 | 3 => cursor.next_member().map(drop),
        4 | 5 => cursor.next_element().map(drop),
        6 => cursor.key().map(drop),
        7 => cursor.text().map(drop),
        8 => cursor.bool().map(drop),
        9 => cursor.null().map(drop),
        10 => cursor.number().map(drop),
        11 => cursor.int::<i64>().map(drop),
        12 => cursor.digits::<u64>().map(drop),
        13 => cursor.quoted_number().map(drop),
        14 => cursor.quoted_int::<u8>().map(drop),
        15 => cursor.quoted_digits::<u128>().map(drop),
        16 => cursor.pass(),
        17 => cursor.check().map(drop),
        18 => cursor.leave(),
        19 => cursor.finish(),
        _ => cursor.find(&NAMES, |number| number != 3).map(drop),
      });
      if let Err(error) = result {
        assert!(error.offset() <= text.len(), "{text:?}: {error}");
      }
      assert!(
        cursor.at() <= text.len() && cursor.depth() <= limits.depth(),
        "{text:?}"
      );
    }
  }
}

/// A comma promises that something follows, and the operation that passes it looks whether it does.
#[test]
fn behind_a_comma() {
  let fails = |text: &str, at: usize, object: bool| {
    let mut cursor = Cursor::new(text, Limits::new());
    if object {
      cursor.enter_object().unwrap();
      cursor.key().unwrap();
    } else {
      cursor.enter_array().unwrap();
    }
    cursor.pass().unwrap();
    let result = run(&mut cursor, |cursor| {
      if object {
        cursor.next_member()
      } else {
        cursor.next_element()
      }
    });
    let kind = if at < text.len() {
      ErrorKind::UnexpectedByte
    } else {
      ErrorKind::UnexpectedEnd
    };
    assert_eq!(result.map_err(fault), Err((kind, at)), "{text}");
  };
  fails("[1,]", 3, false);
  fails("[1, }", 4, false);
  fails("[1,", 3, false);
  fails("[1}", 2, false);
  fails(r#"{"a":1,}"#, 7, true);
  fails(r#"{"a":1, 2}"#, 8, true);
  fails(r#"{"a":1,  "#, 9, true);
  fails(r#"{"a":1]"#, 6, true);
}

/// With nothing open, no comma belongs here, no closing bracket, and no name.
#[test]
fn with_nothing_open() {
  // Behind them stands enough for a look at 16 bytes.
  for text in [", 1", "}", "]", "\"a\":1}", "\"b\":1}"] {
    let text = format!("{text}{:16}", "");
    let cursor = Cursor::new(&text, Limits::new());
    let expected = Err((ErrorKind::UnexpectedByte, 0));
    let member = run(&mut cursor.clone(), Cursor::next_member);
    assert_eq!(member.map_err(fault), expected, "{text}");
    let element = run(&mut cursor.clone(), Cursor::next_element);
    assert_eq!(element.map_err(fault), expected, "{text}");
    let found = run(&mut cursor.clone(), |cursor| cursor.find(&NAMES, |_| true));
    assert_eq!(found.map(drop).map_err(fault), expected.map(drop), "{text}");
    // To leave what is not open is no error, and does nothing.
    let mut left = cursor.clone();
    assert_eq!((left.leave(), left.finish()), (Ok(()), Ok(())));
    assert_eq!((left.at(), left.depth()), (0, 0));
  }
}

/// Between quotes the grammar is the same, and what breaks it is reported at its byte.
#[test]
fn quoted_numbers() {
  const BYTES: [char; 9] = ['0', '1', '9', '-', '.', 'e', '+', ' ', '\\'];
  let mut texts = vec![String::new()];
  for _ in 0..if cfg!(miri) { 2 } else { 5 } {
    for inside in &texts {
      let text = format!("\"{inside}\"");
      let mut quoted = Cursor::new(&text, Limits::new());
      let result = run(&mut quoted, Cursor::quoted_number).map_err(fault);
      // The same without quotes, where a number may end anywhere.
      let bare = if inside.starts_with(' ') {
        Err((ErrorKind::UnexpectedByte, 0))
      } else {
        Cursor::new(inside, Limits::new()).number().map_err(fault)
      };
      let expected = match bare {
        Ok(number) if number.len() == inside.len() => Ok(inside.as_str()),
        Ok(number) => Err((ErrorKind::InvalidNumber, 1 + number.len())),
        Err((_, at)) => Err((ErrorKind::InvalidNumber, 1 + at)),
      };
      assert_eq!(result, expected, "{text}");
      // The text's end instead of the quote.
      let cut = &text[..text.len() - 1];
      let result = Cursor::new(cut, Limits::new())
        .quoted_number()
        .map_err(fault);
      let expected = match expected {
        Err((_, at)) if at < cut.len() => expected,
        _ => Err((ErrorKind::UnexpectedEnd, cut.len())),
      };
      assert_eq!(result, expected, "{cut}");
    }
    texts = texts
      .iter()
      .flat_map(|text| BYTES.map(|byte| format!("{text}{byte}")))
      .collect();
  }
}

/// Of a number, only `null` and a text are asked in vain without an error.
#[test]
fn another_kind() {
  let kinds = [
    ("{}", Kind::Object),
    ("[]", Kind::Array),
    ("\"1\"", Kind::Text),
    ("1", Kind::Number),
    ("true", Kind::Bool),
    ("null", Kind::Null),
  ];
  for (text, kind) in kinds {
    let cursor = Cursor::new(text, Limits::new());
    assert_eq!(cursor.kind(), Ok(kind));
    let ask = |wanted: Kind, result: Result<(), Error>| {
      let expected = if kind == wanted {
        Ok(())
      } else {
        Err((ErrorKind::WrongKind, 0))
      };
      assert_eq!(result.map_err(fault), expected, "{text} for {wanted:?}");
    };
    ask(Kind::Object, cursor.clone().enter_object().map(drop));
    ask(Kind::Array, cursor.clone().enter_array().map(drop));
    ask(Kind::Text, cursor.clone().text().map(drop));
    ask(Kind::Text, cursor.clone().quoted_number().map(drop));
    ask(Kind::Text, cursor.clone().quoted_int::<u8>().map(drop));
    ask(Kind::Number, cursor.clone().number().map(drop));
    ask(Kind::Number, cursor.clone().int::<u8>().map(drop));
    ask(Kind::Number, cursor.clone().digits::<u64>().map(drop));
    ask(Kind::Bool, cursor.clone().bool().map(drop));
    assert_eq!(cursor.clone().null(), Ok(kind == Kind::Null));
  }
  for text in ["", " ", "x", "+1", "}", ","] {
    let cursor = Cursor::new(text, Limits::new());
    let expected = if text.trim().is_empty() {
      (ErrorKind::UnexpectedEnd, text.len())
    } else {
      (ErrorKind::UnexpectedByte, 0)
    };
    assert_eq!(cursor.kind().map_err(fault), Err(expected), "{text:?}");
    assert_eq!(
      cursor.clone().null().map_err(fault),
      Err(expected),
      "{text:?}"
    );
    assert_eq!(
      cursor.clone().text().map(drop).map_err(fault),
      Err(expected),
      "{text:?}"
    );
    assert_eq!(
      cursor.clone().pass().map_err(fault),
      Err(expected),
      "{text:?}"
    );
  }
}

/// Bytes are text or an error at the first byte that is none.
#[test]
fn bytes_that_are_text_and_others() {
  let mut random = Random::new(7);
  for _ in 0..rounds(20_000) {
    let mut bytes = documents::valid(&mut random).into_bytes();
    if random.chance(60) {
      let at = random.below(bytes.len());
      bytes[at] = random.pick(&[0x80, 0xBF, 0xC3, 0xE6, 0xF0, 0xFF]);
    }
    let cursor = Cursor::from_utf8(&bytes, Limits::new());
    match std::str::from_utf8(&bytes) {
      Ok(text) => {
        let plain = Cursor::new(text, Limits::new());
        assert_eq!(cursor.unwrap().at(), plain.at());
      }
      Err(error) => {
        let expected = (ErrorKind::InvalidUtf8, error.valid_up_to());
        assert_eq!(cursor.map(drop).map_err(fault), Err(expected));
      }
    }
  }
}

/// The same value as `serde_json` gives.
fn assert_value(cursor: &mut Cursor<'_>, value: &serde_json::Value) {
  use serde_json::Value;

  match value {
    Value::Null => assert_eq!(cursor.null(), Ok(true)),
    Value::Bool(value) => assert_eq!(cursor.bool().as_ref(), Ok(value)),
    Value::Number(value) => {
      // It is free in how it writes a power.
      let plain = |number: &str| number.to_lowercase().replace('+', "");
      assert_eq!(plain(cursor.number().unwrap()), plain(&value.to_string()));
    }
    Value::String(value) => {
      let text = cursor.text().unwrap();
      assert!(text.is(value), "{text:?} is not {value:?}");
    }
    Value::Array(elements) => {
      let mut more = cursor.enter_array().unwrap();
      for element in elements {
        assert!(more);
        assert_value(cursor, element);
        more = cursor.next_element().unwrap();
      }
      assert!(!more);
    }
    Value::Object(members) => {
      // Of names that come twice, `serde_json` keeps the last.
      let mut values = std::collections::BTreeMap::new();
      let mut more = cursor.enter_object().unwrap();
      while more {
        let mut name = String::new();
        for piece in cursor.key().unwrap().pieces() {
          match piece {
            jsonspan::Piece::Run(run) => name.push_str(run),
            jsonspan::Piece::Char(character) => name.push(character),
          }
        }
        values.insert(name, cursor.clone());
        cursor.pass().unwrap();
        more = cursor.next_member().unwrap();
      }
      assert!(values.keys().eq(members.keys()), "{values:?}");
      for (name, mut value) in values {
        assert_value(&mut value, &members[&name]);
      }
    }
  }
}

#[test]
#[cfg_attr(miri, ignore = "the plain reader is compared there")]
fn against_serde_json() {
  let mut random = Random::new(8);
  let mut accepted = 0;
  for _ in 0..60_000 {
    let text = documents::any(&mut random);
    // `serde_json` stops at 128 levels.
    let limits = Limits::new().with_depth(127);
    let ours = Checked::new(&text, limits).map_err(fault);
    if let Err((ErrorKind::TooDeep, _)) = ours {
      continue;
    }
    match serde_json::from_str::<serde_json::Value>(&text) {
      Ok(value) => {
        assert!(ours.is_ok(), "{text:?}: {ours:?}");
        assert_value(&mut Cursor::new(&text, limits), &value);
        accepted += 1;
      }
      Err(error) => assert!(ours.is_err(), "{text:?}: {error}"),
    }
  }
  assert!(accepted > 10_000, "{accepted}");
}
