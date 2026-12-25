//! Non-inlined (`#[inline(never)]`) Part 2 benchmark entry points for `D`, `D-known`, `P`,
//! `S-place`, `S-quotes`, Rule 0 (`S` index pass alone), and the 6 hostile reader ways.
//!
//! Every entry function starts with `measured_read_` so Valgrind Callgrind's
//! `--toggle-collect='*measured_read_*'` counts instructions for the measured reader alone.

use jsonspan_bench::proto::{self, Cursor, IndexBuf, Limits};
use memspan::Tier;

use crate::common::mix_u64;
use crate::hostile;
use crate::proto_shapes::{self, ProtoReadError};
use crate::shapes;
use crate::tape::{self, ProtoTapeError, Tape};

// ── Rule 0: S index pass alone (per 64-byte block)

#[inline(never)]
pub fn measured_read_rule0_s_index(text: &str, idx: &mut IndexBuf, tier: Tier) -> usize {
  idx.fill(text.as_bytes(), tier);
  let slice = idx.as_slice();
  let mut acc = slice.len() as u64;
  if let Some(first) = slice.first() {
    acc = mix_u64(acc, first[0] ^ first[1] ^ first[2]);
  }
  if let Some(last) = slice.last() {
    acc = mix_u64(acc, last[0] ^ last[1] ^ last[2]);
  }
  acc as usize
}

#[inline(never)]
pub fn measured_read_rule0_s_index_known(text: &str, idx: &mut IndexBuf) -> usize {
  idx.fill(text.as_bytes(), Tier::baseline());
  let slice = idx.as_slice();
  let mut acc = slice.len() as u64;
  if let Some(first) = slice.first() {
    acc = mix_u64(acc, first[0] ^ first[1] ^ first[2]);
  }
  if let Some(last) = slice.last() {
    acc = mix_u64(acc, last[0] ^ last[1] ^ last[2]);
  }
  acc as usize
}

// ── pass (D, D-known, P, S-place, S-quotes, plus explicit-tier variants)

#[inline(never)]
pub fn measured_read_pass_d(text: &str) -> Result<usize, proto::Error> {
  let mut c = Cursor::new(text, Limits::new());
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_d_known(text: &str) -> Result<usize, proto::Error> {
  let mut c = Cursor::new_known(text, Limits::new());
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_d_tier(text: &str, tier: Tier) -> Result<usize, proto::Error> {
  let mut c = Cursor::new_direct_tier(text, Limits::new(), tier);
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_p(text: &str) -> Result<usize, proto::Error> {
  let mut c = Cursor::new_plain(text, Limits::new());
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_p_tier(text: &str, tier: Tier) -> Result<usize, proto::Error> {
  let mut c = Cursor::new_plain_tier(text, Limits::new(), tier);
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_s_place(
  text: &str,
  idx: &mut IndexBuf,
  tier: Tier,
) -> Result<usize, proto::Error> {
  idx.fill(text.as_bytes(), tier);
  let mut c = Cursor::with_stored_place(text, idx.as_slice(), Limits::new(), tier);
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_pass_s_quotes(
  text: &str,
  idx: &mut IndexBuf,
  tier: Tier,
) -> Result<usize, proto::Error> {
  idx.fill(text.as_bytes(), tier);
  let mut c = Cursor::with_stored_quotes(text, idx.as_slice(), Limits::new(), tier);
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

// ── tape

#[inline(never)]
pub fn measured_read_tape_d(text: &str) -> Result<Tape, ProtoTapeError> {
  let c = Cursor::new(text, Limits::new().with_depth(64));
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_d_known(text: &str) -> Result<Tape, ProtoTapeError> {
  let c = Cursor::new_known(text, Limits::new().with_depth(64));
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_d_tier(text: &str, tier: Tier) -> Result<Tape, ProtoTapeError> {
  let c = Cursor::new_direct_tier(text, Limits::new().with_depth(64), tier);
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_p(text: &str) -> Result<Tape, ProtoTapeError> {
  let c = Cursor::new_plain(text, Limits::new().with_depth(64));
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_p_tier(text: &str, tier: Tier) -> Result<Tape, ProtoTapeError> {
  let c = Cursor::new_plain_tier(text, Limits::new().with_depth(64), tier);
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_s_place(
  text: &str,
  idx: &mut IndexBuf,
  tier: Tier,
) -> Result<Tape, ProtoTapeError> {
  idx.fill(text.as_bytes(), tier);
  let c = Cursor::with_stored_place(text, idx.as_slice(), Limits::new().with_depth(64), tier);
  tape::read_proto_cursor(c, text.len())
}

#[inline(never)]
pub fn measured_read_tape_s_quotes(
  text: &str,
  idx: &mut IndexBuf,
  tier: Tier,
) -> Result<Tape, ProtoTapeError> {
  idx.fill(text.as_bytes(), tier);
  let c = Cursor::with_stored_quotes(text, idx.as_slice(), Limits::new().with_depth(64), tier);
  tape::read_proto_cursor(c, text.len())
}

// ── hostile ways of reading (6 ways × W, D, D-known, D-tier, P, P-tier, S-place, S-quotes)

macro_rules! def_hostile {
  (
    $fn_w:ident,
    $fn_d:ident,
    $fn_dk:ident,
    $fn_dt:ident,
    $fn_p:ident,
    $fn_pt:ident,
    $fn_sp:ident,
    $fn_sq:ident,
    $w_impl:ident,
    $p_impl:ident
  ) => {
    #[inline(never)]
    pub fn $fn_w(text: &str) -> Result<u64, jsonspan::Error> {
      hostile::$w_impl(text)
    }
    #[inline(never)]
    pub fn $fn_d(text: &str) -> Result<u64, proto::Error> {
      hostile::$p_impl(Cursor::new(text, Limits::new()))
    }
    #[inline(never)]
    pub fn $fn_dk(text: &str) -> Result<u64, proto::Error> {
      hostile::$p_impl(Cursor::new_known(text, Limits::new()))
    }
    #[inline(never)]
    pub fn $fn_dt(text: &str, tier: Tier) -> Result<u64, proto::Error> {
      hostile::$p_impl(Cursor::new_direct_tier(text, Limits::new(), tier))
    }
    #[inline(never)]
    pub fn $fn_p(text: &str) -> Result<u64, proto::Error> {
      hostile::$p_impl(Cursor::new_plain(text, Limits::new()))
    }
    #[inline(never)]
    pub fn $fn_pt(text: &str, tier: Tier) -> Result<u64, proto::Error> {
      hostile::$p_impl(Cursor::new_plain_tier(text, Limits::new(), tier))
    }
    #[inline(never)]
    pub fn $fn_sp(text: &str, idx: &mut IndexBuf, tier: Tier) -> Result<u64, proto::Error> {
      idx.fill(text.as_bytes(), tier);
      hostile::$p_impl(Cursor::with_stored_place(
        text,
        idx.as_slice(),
        Limits::new(),
        tier,
      ))
    }
    #[inline(never)]
    pub fn $fn_sq(text: &str, idx: &mut IndexBuf, tier: Tier) -> Result<u64, proto::Error> {
      idx.fill(text.as_bytes(), tier);
      hostile::$p_impl(Cursor::with_stored_quotes(
        text,
        idx.as_slice(),
        Limits::new(),
        tier,
      ))
    }
  };
}

def_hostile!(
  measured_read_hostile_all_read_w,
  measured_read_hostile_all_read_d,
  measured_read_hostile_all_read_d_known,
  measured_read_hostile_all_read_d_tier,
  measured_read_hostile_all_read_p,
  measured_read_hostile_all_read_p_tier,
  measured_read_hostile_all_read_s_place,
  measured_read_hostile_all_read_s_quotes,
  w_all_read,
  p_all_read
);
def_hostile!(
  measured_read_hostile_pass_once_w,
  measured_read_hostile_pass_once_d,
  measured_read_hostile_pass_once_d_known,
  measured_read_hostile_pass_once_d_tier,
  measured_read_hostile_pass_once_p,
  measured_read_hostile_pass_once_p_tier,
  measured_read_hostile_pass_once_s_place,
  measured_read_hostile_pass_once_s_quotes,
  w_pass_once,
  p_pass_once
);
def_hostile!(
  measured_read_hostile_find_nothing_w,
  measured_read_hostile_find_nothing_d,
  measured_read_hostile_find_nothing_d_known,
  measured_read_hostile_find_nothing_d_tier,
  measured_read_hostile_find_nothing_p,
  measured_read_hostile_find_nothing_p_tier,
  measured_read_hostile_find_nothing_s_place,
  measured_read_hostile_find_nothing_s_quotes,
  w_find_nothing,
  p_find_nothing
);
def_hostile!(
  measured_read_hostile_list_pass_w,
  measured_read_hostile_list_pass_d,
  measured_read_hostile_list_pass_d_known,
  measured_read_hostile_list_pass_d_tier,
  measured_read_hostile_list_pass_p,
  measured_read_hostile_list_pass_p_tier,
  measured_read_hostile_list_pass_s_place,
  measured_read_hostile_list_pass_s_quotes,
  w_list_pass,
  p_list_pass
);
def_hostile!(
  measured_read_hostile_list_one_field_w,
  measured_read_hostile_list_one_field_d,
  measured_read_hostile_list_one_field_d_known,
  measured_read_hostile_list_one_field_d_tier,
  measured_read_hostile_list_one_field_p,
  measured_read_hostile_list_one_field_p_tier,
  measured_read_hostile_list_one_field_s_place,
  measured_read_hostile_list_one_field_s_quotes,
  w_list_one_field,
  p_list_one_field
);
def_hostile!(
  measured_read_hostile_list_early_w,
  measured_read_hostile_list_early_d,
  measured_read_hostile_list_early_d_known,
  measured_read_hostile_list_early_d_tier,
  measured_read_hostile_list_early_p,
  measured_read_hostile_list_early_p_tier,
  measured_read_hostile_list_early_s_place,
  measured_read_hostile_list_early_s_quotes,
  w_list_early,
  p_list_early
);

// ── Part 2 shape readers (grouped into compact per-shape submodules for zero boilerplate)

macro_rules! def_proto_guess_family {
  ($mod_name:ident, $ty:ident, $rd:ident) => {
    pub mod $mod_name {
      use super::*;

      #[inline(never)]
      pub fn measured_read_guess_d<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_guess_d_known<'a>(
        text: &'a str,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_known(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_guess_d_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_direct_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_guess_p<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_plain(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_guess_p_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_plain_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_guess_s_place<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<true, _>(Cursor::with_stored_place(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
      #[inline(never)]
      pub fn measured_read_guess_s_quotes<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<true, _>(Cursor::with_stored_quotes(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }

      #[inline(never)]
      pub fn measured_read_table_d<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<false, _>(Cursor::new(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_table_d_known<'a>(
        text: &'a str,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<false, _>(Cursor::new_known(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_table_d_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<false, _>(Cursor::new_direct_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_table_p<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<false, _>(Cursor::new_plain(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_table_p_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<false, _>(Cursor::new_plain_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_table_s_place<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<false, _>(Cursor::with_stored_place(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
      #[inline(never)]
      pub fn measured_read_table_s_quotes<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<false, _>(Cursor::with_stored_quotes(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
    }
  };
}

macro_rules! def_proto_num_family {
  ($mod_name:ident, $ty:ident, $rd:ident) => {
    pub mod $mod_name {
      use super::*;

      #[inline(never)]
      pub fn measured_read_num_d<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_num_d_known<'a>(
        text: &'a str,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_known(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_num_d_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_direct_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_num_p<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_plain(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_num_p_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd::<true, _>(Cursor::new_plain_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_num_s_place<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<true, _>(Cursor::with_stored_place(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
      #[inline(never)]
      pub fn measured_read_num_s_quotes<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd::<true, _>(Cursor::with_stored_quotes(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
    }
  };
}

macro_rules! def_proto_plain_family {
  ($mod_name:ident, $ty:ident, $rd:ident) => {
    pub mod $mod_name {
      use super::*;

      #[inline(never)]
      pub fn measured_read_d<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_d_known<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_known(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_d_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_direct_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_p<'a>(text: &'a str) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain(text, Limits::new()))
      }
      #[inline(never)]
      pub fn measured_read_p_tier<'a>(
        text: &'a str,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain_tier(text, Limits::new(), tier))
      }
      #[inline(never)]
      pub fn measured_read_s_place<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(Cursor::with_stored_place(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
      #[inline(never)]
      pub fn measured_read_s_quotes<'a>(
        text: &'a str,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(Cursor::with_stored_quotes(
          text,
          idx.as_slice(),
          Limits::new(),
          tier,
        ))
      }
    }
  };
}

macro_rules! def_proto_few_family {
  ($mod_name:ident, $ty:ident, $mask_ty:ty, $rd:ident) => {
    pub mod $mod_name {
      use super::*;

      #[inline(never)]
      pub fn measured_read_few_d<'a>(
        text: &'a str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_d_known<'a>(
        text: &'a str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_known(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_d_tier<'a>(
        text: &'a str,
        selected: $mask_ty,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_direct_tier(text, Limits::new(), tier), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_p<'a>(
        text: &'a str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_p_tier<'a>(
        text: &'a str,
        selected: $mask_ty,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain_tier(text, Limits::new(), tier), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_s_place<'a>(
        text: &'a str,
        selected: $mask_ty,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(
          Cursor::with_stored_place(text, idx.as_slice(), Limits::new(), tier),
          selected,
        )
      }
      #[inline(never)]
      pub fn measured_read_few_s_quotes<'a>(
        text: &'a str,
        selected: $mask_ty,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty<'a>, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(
          Cursor::with_stored_quotes(text, idx.as_slice(), Limits::new(), tier),
          selected,
        )
      }
    }
  };
}

macro_rules! def_proto_few_owned_family {
  ($mod_name:ident, $ty:ident, $mask_ty:ty, $rd:ident) => {
    pub mod $mod_name {
      use super::*;

      #[inline(never)]
      pub fn measured_read_few_d(
        text: &str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty, ProtoReadError> {
        proto_shapes::$rd(Cursor::new(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_d_known(
        text: &str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_known(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_d_tier(
        text: &str,
        selected: $mask_ty,
        tier: Tier,
      ) -> Result<shapes::$ty, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_direct_tier(text, Limits::new(), tier), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_p(
        text: &str,
        selected: $mask_ty,
      ) -> Result<shapes::$ty, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain(text, Limits::new()), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_p_tier(
        text: &str,
        selected: $mask_ty,
        tier: Tier,
      ) -> Result<shapes::$ty, ProtoReadError> {
        proto_shapes::$rd(Cursor::new_plain_tier(text, Limits::new(), tier), selected)
      }
      #[inline(never)]
      pub fn measured_read_few_s_place(
        text: &str,
        selected: $mask_ty,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(
          Cursor::with_stored_place(text, idx.as_slice(), Limits::new(), tier),
          selected,
        )
      }
      #[inline(never)]
      pub fn measured_read_few_s_quotes(
        text: &str,
        selected: $mask_ty,
        idx: &mut IndexBuf,
        tier: Tier,
      ) -> Result<shapes::$ty, ProtoReadError> {
        idx.fill(text.as_bytes(), tier);
        proto_shapes::$rd(
          Cursor::with_stored_quotes(text, idx.as_slice(), Limits::new(), tier),
          selected,
        )
      }
    }
  };
}

// all-texts & all-by-table
def_proto_guess_family!(p_answer, Answer, read_answer);
def_proto_guess_family!(p_reading1, Reading1, read_reading1);
def_proto_guess_family!(p_reading3, Reading3, read_reading3);
def_proto_guess_family!(p_reading5, Reading5, read_reading5);
def_proto_guess_family!(p_reading7, Reading7, read_reading7);
def_proto_guess_family!(p_reading10, Reading10, read_reading10);
def_proto_guess_family!(p_reading21, Reading21, read_reading21);
def_proto_guess_family!(p_reading_list, ReadingList, read_reading_list);
def_proto_guess_family!(p_update, Update, read_update);
def_proto_guess_family!(p_layers, Layers, read_layers);
def_proto_guess_family!(p_forty, FortyFields, read_forty);
def_proto_guess_family!(p_events, Events, read_events);
def_proto_guess_family!(p_request, Request, read_request);
def_proto_plain_family!(p_levels, AllLevels, read_all_levels);
def_proto_guess_family!(p_stations, Stations, read_stations);

// all-numbers
def_proto_num_family!(p_reading1_num, Reading1Num, read_reading1_num);
def_proto_num_family!(p_reading3_num, Reading3Num, read_reading3_num);
def_proto_num_family!(p_reading5_num, Reading5Num, read_reading5_num);
def_proto_num_family!(p_reading7_num, Reading7Num, read_reading7_num);
def_proto_num_family!(p_reading10_num, Reading10Num, read_reading10_num);
def_proto_num_family!(p_reading21_num, Reading21Num, read_reading21_num);
def_proto_num_family!(p_reading_list_num, ReadingListNum, read_reading_list_num);
def_proto_num_family!(p_update_num, UpdateNum, read_update_num);
def_proto_num_family!(p_layers_num, LayersNum, read_layers_num);
def_proto_num_family!(p_forty_num, FortyFieldsNum, read_forty_num);
def_proto_num_family!(p_events_num, EventsNum, read_events_num);
def_proto_num_family!(p_request_num, RequestNum, read_request_num);
def_proto_plain_family!(p_levels_num, AllLevelsNum, read_all_levels_num);
def_proto_num_family!(p_stations_num, StationsNum, read_stations_num);

// few & few-100
def_proto_few_family!(p_answer_few, AnswerFew, u64, read_answer_few);
def_proto_few_family!(p_reading3_few, ReadingFew, u64, read_reading_few_now3);
def_proto_few_family!(p_reading5_few, ReadingFew, u64, read_reading_few_now5);
def_proto_few_family!(p_reading7_few, ReadingFew, u64, read_reading_few_now7);
def_proto_few_family!(p_reading10_few, ReadingFew, u64, read_reading_few_now10);
def_proto_few_family!(p_reading21_few, ReadingFew, u64, read_reading_few_now21);
def_proto_few_family!(
  p_reading_list_few,
  ReadingListFew,
  u64,
  read_reading_list_few
);
def_proto_few_owned_family!(p_update_few, UpdateFew, u64, read_update_few);
def_proto_few_family!(p_layers_few, LayersFew, u64, read_layers_few);
def_proto_few_family!(p_forty_few, FortyFew, u64, read_forty_few);
def_proto_few_family!(p_events_few, EventsFew, u64, read_events_few);
def_proto_few_family!(p_request_few, RequestFew, u64, read_request_few);
def_proto_few_family!(p_levels_few, AllLevelsFew, u64, read_all_levels_few);
def_proto_few_family!(p_levels_few100, AllLevelsFew, u128, read_all_levels_few100);
def_proto_few_family!(p_stations_few, StationsFew, u64, read_stations_few);
