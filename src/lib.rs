#![doc = include_str!("../README.md")]
#![no_std]
#![cfg_attr(docsrs, feature(doc_cfg))]
#![cfg_attr(docsrs, allow(unused_attributes))]
#![forbid(unsafe_code)]
#![deny(missing_docs)]

#[cfg(test)]
extern crate std;

mod checked;
mod cursor;
mod error;
mod escape;
mod exact;
mod inline;
mod limits;
mod names;
mod number;
mod scan;
mod template;
mod text;

pub use checked::Checked;
pub use cursor::{Cursor, Kind};
pub use error::{Error, ErrorKind};
pub use escape::{Escaped, escaped};
pub use limits::Limits;
pub use names::{Names, Word};
pub use number::{Digits, Int, Unsigned};
pub use template::is_template;
pub use text::{Piece, Pieces, Text};
