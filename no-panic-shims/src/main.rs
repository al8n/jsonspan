//! The promise that nothing in jsonspan panics, for the linker to judge.
//!
//! Each public function stands below in a shim that is marked `#[no_panic]`. If a panic is left in
//! a shim after optimization, the shim refers to a symbol that nobody defines, the release build
//! does not link, and the error names the shim.
//!
//! A link says something only about what the linker was handed. So every shim is called, is never
//! inlined and gives its answer through `black_box`, and `ci/no_panic_shims.py` looks for each one
//! by name in the binary's symbols. Two shims are controls, for the check itself: `shim_truth` has
//! to link, and `shim_lie`, behind the feature `lie`, must not.
//!
//! `Names::new` and `Word::new` are not here. They are for constants, and there a panic is an error
//! of the compiler. The printing of errors and names is not here either, because it goes through
//! `core::fmt`.
//!
//! In a debug build the attribute is off, because panics are left there that the optimizer removes.

use std::hint::black_box;

use jsonspan::{Checked, Cursor, Digits, Error, Kind, Limits, Names, Word, escaped, is_template};

static FEW: Names<3> = Names::new(["sensor", "range", "mean"]).unwrap();
static MANY: Names<41> = Names::new([
  "a0", "a1", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9", "b0", "b1", "b2", "b3", "b4", "b5",
  "b6", "b7", "b8", "b9", "c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9", "d0", "d1",
  "d2", "d3", "d4", "d5", "d6", "d7", "d8", "d9", "e0",
])
.unwrap();
static MEAN: Word = Word::new("mean").unwrap();

/// Declares a shim for each function of a cursor and of a text, `SHIMS` with their names, and
/// `call_every_shim`. So none can be declared and left uncalled.
macro_rules! shims {
  (
    cursor {$($of_cursor:ident: $cursor_ret:ty = |$cursor:ident| $cursor_body:expr;)*}
    text {$($of_text:ident: $text_ret:ty = |$text:ident| $text_body:expr;)*}
  ) => {
    $(
      #[cfg_attr(not(debug_assertions), no_panic::no_panic)]
      #[inline(never)]
      fn $of_cursor($cursor: &mut Cursor<'_>) -> $cursor_ret {
        // Its own name: no two shims compile to the same code, so none is merged into another.
        black_box(stringify!($of_cursor));
        black_box($cursor_body)
      }
    )*

    $(
      #[cfg_attr(not(debug_assertions), no_panic::no_panic)]
      #[inline(never)]
      fn $of_text($text: &str) -> $text_ret {
        black_box(stringify!($of_text));
        black_box($text_body)
      }
    )*

    /// Every shim that has to link, by name.
    const SHIMS: &[&str] = &[$(stringify!($of_cursor),)* $(stringify!($of_text),)*];

    fn call_every_shim(cursor: &Cursor<'_>, text: &str) {
      $(let _ = black_box($of_cursor(&mut black_box(cursor.clone())));)*
      $(let _ = black_box($of_text(black_box(text)));)*
    }
  };
}

shims! {
  cursor {
    shim_kind: Result<Kind, Error> = |cursor| cursor.kind();
    shim_end: Result<(), Error> = |cursor| cursor.end();
    shim_clone: usize = |cursor| cursor.clone().at();
    shim_enter_object: Result<bool, Error> = |cursor| cursor.enter_object();
    shim_next_member: Result<bool, Error> = |cursor| cursor.next_member();
    shim_enter_array: Result<bool, Error> = |cursor| cursor.enter_array();
    shim_next_element: Result<bool, Error> = |cursor| cursor.next_element();
    shim_key_is: bool = |cursor| cursor.key_is(&MEAN);
    shim_key: Result<usize, Error> = |cursor| cursor.key().map(|name| name.offset());
    shim_text_is: bool = |cursor| cursor.text_is(&MEAN);
    shim_text: Result<usize, Error> = |cursor| cursor.text().map(|text| text.raw().len());
    shim_text_means: Result<bool, Error> = |cursor| cursor.text().map(|text| text.is("mean"));
    shim_text_pieces: Result<usize, Error> = |cursor| cursor.text().map(|text| text.pieces().count());
    shim_index_of_few: Result<Option<usize>, Error> = |cursor| {
      cursor.text().map(|text| FEW.index_of(&text))
    };
    shim_index_of_many: Result<Option<usize>, Error> = |cursor| {
      cursor.text().map(|text| MANY.index_of(&text))
    };
    shim_bool: Result<bool, Error> = |cursor| cursor.bool();
    shim_null: Result<bool, Error> = |cursor| cursor.null();
    shim_number: Result<usize, Error> = |cursor| cursor.number().map(str::len);
    shim_int_u8: Result<u8, Error> = |cursor| cursor.int();
    shim_int_i64: Result<i64, Error> = |cursor| cursor.int();
    shim_int_u128: Result<u128, Error> = |cursor| cursor.int();
    shim_int_i128: Result<i128, Error> = |cursor| cursor.int();
    shim_digits_u64: Result<Digits<u64>, Error> = |cursor| cursor.digits();
    shim_digits_u128: Result<Digits<u128>, Error> = |cursor| cursor.digits();
    shim_quoted_number: Result<usize, Error> = |cursor| cursor.quoted_number().map(str::len);
    shim_quoted_int: Result<u64, Error> = |cursor| cursor.quoted_int();
    shim_quoted_digits: Result<Digits<u64>, Error> = |cursor| cursor.quoted_digits();
    shim_pass: Result<(), Error> = |cursor| cursor.pass();
    shim_check: Result<usize, Error> = |cursor| cursor.check().map(|value| value.as_str().len());
    shim_find: Result<Option<usize>, Error> = |cursor| cursor.find(&FEW, |number| number != 1);
    shim_leave: Result<(), Error> = |cursor| cursor.leave();
    shim_finish: Result<(), Error> = |cursor| cursor.finish();
  }
  text {
    shim_truth: u8 = |text| if text.is_empty() { 0 } else { text.as_bytes()[0] };
    shim_new: usize = |text| Cursor::new(text, Limits::new()).at();
    shim_from_utf8: Result<usize, Error> = |text| {
      Cursor::from_utf8(text.as_bytes(), Limits::new()).map(|cursor| cursor.at())
    };
    shim_checked: Result<usize, Error> = |text| {
      Checked::new(text, Limits::new()).map(|value| value.as_str().len())
    };
    shim_escaped: usize = |text| escaped(text).map(str::len).sum();
    shim_is_template: bool = |text| is_template(&[text]);
  }
}

/// Must not link: the length of `text` is not known, so the check of the bound stays.
#[cfg(feature = "lie")]
#[cfg_attr(not(debug_assertions), no_panic::no_panic)]
#[inline(never)]
fn shim_lie(text: &str) -> u8 {
  text.as_bytes()[0]
}

fn main() {
  if std::env::args().nth(1).as_deref() == Some("--list") {
    for name in SHIMS {
      println!("{name}");
    }
    return;
  }
  const TEXTS: [&str; 8] = [
    "",
    " ",
    r#"{"mean":{"sensor":[1,"\u00e9\n",true]},"m\u0065an":"14.3161","sensor":null}"#,
    r#"[[],{},"mean","",-0,1.5e-3,18446744073709551616,"7","x\q"]"#,
    "true",
    "\"\u{1f600}\\",
    "[[[[{\"a\"",
    "x",
  ];
  let mut calls = 0;
  for text in TEXTS {
    let mut cursor = Cursor::new(text, Limits::new());
    // At the first tokens, and once behind an error.
    for _ in 0..8 {
      call_every_shim(&cursor, text);
      calls += SHIMS.len();
      let moved = cursor
        .enter_object()
        .is_ok_and(|more| more && cursor.key().is_ok())
        || cursor.enter_array().is_ok()
        || cursor.pass().is_ok() && cursor.next_element().is_ok()
        || cursor.next_member().is_ok();
      if !moved {
        break;
      }
    }
    #[cfg(feature = "lie")]
    if !text.is_empty() {
      black_box(shim_lie(black_box(text)));
    }
  }
  println!("{} shims, {calls} calls", SHIMS.len());
}
