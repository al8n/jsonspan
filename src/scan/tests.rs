use std::vec::Vec;

use super::*;

/// Each of the three scans beside the test that it makes for one byte.
const SCANS: [(fn(&[u8], usize) -> usize, fn(u8) -> bool); 3] = [
  (text, |byte| byte < 0x20 || byte == b'"' || byte == b'\\'),
  (digits, |byte| !byte.is_ascii_digit()),
  (blanks, |byte| !b" \t\n\r".contains(&byte)),
];

fn compare(bytes: &[u8]) {
  for (scan, ends) in SCANS {
    for at in 0..=bytes.len() {
      let plain = bytes[at..].iter().position(|&byte| ends(byte));
      let plain = plain.map_or(bytes.len(), |distance| at + distance);
      assert_eq!(scan(bytes, at), plain, "{bytes:?} from {at}");
    }
  }
}

/// Two bytes side by side, all of them, among bytes that none of the scans stops at or all do. A
/// mark that borrows from the byte below it shows here.
#[test]
fn every_pair_of_bytes() {
  let step = if cfg!(miri) { 37 } else { 1 };
  for first in (0..=u8::MAX).step_by(step) {
    for second in 0..=u8::MAX {
      for filler in [b' ', b'0', b'a'] {
        let mut bytes = [filler; 10];
        bytes[3] = first;
        bytes[4] = second;
        compare(&bytes);
      }
    }
  }
}

/// The first byte that counts, at every place of runs of up to three words.
#[test]
fn every_length() {
  for filler in [b' ', b'0', b'a'] {
    for length in 0..26 {
      let mut bytes: Vec<u8> = [filler].repeat(length);
      compare(&bytes);
      for at in 0..length {
        for stop in [b'"', b'\\', 0x1F, 0x7F, 0x80, 0xFF, b'!', b' ', b'9'] {
          bytes[at] = stop;
          compare(&bytes);
        }
        bytes[at] = filler;
      }
    }
  }
}

#[test]
fn a_place_behind_the_end_stays() {
  for (scan, _) in SCANS {
    assert_eq!(scan(b"ab", 3), 3);
  }
}
