use super::*;

/// Each of them fits in one register of 64 bits.
#[test]
fn eight_bytes() {
  assert_eq!(size_of::<Error>(), 8);
  assert_eq!(size_of::<Result<bool, Error>>(), 8);
}
