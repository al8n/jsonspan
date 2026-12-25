#![forbid(unsafe_code)]

use std::hint::black_box;

use jsonspan_bench::proto::{Words, disasm_fill_blocks_baseline, disasm_look_64_baseline};
use memspan::{Tier, TierKind};

#[cfg(feature = "expect_sse2")]
const _: () = assert!(matches!(Tier::baseline().kind(), TierKind::Sse2));

#[cfg(feature = "expect_avx2")]
const _: () = assert!(matches!(Tier::baseline().kind(), TierKind::Avx2));

#[cfg(feature = "expect_avx512")]
const _: () = assert!(matches!(Tier::baseline().kind(), TierKind::Avx512));

#[cfg(feature = "expect_neon")]
const _: () = assert!(matches!(Tier::baseline().kind(), TierKind::Neon));

fn main() {
  let block = black_box([b'a'; 64]);
  let words: Words = disasm_look_64_baseline(&block);
  let big = black_box([b'b'; 256]);
  let mut out = black_box([[0u64; 3]; 4]);
  disasm_fill_blocks_baseline(&big, &mut out);
  println!(
    "baseline={:?} current={:?} w={:?} out={:?}",
    Tier::baseline().kind(),
    Tier::current().kind(),
    words,
    out[0]
  );
}
