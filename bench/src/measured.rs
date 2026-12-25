//! Non-inlined (`#[inline(never)]`) benchmark entry points.
//!
//! Every entry function starts with `measured_read_` so Valgrind Callgrind's
//! `--toggle-collect='*measured_read_*'` counts instructions for the measured reader alone.

use jsonspan::{Checked, Cursor, Error, Limits};
use serde::de::IgnoredAny;

use crate::shapes::{self, ReadError};
use crate::tape::{self, Tape, TapeError};

// ── pass & check

#[inline(never)]
pub fn measured_read_pass_jsonspan(text: &str) -> Result<usize, Error> {
  let mut c = Cursor::new(text, Limits::new());
  c.pass()?;
  c.end()?;
  Ok(c.at())
}

#[inline(never)]
pub fn measured_read_check_jsonspan(text: &str) -> Result<usize, Error> {
  Ok(Checked::new(text, Limits::new())?.as_str().len())
}

#[inline(never)]
pub fn measured_read_ignored_serde(text: &str) -> Result<usize, serde_json::Error> {
  let _: IgnoredAny = serde_json::from_str(text)?;
  Ok(text.len())
}

#[inline(never)]
pub fn measured_read_ignored_sonic(text: &str) -> Result<usize, sonic_rs::Error> {
  let _: IgnoredAny = sonic_rs::from_str(text)?;
  Ok(text.len())
}

// ── tape

#[inline(never)]
pub fn measured_read_tape_jsonspan(text: &str) -> Result<Tape, TapeError> {
  tape::read_jsonspan(text, 64)
}

#[inline(never)]
pub fn measured_read_tape_smear(
  text: &str,
) -> Result<graphql_proto::json::Tape, graphql_proto::json::ReadError> {
  graphql_proto::json::read(text, 64)
}

// ── all-texts, all-by-table, all-numbers

macro_rules! def_all_readers {
  (
    $fn_js_guess:ident,
    $fn_js_table:ident,
    $fn_serde:ident,
    $fn_sonic:ident,
    $ty_mod:ident :: $ty_name:ident,
    $rd_mod:ident :: $rd_name:ident
  ) => {
    #[inline(never)]
    pub fn $fn_js_guess<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, ReadError> {
      $rd_mod::$rd_name::<true>(text)
    }

    #[inline(never)]
    pub fn $fn_js_table<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, ReadError> {
      $rd_mod::$rd_name::<false>(text)
    }

    #[inline(never)]
    pub fn $fn_serde<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, serde_json::Error> {
      serde_json::from_str(text)
    }

    #[inline(never)]
    pub fn $fn_sonic<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, sonic_rs::Error> {
      sonic_rs::from_str(text)
    }
  };
}

macro_rules! def_num_readers {
  (
    $fn_js:ident,
    $fn_serde:ident,
    $fn_sonic:ident,
    $ty_mod:ident :: $ty_name:ident,
    $rd_mod:ident :: $rd_name:ident
  ) => {
    #[inline(never)]
    pub fn $fn_js<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, ReadError> {
      $rd_mod::$rd_name::<true>(text)
    }

    #[inline(never)]
    pub fn $fn_serde<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, serde_json::Error> {
      serde_json::from_str(text)
    }

    #[inline(never)]
    pub fn $fn_sonic<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, sonic_rs::Error> {
      sonic_rs::from_str(text)
    }
  };
}

macro_rules! def_few_readers {
  (
    $fn_js:ident,
    $fn_serde:ident,
    $fn_sonic:ident,
    $ty_mod:ident :: $ty_name:ident,
    $mask_ty:ty,
    $rd_mod:ident :: $rd_name:ident
  ) => {
    #[inline(never)]
    pub fn $fn_js<'a>(
      text: &'a str,
      selected: $mask_ty,
    ) -> Result<$ty_mod::$ty_name<'a>, ReadError> {
      $rd_mod::$rd_name(text, selected)
    }

    #[inline(never)]
    pub fn $fn_serde<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, serde_json::Error> {
      serde_json::from_str(text)
    }

    #[inline(never)]
    pub fn $fn_sonic<'a>(text: &'a str) -> Result<$ty_mod::$ty_name<'a>, sonic_rs::Error> {
      sonic_rs::from_str(text)
    }
  };
}

macro_rules! def_few_readers_owned {
  (
    $fn_js:ident,
    $fn_serde:ident,
    $fn_sonic:ident,
    $ty:ty,
    $mask_ty:ty,
    $rd_mod:ident :: $rd_name:ident
  ) => {
    #[inline(never)]
    pub fn $fn_js(text: &str, selected: $mask_ty) -> Result<$ty, ReadError> {
      $rd_mod::$rd_name(text, selected)
    }

    #[inline(never)]
    pub fn $fn_serde(text: &str) -> Result<$ty, serde_json::Error> {
      serde_json::from_str(text)
    }

    #[inline(never)]
    pub fn $fn_sonic(text: &str) -> Result<$ty, sonic_rs::Error> {
      sonic_rs::from_str(text)
    }
  };
}

// answer
def_all_readers!(
  measured_read_all_texts_answer_jsonspan,
  measured_read_all_by_table_answer_jsonspan,
  measured_read_all_texts_answer_serde,
  measured_read_all_texts_answer_sonic,
  shapes::Answer,
  shapes::read_answer
);
def_few_readers!(
  measured_read_few_answer_jsonspan,
  measured_read_few_answer_serde,
  measured_read_few_answer_sonic,
  shapes::AnswerFew,
  u64,
  shapes::read_answer_few
);

// reading-73 (Now1)
def_all_readers!(
  measured_read_all_texts_reading1_jsonspan,
  measured_read_all_by_table_reading1_jsonspan,
  measured_read_all_texts_reading1_serde,
  measured_read_all_texts_reading1_sonic,
  shapes::Reading1,
  shapes::read_reading1
);
def_num_readers!(
  measured_read_all_numbers_reading1_jsonspan,
  measured_read_all_numbers_reading1_serde,
  measured_read_all_numbers_reading1_sonic,
  shapes::Reading1Num,
  shapes::read_reading1_num
);

// reading-110 (Now3)
def_all_readers!(
  measured_read_all_texts_reading3_jsonspan,
  measured_read_all_by_table_reading3_jsonspan,
  measured_read_all_texts_reading3_serde,
  measured_read_all_texts_reading3_sonic,
  shapes::Reading3,
  shapes::read_reading3
);
def_num_readers!(
  measured_read_all_numbers_reading3_jsonspan,
  measured_read_all_numbers_reading3_serde,
  measured_read_all_numbers_reading3_sonic,
  shapes::Reading3Num,
  shapes::read_reading3_num
);
def_few_readers!(
  measured_read_few_reading3_jsonspan,
  measured_read_few_reading3_serde,
  measured_read_few_reading3_sonic,
  shapes::ReadingFew,
  u64,
  shapes::read_reading_few_now3
);

// reading-150 (Now5)
def_all_readers!(
  measured_read_all_texts_reading5_jsonspan,
  measured_read_all_by_table_reading5_jsonspan,
  measured_read_all_texts_reading5_serde,
  measured_read_all_texts_reading5_sonic,
  shapes::Reading5,
  shapes::read_reading5
);
def_num_readers!(
  measured_read_all_numbers_reading5_jsonspan,
  measured_read_all_numbers_reading5_serde,
  measured_read_all_numbers_reading5_sonic,
  shapes::Reading5Num,
  shapes::read_reading5_num
);
def_few_readers!(
  measured_read_few_reading5_jsonspan,
  measured_read_few_reading5_serde,
  measured_read_few_reading5_sonic,
  shapes::ReadingFew,
  u64,
  shapes::read_reading_few_now5
);

// reading-200 (Now7)
def_all_readers!(
  measured_read_all_texts_reading7_jsonspan,
  measured_read_all_by_table_reading7_jsonspan,
  measured_read_all_texts_reading7_serde,
  measured_read_all_texts_reading7_sonic,
  shapes::Reading7,
  shapes::read_reading7
);
def_num_readers!(
  measured_read_all_numbers_reading7_jsonspan,
  measured_read_all_numbers_reading7_serde,
  measured_read_all_numbers_reading7_sonic,
  shapes::Reading7Num,
  shapes::read_reading7_num
);
def_few_readers!(
  measured_read_few_reading7_jsonspan,
  measured_read_few_reading7_serde,
  measured_read_few_reading7_sonic,
  shapes::ReadingFew,
  u64,
  shapes::read_reading_few_now7
);

// reading & reading-300-sp (Now10)
def_all_readers!(
  measured_read_all_texts_reading10_jsonspan,
  measured_read_all_by_table_reading10_jsonspan,
  measured_read_all_texts_reading10_serde,
  measured_read_all_texts_reading10_sonic,
  shapes::Reading10,
  shapes::read_reading10
);
def_num_readers!(
  measured_read_all_numbers_reading10_jsonspan,
  measured_read_all_numbers_reading10_serde,
  measured_read_all_numbers_reading10_sonic,
  shapes::Reading10Num,
  shapes::read_reading10_num
);
def_few_readers!(
  measured_read_few_reading10_jsonspan,
  measured_read_few_reading10_serde,
  measured_read_few_reading10_sonic,
  shapes::ReadingFew,
  u64,
  shapes::read_reading_few_now10
);

// reading-500 (Now21)
def_all_readers!(
  measured_read_all_texts_reading21_jsonspan,
  measured_read_all_by_table_reading21_jsonspan,
  measured_read_all_texts_reading21_serde,
  measured_read_all_texts_reading21_sonic,
  shapes::Reading21,
  shapes::read_reading21
);
def_num_readers!(
  measured_read_all_numbers_reading21_jsonspan,
  measured_read_all_numbers_reading21_serde,
  measured_read_all_numbers_reading21_sonic,
  shapes::Reading21Num,
  shapes::read_reading21_num
);
def_few_readers!(
  measured_read_few_reading21_jsonspan,
  measured_read_few_reading21_serde,
  measured_read_few_reading21_sonic,
  shapes::ReadingFew,
  u64,
  shapes::read_reading_few_now21
);

// reading list (1k, 2.6k, 21k, 66k)
def_all_readers!(
  measured_read_all_texts_reading_list_jsonspan,
  measured_read_all_by_table_reading_list_jsonspan,
  measured_read_all_texts_reading_list_serde,
  measured_read_all_texts_reading_list_sonic,
  shapes::ReadingList,
  shapes::read_reading_list
);
def_num_readers!(
  measured_read_all_numbers_reading_list_jsonspan,
  measured_read_all_numbers_reading_list_serde,
  measured_read_all_numbers_reading_list_sonic,
  shapes::ReadingListNum,
  shapes::read_reading_list_num
);
def_few_readers!(
  measured_read_few_reading_list_jsonspan,
  measured_read_few_reading_list_serde,
  measured_read_few_reading_list_sonic,
  shapes::ReadingListFew,
  u64,
  shapes::read_reading_list_few
);

// update
def_all_readers!(
  measured_read_all_texts_update_jsonspan,
  measured_read_all_by_table_update_jsonspan,
  measured_read_all_texts_update_serde,
  measured_read_all_texts_update_sonic,
  shapes::Update,
  shapes::read_update
);
def_num_readers!(
  measured_read_all_numbers_update_jsonspan,
  measured_read_all_numbers_update_serde,
  measured_read_all_numbers_update_sonic,
  shapes::UpdateNum,
  shapes::read_update_num
);
def_few_readers_owned!(
  measured_read_few_update_jsonspan,
  measured_read_few_update_serde,
  measured_read_few_update_sonic,
  shapes::UpdateFew,
  u64,
  shapes::read_update_few
);

// layers
def_all_readers!(
  measured_read_all_texts_layers_jsonspan,
  measured_read_all_by_table_layers_jsonspan,
  measured_read_all_texts_layers_serde,
  measured_read_all_texts_layers_sonic,
  shapes::Layers,
  shapes::read_layers
);
def_num_readers!(
  measured_read_all_numbers_layers_jsonspan,
  measured_read_all_numbers_layers_serde,
  measured_read_all_numbers_layers_sonic,
  shapes::LayersNum,
  shapes::read_layers_num
);
def_few_readers!(
  measured_read_few_layers_jsonspan,
  measured_read_few_layers_serde,
  measured_read_few_layers_sonic,
  shapes::LayersFew,
  u64,
  shapes::read_layers_few
);

// forty-fields
def_all_readers!(
  measured_read_all_texts_forty_jsonspan,
  measured_read_all_by_table_forty_jsonspan,
  measured_read_all_texts_forty_serde,
  measured_read_all_texts_forty_sonic,
  shapes::FortyFields,
  shapes::read_forty
);
def_num_readers!(
  measured_read_all_numbers_forty_jsonspan,
  measured_read_all_numbers_forty_serde,
  measured_read_all_numbers_forty_sonic,
  shapes::FortyFieldsNum,
  shapes::read_forty_num
);
def_few_readers!(
  measured_read_few_forty_jsonspan,
  measured_read_few_forty_serde,
  measured_read_few_forty_sonic,
  shapes::FortyFew,
  u64,
  shapes::read_forty_few
);

// events
def_all_readers!(
  measured_read_all_texts_events_jsonspan,
  measured_read_all_by_table_events_jsonspan,
  measured_read_all_texts_events_serde,
  measured_read_all_texts_events_sonic,
  shapes::Events,
  shapes::read_events
);
def_num_readers!(
  measured_read_all_numbers_events_jsonspan,
  measured_read_all_numbers_events_serde,
  measured_read_all_numbers_events_sonic,
  shapes::EventsNum,
  shapes::read_events_num
);
def_few_readers!(
  measured_read_few_events_jsonspan,
  measured_read_few_events_serde,
  measured_read_few_events_sonic,
  shapes::EventsFew,
  u64,
  shapes::read_events_few
);

// request
def_all_readers!(
  measured_read_all_texts_request_jsonspan,
  measured_read_all_by_table_request_jsonspan,
  measured_read_all_texts_request_serde,
  measured_read_all_texts_request_sonic,
  shapes::Request,
  shapes::read_request
);
def_num_readers!(
  measured_read_all_numbers_request_jsonspan,
  measured_read_all_numbers_request_serde,
  measured_read_all_numbers_request_sonic,
  shapes::RequestNum,
  shapes::read_request_num
);
def_few_readers!(
  measured_read_few_request_jsonspan,
  measured_read_few_request_serde,
  measured_read_few_request_sonic,
  shapes::RequestFew,
  u64,
  shapes::read_request_few
);

// all-levels (map of 1,100 keys — no all-by-table)
#[inline(never)]
pub fn measured_read_all_texts_levels_jsonspan<'a>(
  text: &'a str,
) -> Result<shapes::AllLevels<'a>, ReadError> {
  shapes::read_all_levels(text)
}

#[inline(never)]
pub fn measured_read_all_texts_levels_serde<'a>(
  text: &'a str,
) -> Result<shapes::AllLevels<'a>, serde_json::Error> {
  serde_json::from_str(text)
}

#[inline(never)]
pub fn measured_read_all_texts_levels_sonic<'a>(
  text: &'a str,
) -> Result<shapes::AllLevels<'a>, sonic_rs::Error> {
  sonic_rs::from_str(text)
}

#[inline(never)]
pub fn measured_read_all_numbers_levels_jsonspan<'a>(
  text: &'a str,
) -> Result<shapes::AllLevelsNum<'a>, ReadError> {
  shapes::read_all_levels_num(text)
}

#[inline(never)]
pub fn measured_read_all_numbers_levels_serde<'a>(
  text: &'a str,
) -> Result<shapes::AllLevelsNum<'a>, serde_json::Error> {
  serde_json::from_str(text)
}

#[inline(never)]
pub fn measured_read_all_numbers_levels_sonic<'a>(
  text: &'a str,
) -> Result<shapes::AllLevelsNum<'a>, sonic_rs::Error> {
  sonic_rs::from_str(text)
}

def_few_readers!(
  measured_read_few_levels_jsonspan,
  measured_read_few_levels_serde,
  measured_read_few_levels_sonic,
  shapes::AllLevelsFew,
  u64,
  shapes::read_all_levels_few
);

#[inline(never)]
pub fn measured_read_few100_levels_jsonspan<'a>(
  text: &'a str,
  selected: u128,
) -> Result<shapes::AllLevelsFew<'a>, ReadError> {
  shapes::read_all_levels_few100(text, selected)
}

// stations
def_all_readers!(
  measured_read_all_texts_stations_jsonspan,
  measured_read_all_by_table_stations_jsonspan,
  measured_read_all_texts_stations_serde,
  measured_read_all_texts_stations_sonic,
  shapes::Stations,
  shapes::read_stations
);
def_num_readers!(
  measured_read_all_numbers_stations_jsonspan,
  measured_read_all_numbers_stations_serde,
  measured_read_all_numbers_stations_sonic,
  shapes::StationsNum,
  shapes::read_stations_num
);
def_few_readers!(
  measured_read_few_stations_jsonspan,
  measured_read_few_stations_serde,
  measured_read_few_stations_sonic,
  shapes::StationsFew,
  u64,
  shapes::read_stations_few
);
