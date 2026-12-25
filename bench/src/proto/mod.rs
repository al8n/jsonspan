//! Prototype copy of `jsonspan` extended with `memspan`-backed 64-byte masks (`D`, `P`, `S`, and
//! `D, known CPU`).

mod checked;
mod cursor;
mod error;
mod escape;
mod exact;
mod inline;
mod limits;
pub mod masks;
mod names;
mod number;
mod scan;
mod template;
mod text;

pub use checked::Checked;
pub use cursor::{Cursor, Kind};
pub use error::{Error, ErrorKind};
pub use escape::{Escaped, escaped};
pub use exact::Closed;
pub use limits::Limits;
pub use masks::{
  Closes, Direct, DirectKnown, DirectTier, Ends, IndexBuf, Mode, NOWHERE, Opens, Plain, PlainTier,
  StoredPlace, StoredQuotes, Words, close_by_masks, disasm_fill_blocks_baseline,
  disasm_look_64_baseline, fill_blocks, find_by_masks, inside, look_64, string_by_masks,
};
pub use names::{Names, Word};
pub use number::{Digits, Int, Unsigned};
pub use template::is_template;
pub use text::{Piece, Pieces, Text};

/// Exact byte-by-byte close walk exposed for differential mask tests.
pub fn exact_close(bytes: &[u8], at: usize, left: u32, most: u32) -> Result<usize, Error> {
  exact::close(bytes, at, left, most)
}

/// Exact byte-by-byte string walk exposed for differential mask tests.
pub fn exact_string(bytes: &[u8], at: usize) -> Result<Closed, Error> {
  exact::string(bytes, at)
}

/// Exact byte-by-byte `find_rest` walk exposed for differential mask tests.
pub fn exact_find_rest<const N: usize>(
  bytes: &[u8],
  at: usize,
  most: u32,
  names: &Names<N>,
  wanted: &mut dyn FnMut(usize) -> bool,
) -> Result<(Option<usize>, usize), Error> {
  exact::find_rest(bytes, at, most, names.table(), wanted)
}

/// Mask-based `find_rest` walk exposed for differential mask tests.
pub fn mask_find_rest<const N: usize, M: Mode>(
  mode: &mut M,
  bytes: &[u8],
  at: usize,
  most: u32,
  names: &Names<N>,
  wanted: &mut dyn FnMut(usize) -> bool,
) -> Result<(Option<usize>, usize), Error> {
  masks::find_by_masks(mode, bytes, at, most, names.table(), wanted)
}
