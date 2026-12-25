//! JSONTestSuite: what every parser has to accept (`y_`) and to refuse (`n_`), and what this one
//! does where RFC 8259 leaves it open (`i_`).

mod rows;

use jsonspan::{Cursor, Error, ErrorKind, Kind, Limits};
use rows::ROWS;

/// Checks the whole text in one operation.
fn check(text: &[u8], limits: Limits) -> Result<(), Error> {
  let mut cursor = Cursor::from_utf8(text, limits)?;
  cursor.check()?;
  cursor.end()
}

/// Reads the whole text, operation by operation.
fn read(text: &[u8], limits: Limits) -> Result<(), Error> {
  let mut cursor = Cursor::from_utf8(text, limits)?;
  let mut open = Vec::new();
  loop {
    let mut more = false;
    match cursor.kind()? {
      Kind::Object => {
        more = cursor.enter_object()?;
        open.extend(more.then_some(true));
      }
      Kind::Array => {
        more = cursor.enter_array()?;
        open.extend(more.then_some(false));
      }
      Kind::Text => {
        cursor.text()?;
      }
      Kind::Number => {
        cursor.number()?;
      }
      Kind::Bool => {
        cursor.bool()?;
      }
      Kind::Null => assert!(cursor.null()?),
    }
    while !more {
      more = match open.last() {
        Some(true) => cursor.next_member()?,
        Some(false) => cursor.next_element()?,
        None => return cursor.end(),
      };
      if !more {
        open.pop();
      }
    }
    if open.last() == Some(&true) {
      cursor.key()?;
    }
  }
}

fn both(text: &[u8], limits: Limits) -> Option<(ErrorKind, usize)> {
  let fault = |error: Error| (error.kind(), error.offset());
  let checked = check(text, limits).err().map(fault);
  assert_eq!(read(text, limits).err().map(fault), checked);
  checked
}

#[test]
fn every_row() {
  for &(name, text, expected) in ROWS {
    match name.as_bytes()[0] {
      b'y' => assert_eq!(expected, None, "{name}"),
      b'n' => assert_ne!(expected, None, "{name}"),
      _ => {}
    }
    assert_eq!(both(text, Limits::new()), expected, "{name}");
  }
  assert_eq!(ROWS.len(), 316);
}

/// `n_structure_100000_opening_arrays` and `n_structure_open_array_object`: refused at the bracket
/// that goes too far, with nothing read behind it.
#[test]
fn the_two_large_ones() {
  let arrays = "[".repeat(100_000);
  assert_eq!(
    both(arrays.as_bytes(), Limits::new()),
    Some((ErrorKind::TooDeep, 64))
  );
  let deepest = Limits::new().with_depth(Limits::MAX_DEPTH);
  assert_eq!(Limits::new().with_depth(u32::MAX), deepest);
  assert_eq!(
    both(arrays.as_bytes(), deepest),
    Some((ErrorKind::TooDeep, 1024))
  );
  let objects = "[{\"\":".repeat(50_000);
  assert_eq!(
    both(objects.as_bytes(), Limits::new()),
    Some((ErrorKind::TooDeep, 160))
  );
}

/// `i_structure_500_nested_arrays` is refused for its depth alone.
#[test]
fn five_hundred_levels() {
  let text = ["[".repeat(500), "]".repeat(500)].concat();
  assert_eq!(both(text.as_bytes(), Limits::new().with_depth(500)), None);
  let fault = Some((ErrorKind::TooDeep, 499));
  assert_eq!(both(text.as_bytes(), Limits::new().with_depth(499)), fault);
}
