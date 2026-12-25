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
//! In a debug build the attribute is off, because panics are left there that the optimizer removes.

use std::hint::black_box;

/// One shim: `#[no_panic]` in a release build, never inlined, its answer through `black_box`.
macro_rules! shim {
  ($(#[$meta:meta])* fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty $body:block) => {
    $(#[$meta])*
    #[cfg_attr(not(debug_assertions), no_panic::no_panic)]
    #[inline(never)]
    fn $name($($arg: $ty),*) -> $ret {
      // Its own name: no two shims compile to the same code, so none is merged into another.
      black_box(stringify!($name));
      black_box($body)
    }
  };
}

shim! {
  /// Has to link: the optimizer sees that this cannot panic.
  fn shim_truth(input: &[u8]) -> u8 {
    if input.is_empty() { 0 } else { input[0] }
  }
}

#[cfg(feature = "lie")]
shim! {
  /// Must not link: the length of `input` is not known, so the check of the bound stays.
  fn shim_lie(input: &[u8]) -> u8 {
    input[0]
  }
}

/// Every shim that has to link, by name.
const SHIMS: &[&str] = &["shim_truth"];

fn main() {
  if std::env::args().nth(1).as_deref() == Some("--list") {
    for name in SHIMS {
      println!("{name}");
    }
    return;
  }
  for input in [&b""[..], b"[]", br#"{"a":1}"#] {
    black_box(shim_truth(black_box(input)));
    #[cfg(feature = "lie")]
    black_box(shim_lie(black_box(input)));
  }
  println!("{} shims ran", SHIMS.len());
}
