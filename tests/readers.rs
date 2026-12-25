//! Three readers as a generator writes them: the usual order first and then any other, a selection
//! that is known only when the program runs, and a tag that may stand behind its data.
//!
//! The messages are those of a net of weather stations, made up.

use jsonspan::{Cursor, Digits, Error, ErrorKind, Limits, Names, Text, Word};

static BODY: Names<6> = Names::new(["sensor", "range", "mean", "first", "when", "num"]).unwrap();
const SENSOR: Word = Word::new("sensor").unwrap();
const RANGE: Word = Word::new("range").unwrap();
const MEAN: Word = Word::new("mean").unwrap();

static OUTER: Names<2> = Names::new(["station", "body"]).unwrap();
const TAG: Word = Word::new("station").unwrap();
const DATA: Word = Word::new("body").unwrap();

#[derive(Debug, PartialEq)]
pub enum ReadError {
  Json(ErrorKind, usize),
  /// A name comes twice. The offset is that of the second one.
  Twice(usize),
  Missing,
}

impl From<Error> for ReadError {
  fn from(error: Error) -> Self {
    Self::Json(error.kind(), error.offset())
  }
}

/// Fills a field that has to be empty.
fn once<T>(field: Option<T>, value: T, name: &Text<'_>) -> Result<Option<T>, ReadError> {
  match field {
    Some(_) => Err(ReadError::Twice(name.offset())),
    None => Ok(Some(value)),
  }
}

fn need<T>(field: Option<T>) -> Result<T, ReadError> {
  field.ok_or(ReadError::Missing)
}

type Number = Digits<u64>;

#[derive(Debug)]
pub struct Gauge<'a> {
  sensor: Text<'a>,
  range: [Number; 2],
  mean: Number,
}

/// An array of exactly two.
fn read_range(c: &mut Cursor<'_>) -> Result<[Number; 2], ReadError> {
  if !c.enter_array()? {
    return Err(ReadError::Missing);
  }
  let low = c.quoted_digits::<u64>()?;
  if !c.next_element()? {
    return Err(ReadError::Missing);
  }
  let high = c.quoted_digits::<u64>()?;
  if c.next_element()? {
    c.leave()?;
  }
  Ok([low, high])
}

/// Three fields, first in the order in which the sender usually writes them, then in any order and
/// any spelling.
pub fn read_gauge<'a>(cursor: &mut Cursor<'a>) -> Result<Gauge<'a>, ReadError> {
  let mut c = cursor.clone(); // a copy, so that it lives in registers
  let (mut sensor, mut range, mut mean) = (None, None, None);
  let mut more = c.enter_object()?;

  // One guess for each wanted field. A wrong guess costs one compare.
  if more && c.key_is(&SENSOR) {
    sensor = Some(c.text()?);
    more = c.next_member()?;
  }
  if more && c.key_is(&RANGE) {
    range = Some(read_range(&mut c)?);
    more = c.next_member()?;
  }
  if more && c.key_is(&MEAN) {
    mean = Some(c.quoted_digits::<u64>()?);
    more = c.next_member()?;
  }

  while more {
    let name = c.key()?;
    // Always this, and never a second row of `key_is`.
    match BODY.index_of(&name) {
      Some(0) => sensor = once(sensor, c.text()?, &name)?,
      Some(1) => range = once(range, read_range(&mut c)?, &name)?,
      Some(2) => mean = once(mean, c.quoted_digits::<u64>()?, &name)?,
      _ => c.pass()?, // `check()` for a reader that has to be strict
    }
    more = c.next_member()?;
  }
  *cursor = c; // only now: an error has moved nothing
  Ok(Gauge {
    sensor: need(sensor)?,
    range: need(range)?,
    mean: need(mean)?,
  })
}

/// Fields that a mask selects when the program runs, here the third and the fourth, and the end of
/// the message without a look at the rest. The mask that comes back says what has not come.
fn read_selected(
  c: &mut Cursor<'_>,
  selected: u64,
) -> Result<(Option<Number>, Option<Number>, u64), ReadError> {
  let (mut mean, mut first) = (None, None);
  let (mut missing, mut more) = (selected, c.enter_object()?);
  while more {
    let Some(i) = c.find(&BODY, |i| missing >> i & 1 != 0)? else {
      break; // the object is left
    };
    match i {
      2 => mean = Some(c.quoted_digits::<u64>()?),
      _ => first = Some(c.quoted_digits::<u64>()?),
    }
    missing &= !(1 << i);
    if missing == 0 {
      c.leave()?;
      break;
    }
    more = c.next_member()?;
  }
  c.finish()?; // the brackets have closed; `missing` says what did not come
  Ok((mean, first, missing))
}

/// A tag that says how the data is to be read, before it or behind it.
fn read_tagged<'a>(c: &mut Cursor<'a>) -> Result<Gauge<'a>, ReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  while more {
    if c.key_is(&DATA) {
      body = Some(c.clone()); // the clone is the bookmark
      c.pass()?;
    } else if c.key_is(&TAG) {
      station = Some(c.text()?);
    } else {
      let name = c.key()?; // another name, or one of these two in another spelling
      match OUTER.index_of(&name) {
        Some(0) => station = Some(c.text()?),
        Some(_) => {
          body = Some(c.clone());
          c.pass()?;
        }
        None => c.pass()?,
      }
    }
    more = c.next_member()?;
  }
  match need(station)? {
    station if station.is("gauge") => read_gauge(&mut need(body)?),
    _ => Err(ReadError::Missing),
  }
}

/// 138 bytes.
const MESSAGE: &str = r#"{"station":"gauge","body":{"sensor":"ABC","range":["14.3047","120.5"],"mean":"14.3161","first":"688.11","when":1766500000000,"num":77123}}"#;

fn assert_gauge(gauge: &Gauge<'_>) {
  assert!(gauge.sensor.is("ABC"));
  assert_eq!(
    gauge.range,
    [Digits::new(false, 143_047, 4), Digits::new(false, 1205, 1)]
  );
  assert_eq!(gauge.mean, Digits::new(false, 143_161, 4));
}

#[test]
fn the_message() {
  assert_eq!(MESSAGE.len(), 138);
  assert_gauge(&read_tagged(&mut Cursor::new(MESSAGE, Limits::new())).unwrap());
}

/// The same body in other orders and spellings.
#[test]
fn any_order_and_any_spelling() {
  for body in [
    r#"{"sensor":"ABC","range":["14.3047","120.5"],"mean":"14.3161"}"#,
    r#"{"mean":"14.3161","num":1,"range":["14.3047","120.5"],"sensor":"ABC"}"#,
    r#"{ "sensor" : "ABC" , "range" : [ "14.3047" , "120.5" ] , "mean" : "14.3161" }"#,
    r#"{"sens\u006fr":"\u0041BC","other":{"mean":"0"},"range":["14.3047","120.5","7"],"\u006dean":"14.3161"}"#,
  ] {
    let mut cursor = Cursor::new(body, Limits::new());
    assert_gauge(&read_gauge(&mut cursor).unwrap());
    assert_eq!((cursor.at(), cursor.end()), (body.len(), Ok(())));
  }
}

#[test]
fn a_tag_in_front_and_behind_and_with_another_spelling() {
  let body = r#"{"sensor":"ABC","range":["14.3047","120.5"],"mean":"14.3161"}"#;
  for message in [
    format!(r#"{{"body":{body},"station":"gauge"}}"#),
    format!(r#"{{"body" :{body},"station" :"gauge"}}"#),
    format!(r#"{{"b\u006fdy":{body},"more":[{{}}],"stati\u006fn":"gaug\u0065"}}"#),
  ] {
    assert_gauge(&read_tagged(&mut Cursor::new(&message, Limits::new())).unwrap());
  }
}

#[test]
fn a_selection() {
  let mut cursor = Cursor::new(MESSAGE, Limits::new());
  cursor.enter_object().unwrap();
  assert_eq!(cursor.find(&OUTER, |i| i == 1), Ok(Some(1)));
  let mean = Digits::new(false, 143_161, 4);
  let first = Digits::new(false, 68_811, 2);

  // The body of a message, and the whole message ends with it.
  let selected = read_selected(&mut cursor, 0b00_1100).unwrap();
  assert_eq!(selected, (Some(mean), Some(first), 0));
  assert_eq!((cursor.at(), cursor.depth()), (MESSAGE.len(), 0));

  let mut cursor = Cursor::new(r#"{"first":"688.11","num":{"mean":"1"}} {}"#, Limits::new());
  let selected = read_selected(&mut cursor, 0b00_1100).unwrap();
  assert_eq!(selected, (None, Some(first), 0b00_0100));
  assert_eq!(cursor.at(), 38);
}

#[test]
fn errors_have_their_place_and_move_nothing() {
  for (body, error) in [
    (r#"{"sensor":"A","sensor":"B"}"#, ReadError::Twice(14)),
    (r#"{"sensor":"A"}"#, ReadError::Missing),
    (r#"{"sensor":7}"#, ReadError::Json(ErrorKind::WrongKind, 10)),
    (
      r#"{"mean":"1.x"}"#,
      ReadError::Json(ErrorKind::InvalidNumber, 11),
    ),
    (
      r#"{"sensor":"A""#,
      ReadError::Json(ErrorKind::UnexpectedEnd, 13),
    ),
  ] {
    let mut cursor = Cursor::new(body, Limits::new());
    assert_eq!(read_gauge(&mut cursor).unwrap_err(), error, "{body}");
    assert_eq!(
      cursor.at(),
      if error == ReadError::Missing {
        body.len()
      } else {
        0
      },
      "{body}"
    );
  }
}
