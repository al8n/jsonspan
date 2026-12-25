//! Data structures, `jsonspan` readers (`all-texts`, `all-by-table`, `all-numbers`, `few`,
//! `few-100`), and `BenchOutput` implementations for every benchmark shape.

use std::fmt;

use jsonspan::{Cursor, Error, Limits, Names, Word};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny};

use crate::common::{
  BenchOutput, CheckHasher, Decimal, NumPairs, Pairs, Str, fold_dec, fold_str, mix_u64, text_to_str,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadError {
  Json(Error),
  Missing,
  Duplicate,
  Shape,
}

impl From<Error> for ReadError {
  #[inline]
  fn from(e: Error) -> Self {
    Self::Json(e)
  }
}

impl fmt::Display for ReadError {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Json(e) => write!(f, "{e}"),
      Self::Missing => f.write_str("missing required field"),
      Self::Duplicate => f.write_str("duplicate field"),
      Self::Shape => f.write_str("unexpected container shape"),
    }
  }
}

#[inline(always)]
fn once<T>(slot: Option<T>, val: T) -> Result<Option<T>, ReadError> {
  if slot.is_some() {
    Err(ReadError::Duplicate)
  } else {
    Ok(Some(val))
  }
}

#[inline(always)]
fn need<T>(slot: Option<T>) -> Result<T, ReadError> {
  slot.ok_or(ReadError::Missing)
}

#[inline(always)]
fn read_text<'a>(c: &mut Cursor<'a>) -> Result<Str<'a>, ReadError> {
  Ok(text_to_str(c.text()?))
}

#[inline(always)]
fn read_dec(c: &mut Cursor<'_>) -> Result<Decimal, ReadError> {
  Ok(Decimal::from_digits(c.quoted_digits::<u64>()?))
}

#[inline(always)]
fn read_u64(c: &mut Cursor<'_>) -> Result<u64, ReadError> {
  Ok(c.int::<u64>()?)
}

#[inline(always)]
fn read_str_pair<'a>(c: &mut Cursor<'a>) -> Result<[Str<'a>; 2], ReadError> {
  if !c.enter_array()? {
    return Err(ReadError::Shape);
  }
  let a = read_text(c)?;
  if !c.next_element()? {
    return Err(ReadError::Shape);
  }
  let b = read_text(c)?;
  if c.next_element()? {
    return Err(ReadError::Shape);
  }
  Ok([a, b])
}

#[inline(always)]
fn read_dec_pair(c: &mut Cursor<'_>) -> Result<[Decimal; 2], ReadError> {
  if !c.enter_array()? {
    return Err(ReadError::Shape);
  }
  let a = read_dec(c)?;
  if !c.next_element()? {
    return Err(ReadError::Shape);
  }
  let b = read_dec(c)?;
  if c.next_element()? {
    return Err(ReadError::Shape);
  }
  Ok([a, b])
}

// ── Common outer Words & Names

const W_STATION: Word = Word::new("station").unwrap();
const W_BODY: Word = Word::new("body").unwrap();
const W_SENSOR: Word = Word::new("sensor").unwrap();
const W_NOW: Word = Word::new("now").unwrap();
const W_WHEN: Word = Word::new("when").unwrap();
const W_KIND: Word = Word::new("kind").unwrap();

static N_STATION_BODY: Names<2> = Names::new(["station", "body"]).unwrap();
static N_KIND_BODY: Names<2> = Names::new(["kind", "body"]).unwrap();
static N_SENSOR_NOW: Names<2> = Names::new(["sensor", "now"]).unwrap();

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 1. answer
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_ACTION: Word = Word::new("action").unwrap();
static N_ANSWER_BODY: Names<2> = Names::new(["action", "sensor"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AnswerBody<'a> {
  #[serde(borrow)]
  pub action: Str<'a>,
  #[serde(borrow)]
  pub sensor: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Answer<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: AnswerBody<'a>,
}

impl BenchOutput for Answer<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.station.as_str());
    let acc = fold_str(acc, self.body.action.as_str());
    fold_str(acc, self.body.sensor.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_field("action");
    h.feed_str(self.body.action.as_str());
    h.feed_field("sensor");
    h.feed_str(self.body.sensor.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    assert!(self.body.action.is_borrowed());
    assert!(self.body.sensor.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AnswerBodyFew<'a> {
  #[serde(borrow)]
  pub sensor: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AnswerFew<'a> {
  #[serde(borrow)]
  pub body: AnswerBodyFew<'a>,
}

impl BenchOutput for AnswerFew<'_> {
  fn fast_fold(&self) -> u64 {
    fold_str(0, self.body.sensor.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("sensor");
    h.feed_str(self.body.sensor.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.body.sensor.is_borrowed());
  }
}

pub fn read_answer<'a, const GUESS: bool>(text: &'a str) -> Result<Answer<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_answer_body::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_answer_body::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(Answer {
    station: need(station)?,
    body: need(body)?,
  })
}

#[inline(always)]
fn read_answer_body<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<AnswerBody<'a>, ReadError> {
  let (mut action, mut sensor) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_ACTION) {
      action = Some(read_text(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_SENSOR) {
      sensor = Some(read_text(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_ANSWER_BODY.index_of(&name) {
      Some(0) => action = once(action, read_text(c)?)?,
      Some(1) => sensor = once(sensor, read_text(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(AnswerBody {
    action: need(action)?,
    sensor: need(sensor)?,
  })
}

pub const ANSWER_FEW_MASK: u64 = 1 << 1;

pub fn read_answer_few<'a>(text: &'a str, selected: u64) -> Result<AnswerFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? {
    return Err(ReadError::Missing);
  }
  if c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  let mut sensor = None;
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_ANSWER_BODY, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      if i == 1 {
        sensor = Some(read_text(&mut c)?);
      } else {
        c.pass()?;
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.finish()?;
  c.end()?;
  Ok(AnswerFew {
    body: AnswerBodyFew {
      sensor: need(sensor)?,
    },
  })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 2. reading & growing readings (Now1, Now3, Now5, Now7, Now10, Now21, ReadingList)
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_DEWFALL: Word = Word::new("dewfall").unwrap();
const W_SOIL_MOISTURE: Word = Word::new("soilMoisture").unwrap();
const W_PREV_DAY_MM: Word = Word::new("prevDayMm").unwrap();
const W_DAY_RUNOFF: Word = Word::new("dayRunoff").unwrap();
const W_SEEPAGE: Word = Word::new("seepage").unwrap();
const W_GAUGE_SUM: Word = Word::new("gaugeSum").unwrap();
const W_MEAN_MM: Word = Word::new("meanMm").unwrap();
const W_MID_MM: Word = Word::new("midMm").unwrap();
const W_EXTREMES: Word = Word::new("extremes_").unwrap();
const W_DAY_LITRES: Word = Word::new("dayLitres_").unwrap();
const W_WIND_KPH: Word = Word::new("windKph").unwrap();
const W_GUST_KPH: Word = Word::new("gustKph").unwrap();
const W_HUMIDITY: Word = Word::new("humidity").unwrap();
const W_PRESSURE: Word = Word::new("pressure").unwrap();
const W_SOLAR_WM2: Word = Word::new("solarWm2").unwrap();
const W_UV_INDEX: Word = Word::new("uvIndex").unwrap();
const W_RAIN_RATE: Word = Word::new("rainRate").unwrap();
const W_TEMP_MIN_C: Word = Word::new("tempMinC").unwrap();
const W_TEMP_MAX_C: Word = Word::new("tempMaxC").unwrap();
const W_DEW_POINT_C: Word = Word::new("dewPointC").unwrap();
const W_CLOUD_PCT: Word = Word::new("cloudPct").unwrap();

static N_NOW1: Names<1> = Names::new(["meanMm"]).unwrap();
static N_NOW3: Names<3> = Names::new(["dewfall", "meanMm", "midMm"]).unwrap();
static N_NOW5: Names<5> =
  Names::new(["dewfall", "prevDayMm", "gaugeSum", "meanMm", "midMm"]).unwrap();
static N_NOW7: Names<7> = Names::new([
  "dewfall",
  "soilMoisture",
  "prevDayMm",
  "seepage",
  "gaugeSum",
  "meanMm",
  "midMm",
])
.unwrap();
static N_NOW10: Names<10> = Names::new([
  "dewfall",
  "soilMoisture",
  "prevDayMm",
  "dayRunoff",
  "seepage",
  "gaugeSum",
  "meanMm",
  "midMm",
  "extremes_",
  "dayLitres_",
])
.unwrap();
static N_NOW21: Names<21> = Names::new([
  "dewfall",
  "soilMoisture",
  "prevDayMm",
  "dayRunoff",
  "seepage",
  "gaugeSum",
  "meanMm",
  "midMm",
  "extremes_",
  "dayLitres_",
  "windKph",
  "gustKph",
  "humidity",
  "pressure",
  "solarWm2",
  "uvIndex",
  "rainRate",
  "tempMinC",
  "tempMaxC",
  "dewPointC",
  "cloudPct",
])
.unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct NowFew<'a> {
  #[serde(borrow)]
  pub dewfall: Str<'a>,
  #[serde(rename = "meanMm", borrow)]
  pub mean_mm: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingBodyFew<'a> {
  #[serde(borrow)]
  pub now: NowFew<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingFew<'a> {
  #[serde(borrow)]
  pub body: ReadingBodyFew<'a>,
}

impl BenchOutput for ReadingFew<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.body.now.dewfall.as_str());
    fold_str(acc, self.body.now.mean_mm.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("dewfall");
    h.feed_str(self.body.now.dewfall.as_str());
    h.feed_field("meanMm");
    h.feed_str(self.body.now.mean_mm.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.body.now.dewfall.is_borrowed());
    assert!(self.body.now.mean_mm.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct ReadingItemFew<'a> {
  #[serde(borrow)]
  pub now: NowFew<'a>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReadingListFew<'a>(pub Vec<ReadingItemFew<'a>>);

impl<'de: 'a, 'a> Deserialize<'de> for ReadingListFew<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    Vec::<ReadingItemFew<'de>>::deserialize(deserializer).map(ReadingListFew)
  }
}

impl BenchOutput for ReadingListFew<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = mix_u64(0, self.0.len() as u64);
    for item in &self.0 {
      acc = fold_str(acc, item.now.dewfall.as_str());
      acc = fold_str(acc, item.now.mean_mm.as_str());
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.0.len());
    for item in &self.0 {
      h.feed_field("dewfall");
      h.feed_str(item.now.dewfall.as_str());
      h.feed_field("meanMm");
      h.feed_str(item.now.mean_mm.as_str());
    }
  }

  fn assert_expected_borrows(&self) {
    for item in &self.0 {
      assert!(item.now.dewfall.is_borrowed());
      assert!(item.now.mean_mm.is_borrowed());
    }
  }
}

#[inline(always)]
fn read_now_few_with<'a, const N: usize>(
  c: &mut Cursor<'a>,
  names: &Names<N>,
  selected: u64,
  dewfall_idx: usize,
  mean_idx: usize,
) -> Result<NowFew<'a>, ReadError> {
  let (mut dewfall, mut mean_mm) = (None, None);
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(names, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      if i == dewfall_idx {
        dewfall = Some(read_text(c)?);
      } else if i == mean_idx {
        mean_mm = Some(read_text(c)?);
      } else {
        c.pass()?;
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  Ok(NowFew {
    dewfall: need(dewfall)?,
    mean_mm: need(mean_mm)?,
  })
}

pub fn read_reading_few_with<'a, const N: usize>(
  text: &'a str,
  names: &Names<N>,
  selected: u64,
  dewfall_idx: usize,
  mean_idx: usize,
) -> Result<ReadingFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_SENSOR_NOW, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  let now = read_now_few_with(&mut c, names, selected, dewfall_idx, mean_idx)?;
  c.finish()?;
  c.end()?;
  Ok(ReadingFew {
    body: ReadingBodyFew { now },
  })
}

pub const NOW3_FEW_MASK: u64 = (1 << 0) | (1 << 1);
pub const NOW5_FEW_MASK: u64 = (1 << 0) | (1 << 3);
pub const NOW7_FEW_MASK: u64 = (1 << 0) | (1 << 5);
pub const NOW10_FEW_MASK: u64 = (1 << 0) | (1 << 6);

pub fn read_reading_few_now3<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingFew<'a>, ReadError> {
  read_reading_few_with(text, &N_NOW3, selected, 0, 1)
}
pub fn read_reading_few_now5<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingFew<'a>, ReadError> {
  read_reading_few_with(text, &N_NOW5, selected, 0, 3)
}
pub fn read_reading_few_now7<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingFew<'a>, ReadError> {
  read_reading_few_with(text, &N_NOW7, selected, 0, 5)
}
pub fn read_reading_few_now10<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingFew<'a>, ReadError> {
  read_reading_few_with(text, &N_NOW10, selected, 0, 6)
}
pub fn read_reading_few_now21<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingFew<'a>, ReadError> {
  read_reading_few_with(text, &N_NOW21, selected, 0, 6)
}

pub fn read_reading_list_few<'a>(
  text: &'a str,
  selected: u64,
) -> Result<ReadingListFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    if !c.enter_object()? || c.find(&N_SENSOR_NOW, |i| i == 1)?.is_none() {
      return Err(ReadError::Missing);
    }
    let now = read_now_few_with(&mut c, &N_NOW10, selected, 0, 6)?;
    c.leave()?;
    out.push(ReadingItemFew { now });
    more = c.next_element()?;
  }
  c.end()?;
  Ok(ReadingListFew(out))
}

/// Generates text & decimal `Now*` structs, their `Reading*` wrappers, `BenchOutput` impls, and
/// `jsonspan` readers. Concrete field types are passed directly so `#[derive(Deserialize)]` sees
/// lifetimes cleanly without macros in type position.
macro_rules! define_now_family {
  (
    lt: $a:lifetime,
    now_str: $now_str:ident,
    now_num: $now_num:ident,
    body_str: $body_str:ident,
    body_num: $body_num:ident,
    read_str: $read_str:ident,
    read_num: $read_num:ident,
    fn_now_str: $fn_now_str:ident,
    fn_now_num: $fn_now_num:ident,
    fn_read_str: $fn_read_str:ident,
    fn_read_num: $fn_read_num:ident,
    names: $names:ident,
    fields: [
      $( ($idx:literal, $field:ident, $json:literal, $word:ident, $kind:ident, $ty_str:ty, $ty_num:ty) ),+ $(,)?
    ]
  ) => {
    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $now_str<$a> {
      $(
        #[serde(rename = $json, borrow)]
        pub $field: $ty_str,
      )+
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $now_num {
      $(
        #[serde(rename = $json)]
        pub $field: $ty_num,
      )+
    }

    impl $now_str<'_> {
      #[inline(always)]
      pub fn fold_into(&self, mut acc: u64) -> u64 {
        $( acc = define_now_family!(@fold_str $kind, acc, self.$field); )+
        acc
      }
      pub fn hash_into(&self, h: &mut CheckHasher) {
        $(
          h.feed_field($json);
          define_now_family!(@hash_str $kind, h, self.$field);
        )+
      }
      pub fn check_borrows(&self) {
        $( define_now_family!(@borrow_str $kind, self.$field); )+
      }
    }

    impl $now_num {
      #[inline(always)]
      pub fn fold_into(&self, mut acc: u64) -> u64 {
        $( acc = define_now_family!(@fold_num $kind, acc, self.$field); )+
        acc
      }
      pub fn hash_into(&self, h: &mut CheckHasher) {
        $(
          h.feed_field($json);
          define_now_family!(@hash_num $kind, h, self.$field);
        )+
      }
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $body_str<$a> {
      #[serde(borrow)]
      pub sensor: Str<$a>,
      #[serde(borrow)]
      pub now: $now_str<$a>,
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $read_str<$a> {
      #[serde(borrow)]
      pub station: Str<$a>,
      #[serde(borrow)]
      pub body: $body_str<$a>,
    }

    impl BenchOutput for $read_str<'_> {
      fn fast_fold(&self) -> u64 {
        let acc = fold_str(0, self.station.as_str());
        let acc = fold_str(acc, self.body.sensor.as_str());
        self.body.now.fold_into(acc)
      }
      fn check_hash(&self, h: &mut CheckHasher) {
        h.feed_field("station");
        h.feed_str(self.station.as_str());
        h.feed_field("body");
        h.feed_field("sensor");
        h.feed_str(self.body.sensor.as_str());
        h.feed_field("now");
        self.body.now.hash_into(h);
      }
      fn assert_expected_borrows(&self) {
        assert!(self.station.is_borrowed());
        assert!(self.body.sensor.is_borrowed());
        self.body.now.check_borrows();
      }
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $body_num<$a> {
      #[serde(borrow)]
      pub sensor: Str<$a>,
      pub now: $now_num,
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct $read_num<$a> {
      #[serde(borrow)]
      pub station: Str<$a>,
      #[serde(borrow)]
      pub body: $body_num<$a>,
    }

    impl BenchOutput for $read_num<'_> {
      fn fast_fold(&self) -> u64 {
        let acc = fold_str(0, self.station.as_str());
        let acc = fold_str(acc, self.body.sensor.as_str());
        self.body.now.fold_into(acc)
      }
      fn check_hash(&self, h: &mut CheckHasher) {
        h.feed_field("station");
        h.feed_str(self.station.as_str());
        h.feed_field("body");
        h.feed_field("sensor");
        h.feed_str(self.body.sensor.as_str());
        h.feed_field("now");
        self.body.now.hash_into(h);
      }
      fn assert_expected_borrows(&self) {
        assert!(self.station.is_borrowed());
        assert!(self.body.sensor.is_borrowed());
      }
    }

    #[inline(always)]
    pub fn $fn_now_str<$a, const GUESS: bool>(c: &mut Cursor<$a>) -> Result<$now_str<$a>, ReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_now_family!(@read_str $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match $names.index_of(&name) {
          $( Some($idx) => $field = once($field, define_now_family!(@read_str $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok($now_str {
        $( $field: need($field)?, )+
      })
    }

    #[inline(always)]
    pub fn $fn_now_num<const GUESS: bool>(c: &mut Cursor<'_>) -> Result<$now_num, ReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_now_family!(@read_num $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match $names.index_of(&name) {
          $( Some($idx) => $field = once($field, define_now_family!(@read_num $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok($now_num {
        $( $field: need($field)?, )+
      })
    }

    pub fn $fn_read_str<$a, const GUESS: bool>(text: &$a str) -> Result<$read_str<$a>, ReadError> {
      let mut c = Cursor::new(text, Limits::new());
      let (mut station, mut body) = (None, None);
      let mut more = c.enter_object()?;
      if GUESS {
        if more && c.key_is(&W_STATION) {
          station = Some(read_text(&mut c)?);
          more = c.next_member()?;
        }
        if more && c.key_is(&W_BODY) {
          let (mut sensor, mut now) = (None, None);
          let mut bmore = c.enter_object()?;
          if bmore && c.key_is(&W_SENSOR) {
            sensor = Some(read_text(&mut c)?);
            bmore = c.next_member()?;
          }
          if bmore && c.key_is(&W_NOW) {
            now = Some($fn_now_str::<GUESS>(&mut c)?);
            bmore = c.next_member()?;
          }
          while bmore {
            let name = c.key()?;
            match N_SENSOR_NOW.index_of(&name) {
              Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
              Some(1) => now = once(now, $fn_now_str::<GUESS>(&mut c)?)?,
              _ => c.pass()?,
            }
            bmore = c.next_member()?;
          }
          body = Some($body_str { sensor: need(sensor)?, now: need(now)? });
          more = c.next_member()?;
        }
      }
      while more {
        let name = c.key()?;
        match N_STATION_BODY.index_of(&name) {
          Some(0) => station = once(station, read_text(&mut c)?)?,
          Some(1) => {
            let (mut sensor, mut now) = (None, None);
            let mut bmore = c.enter_object()?;
            while bmore {
              let bname = c.key()?;
              match N_SENSOR_NOW.index_of(&bname) {
                Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
                Some(1) => now = once(now, $fn_now_str::<GUESS>(&mut c)?)?,
                _ => c.pass()?,
              }
              bmore = c.next_member()?;
            }
            body = once(body, $body_str { sensor: need(sensor)?, now: need(now)? })?;
          }
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      c.end()?;
      Ok($read_str { station: need(station)?, body: need(body)? })
    }

    pub fn $fn_read_num<$a, const GUESS: bool>(text: &$a str) -> Result<$read_num<$a>, ReadError> {
      let mut c = Cursor::new(text, Limits::new());
      let (mut station, mut body) = (None, None);
      let mut more = c.enter_object()?;
      if GUESS {
        if more && c.key_is(&W_STATION) {
          station = Some(read_text(&mut c)?);
          more = c.next_member()?;
        }
        if more && c.key_is(&W_BODY) {
          let (mut sensor, mut now) = (None, None);
          let mut bmore = c.enter_object()?;
          if bmore && c.key_is(&W_SENSOR) {
            sensor = Some(read_text(&mut c)?);
            bmore = c.next_member()?;
          }
          if bmore && c.key_is(&W_NOW) {
            now = Some($fn_now_num::<GUESS>(&mut c)?);
            bmore = c.next_member()?;
          }
          while bmore {
            let name = c.key()?;
            match N_SENSOR_NOW.index_of(&name) {
              Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
              Some(1) => now = once(now, $fn_now_num::<GUESS>(&mut c)?)?,
              _ => c.pass()?,
            }
            bmore = c.next_member()?;
          }
          body = Some($body_num { sensor: need(sensor)?, now: need(now)? });
          more = c.next_member()?;
        }
      }
      while more {
        let name = c.key()?;
        match N_STATION_BODY.index_of(&name) {
          Some(0) => station = once(station, read_text(&mut c)?)?,
          Some(1) => {
            let (mut sensor, mut now) = (None, None);
            let mut bmore = c.enter_object()?;
            while bmore {
              let bname = c.key()?;
              match N_SENSOR_NOW.index_of(&bname) {
                Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
                Some(1) => now = once(now, $fn_now_num::<GUESS>(&mut c)?)?,
                _ => c.pass()?,
              }
              bmore = c.next_member()?;
            }
            body = once(body, $body_num { sensor: need(sensor)?, now: need(now)? })?;
          }
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      c.end()?;
      Ok($read_num { station: need(station)?, body: need(body)? })
    }
  };

  (@read_str scalar, $c:ident) => { read_text($c) };
  (@read_str pair, $c:ident) => { read_str_pair($c) };
  (@read_num scalar, $c:ident) => { read_dec($c) };
  (@read_num pair, $c:ident) => { read_dec_pair($c) };

  (@fold_str scalar, $acc:ident, $val:expr) => { fold_str($acc, $val.as_str()) };
  (@fold_str pair, $acc:ident, $val:expr) => {{
    let a = fold_str($acc, $val[0].as_str());
    fold_str(a, $val[1].as_str())
  }};
  (@fold_num scalar, $acc:ident, $val:expr) => { fold_dec($acc, $val) };
  (@fold_num pair, $acc:ident, $val:expr) => {{
    let a = fold_dec($acc, $val[0]);
    fold_dec(a, $val[1])
  }};

  (@hash_str scalar, $h:ident, $val:expr) => { $h.feed_str($val.as_str()); };
  (@hash_str pair, $h:ident, $val:expr) => {{
    $h.feed_seq_len(2);
    $h.feed_str($val[0].as_str());
    $h.feed_str($val[1].as_str());
  }};
  (@hash_num scalar, $h:ident, $val:expr) => { $h.feed_dec($val); };
  (@hash_num pair, $h:ident, $val:expr) => {{
    $h.feed_seq_len(2);
    $h.feed_dec($val[0]);
    $h.feed_dec($val[1]);
  }};

  (@borrow_str scalar, $val:expr) => { assert!($val.is_borrowed()); };
  (@borrow_str pair, $val:expr) => {{
    assert!($val[0].is_borrowed());
    assert!($val[1].is_borrowed());
  }};
}

define_now_family!(
  lt: 'a,
  now_str: Now1, now_num: Now1Num,
  body_str: Reading1Body, body_num: Reading1BodyNum,
  read_str: Reading1, read_num: Reading1Num,
  fn_now_str: read_now1, fn_now_num: read_now1_num,
  fn_read_str: read_reading1, fn_read_num: read_reading1_num,
  names: N_NOW1,
  fields: [
    (0, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
  ]
);

define_now_family!(
  lt: 'a,
  now_str: Now3, now_num: Now3Num,
  body_str: Reading3Body, body_num: Reading3BodyNum,
  read_str: Reading3, read_num: Reading3Num,
  fn_now_str: read_now3, fn_now_num: read_now3_num,
  fn_read_str: read_reading3, fn_read_num: read_reading3_num,
  names: N_NOW3,
  fields: [
    (0, dewfall, "dewfall", W_DEWFALL, scalar, Str<'a>, Decimal),
    (1, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
    (2, mid_mm, "midMm", W_MID_MM, scalar, Str<'a>, Decimal),
  ]
);

define_now_family!(
  lt: 'a,
  now_str: Now5, now_num: Now5Num,
  body_str: Reading5Body, body_num: Reading5BodyNum,
  read_str: Reading5, read_num: Reading5Num,
  fn_now_str: read_now5, fn_now_num: read_now5_num,
  fn_read_str: read_reading5, fn_read_num: read_reading5_num,
  names: N_NOW5,
  fields: [
    (0, dewfall, "dewfall", W_DEWFALL, scalar, Str<'a>, Decimal),
    (1, prev_day_mm, "prevDayMm", W_PREV_DAY_MM, scalar, Str<'a>, Decimal),
    (2, gauge_sum, "gaugeSum", W_GAUGE_SUM, scalar, Str<'a>, Decimal),
    (3, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
    (4, mid_mm, "midMm", W_MID_MM, scalar, Str<'a>, Decimal),
  ]
);

define_now_family!(
  lt: 'a,
  now_str: Now7, now_num: Now7Num,
  body_str: Reading7Body, body_num: Reading7BodyNum,
  read_str: Reading7, read_num: Reading7Num,
  fn_now_str: read_now7, fn_now_num: read_now7_num,
  fn_read_str: read_reading7, fn_read_num: read_reading7_num,
  names: N_NOW7,
  fields: [
    (0, dewfall, "dewfall", W_DEWFALL, scalar, Str<'a>, Decimal),
    (1, soil_moisture, "soilMoisture", W_SOIL_MOISTURE, scalar, Str<'a>, Decimal),
    (2, prev_day_mm, "prevDayMm", W_PREV_DAY_MM, scalar, Str<'a>, Decimal),
    (3, seepage, "seepage", W_SEEPAGE, scalar, Str<'a>, Decimal),
    (4, gauge_sum, "gaugeSum", W_GAUGE_SUM, scalar, Str<'a>, Decimal),
    (5, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
    (6, mid_mm, "midMm", W_MID_MM, scalar, Str<'a>, Decimal),
  ]
);

define_now_family!(
  lt: 'a,
  now_str: Now10, now_num: Now10Num,
  body_str: Reading10Body, body_num: Reading10BodyNum,
  read_str: Reading10, read_num: Reading10Num,
  fn_now_str: read_now10, fn_now_num: read_now10_num,
  fn_read_str: read_reading10, fn_read_num: read_reading10_num,
  names: N_NOW10,
  fields: [
    (0, dewfall, "dewfall", W_DEWFALL, scalar, Str<'a>, Decimal),
    (1, soil_moisture, "soilMoisture", W_SOIL_MOISTURE, scalar, Str<'a>, Decimal),
    (2, prev_day_mm, "prevDayMm", W_PREV_DAY_MM, scalar, Str<'a>, Decimal),
    (3, day_runoff, "dayRunoff", W_DAY_RUNOFF, scalar, Str<'a>, Decimal),
    (4, seepage, "seepage", W_SEEPAGE, scalar, Str<'a>, Decimal),
    (5, gauge_sum, "gaugeSum", W_GAUGE_SUM, scalar, Str<'a>, Decimal),
    (6, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
    (7, mid_mm, "midMm", W_MID_MM, scalar, Str<'a>, Decimal),
    (8, extremes, "extremes_", W_EXTREMES, pair, [Str<'a>; 2], [Decimal; 2]),
    (9, day_litres, "dayLitres_", W_DAY_LITRES, scalar, Str<'a>, Decimal),
  ]
);

define_now_family!(
  lt: 'a,
  now_str: Now21, now_num: Now21Num,
  body_str: Reading21Body, body_num: Reading21BodyNum,
  read_str: Reading21, read_num: Reading21Num,
  fn_now_str: read_now21, fn_now_num: read_now21_num,
  fn_read_str: read_reading21, fn_read_num: read_reading21_num,
  names: N_NOW21,
  fields: [
    (0, dewfall, "dewfall", W_DEWFALL, scalar, Str<'a>, Decimal),
    (1, soil_moisture, "soilMoisture", W_SOIL_MOISTURE, scalar, Str<'a>, Decimal),
    (2, prev_day_mm, "prevDayMm", W_PREV_DAY_MM, scalar, Str<'a>, Decimal),
    (3, day_runoff, "dayRunoff", W_DAY_RUNOFF, scalar, Str<'a>, Decimal),
    (4, seepage, "seepage", W_SEEPAGE, scalar, Str<'a>, Decimal),
    (5, gauge_sum, "gaugeSum", W_GAUGE_SUM, scalar, Str<'a>, Decimal),
    (6, mean_mm, "meanMm", W_MEAN_MM, scalar, Str<'a>, Decimal),
    (7, mid_mm, "midMm", W_MID_MM, scalar, Str<'a>, Decimal),
    (8, extremes, "extremes_", W_EXTREMES, pair, [Str<'a>; 2], [Decimal; 2]),
    (9, day_litres, "dayLitres_", W_DAY_LITRES, scalar, Str<'a>, Decimal),
    (10, wind_kph, "windKph", W_WIND_KPH, scalar, Str<'a>, Decimal),
    (11, gust_kph, "gustKph", W_GUST_KPH, scalar, Str<'a>, Decimal),
    (12, humidity, "humidity", W_HUMIDITY, scalar, Str<'a>, Decimal),
    (13, pressure, "pressure", W_PRESSURE, scalar, Str<'a>, Decimal),
    (14, solar_wm2, "solarWm2", W_SOLAR_WM2, scalar, Str<'a>, Decimal),
    (15, uv_index, "uvIndex", W_UV_INDEX, scalar, Str<'a>, Decimal),
    (16, rain_rate, "rainRate", W_RAIN_RATE, scalar, Str<'a>, Decimal),
    (17, temp_min_c, "tempMinC", W_TEMP_MIN_C, scalar, Str<'a>, Decimal),
    (18, temp_max_c, "tempMaxC", W_TEMP_MAX_C, scalar, Str<'a>, Decimal),
    (19, dew_point_c, "dewPointC", W_DEW_POINT_C, scalar, Str<'a>, Decimal),
    (20, cloud_pct, "cloudPct", W_CLOUD_PCT, scalar, Str<'a>, Decimal),
  ]
);

/// List of reading items (`reading-1k`, `reading-2.6k`, `reading-21k`, `reading-66k`).
#[derive(Debug, PartialEq, Eq)]
pub struct ReadingList<'a>(pub Vec<Reading10Body<'a>>);

impl<'de: 'a, 'a> Deserialize<'de> for ReadingList<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    Vec::<Reading10Body<'de>>::deserialize(deserializer).map(ReadingList)
  }
}

impl BenchOutput for ReadingList<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = mix_u64(0, self.0.len() as u64);
    for item in &self.0 {
      acc = fold_str(acc, item.sensor.as_str());
      acc = item.now.fold_into(acc);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.0.len());
    for item in &self.0 {
      h.feed_field("sensor");
      h.feed_str(item.sensor.as_str());
      h.feed_field("now");
      item.now.hash_into(h);
    }
  }

  fn assert_expected_borrows(&self) {
    for item in &self.0 {
      assert!(item.sensor.is_borrowed());
      item.now.check_borrows();
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ReadingListNum<'a>(pub Vec<Reading10BodyNum<'a>>);

impl<'de: 'a, 'a> Deserialize<'de> for ReadingListNum<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    Vec::<Reading10BodyNum<'de>>::deserialize(deserializer).map(ReadingListNum)
  }
}

impl BenchOutput for ReadingListNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = mix_u64(0, self.0.len() as u64);
    for item in &self.0 {
      acc = fold_str(acc, item.sensor.as_str());
      acc = item.now.fold_into(acc);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.0.len());
    for item in &self.0 {
      h.feed_field("sensor");
      h.feed_str(item.sensor.as_str());
      h.feed_field("now");
      item.now.hash_into(h);
    }
  }

  fn assert_expected_borrows(&self) {
    for item in &self.0 {
      assert!(item.sensor.is_borrowed());
    }
  }
}

pub fn read_reading_list<'a, const GUESS: bool>(
  text: &'a str,
) -> Result<ReadingList<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut sensor, mut now) = (None, None);
    let mut omore = c.enter_object()?;
    if GUESS {
      if omore && c.key_is(&W_SENSOR) {
        sensor = Some(read_text(&mut c)?);
        omore = c.next_member()?;
      }
      if omore && c.key_is(&W_NOW) {
        now = Some(read_now10::<GUESS>(&mut c)?);
        omore = c.next_member()?;
      }
    }
    while omore {
      let name = c.key()?;
      match N_SENSOR_NOW.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
        Some(1) => now = once(now, read_now10::<GUESS>(&mut c)?)?,
        _ => c.pass()?,
      }
      omore = c.next_member()?;
    }
    out.push(Reading10Body {
      sensor: need(sensor)?,
      now: need(now)?,
    });
    more = c.next_element()?;
  }
  c.end()?;
  Ok(ReadingList(out))
}

pub fn read_reading_list_num<'a, const GUESS: bool>(
  text: &'a str,
) -> Result<ReadingListNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut sensor, mut now) = (None, None);
    let mut omore = c.enter_object()?;
    if GUESS {
      if omore && c.key_is(&W_SENSOR) {
        sensor = Some(read_text(&mut c)?);
        omore = c.next_member()?;
      }
      if omore && c.key_is(&W_NOW) {
        now = Some(read_now10_num::<GUESS>(&mut c)?);
        omore = c.next_member()?;
      }
    }
    while omore {
      let name = c.key()?;
      match N_SENSOR_NOW.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
        Some(1) => now = once(now, read_now10_num::<GUESS>(&mut c)?)?,
        _ => c.pass()?,
      }
      omore = c.next_member()?;
    }
    out.push(Reading10BodyNum {
      sensor: need(sensor)?,
      now: need(now)?,
    });
    more = c.next_element()?;
  }
  c.end()?;
  Ok(ReadingListNum(out))
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 3. update
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_K_LO: Word = Word::new("k").unwrap();
const W_K_HI: Word = Word::new("K").unwrap();
const W_N: Word = Word::new("n").unwrap();
const W_P_HI: Word = Word::new("P").unwrap();
const W_P_LO: Word = Word::new("p").unwrap();
const W_X: Word = Word::new("x").unwrap();
const W_Y: Word = Word::new("y").unwrap();
static N_UPDATE: Names<7> = Names::new(["k", "K", "n", "P", "p", "x", "y"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Update<'a> {
  #[serde(borrow)]
  pub k: Str<'a>,
  #[serde(rename = "K")]
  pub k_ts: u64,
  #[serde(borrow)]
  pub n: Str<'a>,
  #[serde(rename = "P")]
  pub p_hi: u64,
  pub p: u64,
  #[serde(borrow)]
  pub x: Vec<[Str<'a>; 2]>,
  #[serde(borrow)]
  pub y: Vec<[Str<'a>; 2]>,
}

impl BenchOutput for Update<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.k.as_str());
    acc = mix_u64(acc, self.k_ts);
    acc = fold_str(acc, self.n.as_str());
    acc = mix_u64(acc, self.p_hi);
    acc = mix_u64(acc, self.p);
    for pair in &self.x {
      acc = fold_str(acc, pair[0].as_str());
      acc = fold_str(acc, pair[1].as_str());
    }
    for pair in &self.y {
      acc = fold_str(acc, pair[0].as_str());
      acc = fold_str(acc, pair[1].as_str());
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("k");
    h.feed_str(self.k.as_str());
    h.feed_field("K");
    h.feed_u64(self.k_ts);
    h.feed_field("n");
    h.feed_str(self.n.as_str());
    h.feed_field("P");
    h.feed_u64(self.p_hi);
    h.feed_field("p");
    h.feed_u64(self.p);
    h.feed_field("x");
    h.feed_seq_len(self.x.len());
    for pair in &self.x {
      h.feed_seq_len(2);
      h.feed_str(pair[0].as_str());
      h.feed_str(pair[1].as_str());
    }
    h.feed_field("y");
    h.feed_seq_len(self.y.len());
    for pair in &self.y {
      h.feed_seq_len(2);
      h.feed_str(pair[0].as_str());
      h.feed_str(pair[1].as_str());
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.k.is_borrowed());
    assert!(self.n.is_borrowed());
    for pair in self.x.iter().chain(&self.y) {
      assert!(pair[0].is_borrowed());
      assert!(pair[1].is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct UpdateNum<'a> {
  #[serde(borrow)]
  pub k: Str<'a>,
  #[serde(rename = "K")]
  pub k_ts: u64,
  #[serde(borrow)]
  pub n: Str<'a>,
  #[serde(rename = "P")]
  pub p_hi: u64,
  pub p: u64,
  pub x: Vec<[Decimal; 2]>,
  pub y: Vec<[Decimal; 2]>,
}

impl BenchOutput for UpdateNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.k.as_str());
    acc = mix_u64(acc, self.k_ts);
    acc = fold_str(acc, self.n.as_str());
    acc = mix_u64(acc, self.p_hi);
    acc = mix_u64(acc, self.p);
    for pair in &self.x {
      acc = fold_dec(acc, pair[0]);
      acc = fold_dec(acc, pair[1]);
    }
    for pair in &self.y {
      acc = fold_dec(acc, pair[0]);
      acc = fold_dec(acc, pair[1]);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("k");
    h.feed_str(self.k.as_str());
    h.feed_field("K");
    h.feed_u64(self.k_ts);
    h.feed_field("n");
    h.feed_str(self.n.as_str());
    h.feed_field("P");
    h.feed_u64(self.p_hi);
    h.feed_field("p");
    h.feed_u64(self.p);
    h.feed_field("x");
    h.feed_seq_len(self.x.len());
    for pair in &self.x {
      h.feed_seq_len(2);
      h.feed_dec(pair[0]);
      h.feed_dec(pair[1]);
    }
    h.feed_field("y");
    h.feed_seq_len(self.y.len());
    for pair in &self.y {
      h.feed_seq_len(2);
      h.feed_dec(pair[0]);
      h.feed_dec(pair[1]);
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.k.is_borrowed());
    assert!(self.n.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct UpdateFew {
  pub p: u64,
}

impl BenchOutput for UpdateFew {
  fn fast_fold(&self) -> u64 {
    mix_u64(0, self.p)
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("p");
    h.feed_u64(self.p);
  }

  fn assert_expected_borrows(&self) {}
}

#[inline(always)]
fn read_str_pairs<'a>(c: &mut Cursor<'a>) -> Result<Vec<[Str<'a>; 2]>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    out.push(read_str_pair(c)?);
    more = c.next_element()?;
  }
  Ok(out)
}

#[inline(always)]
fn read_dec_pairs(c: &mut Cursor<'_>) -> Result<Vec<[Decimal; 2]>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    out.push(read_dec_pair(c)?);
    more = c.next_element()?;
  }
  Ok(out)
}

pub fn read_update<'a, const GUESS: bool>(text: &'a str) -> Result<Update<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut k, mut k_ts, mut n, mut p_hi, mut p, mut x, mut y) =
    (None, None, None, None, None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_K_LO) {
      k = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_K_HI) {
      k_ts = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_N) {
      n = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_P_HI) {
      p_hi = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_P_LO) {
      p = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_X) {
      x = Some(read_str_pairs(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_Y) {
      y = Some(read_str_pairs(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_UPDATE.index_of(&name) {
      Some(0) => k = once(k, read_text(&mut c)?)?,
      Some(1) => k_ts = once(k_ts, read_u64(&mut c)?)?,
      Some(2) => n = once(n, read_text(&mut c)?)?,
      Some(3) => p_hi = once(p_hi, read_u64(&mut c)?)?,
      Some(4) => p = once(p, read_u64(&mut c)?)?,
      Some(5) => x = once(x, read_str_pairs(&mut c)?)?,
      Some(6) => y = once(y, read_str_pairs(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(Update {
    k: need(k)?,
    k_ts: need(k_ts)?,
    n: need(n)?,
    p_hi: need(p_hi)?,
    p: need(p)?,
    x: need(x)?,
    y: need(y)?,
  })
}

pub fn read_update_num<'a, const GUESS: bool>(text: &'a str) -> Result<UpdateNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut k, mut k_ts, mut n, mut p_hi, mut p, mut x, mut y) =
    (None, None, None, None, None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_K_LO) {
      k = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_K_HI) {
      k_ts = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_N) {
      n = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_P_HI) {
      p_hi = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_P_LO) {
      p = Some(read_u64(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_X) {
      x = Some(read_dec_pairs(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_Y) {
      y = Some(read_dec_pairs(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_UPDATE.index_of(&name) {
      Some(0) => k = once(k, read_text(&mut c)?)?,
      Some(1) => k_ts = once(k_ts, read_u64(&mut c)?)?,
      Some(2) => n = once(n, read_text(&mut c)?)?,
      Some(3) => p_hi = once(p_hi, read_u64(&mut c)?)?,
      Some(4) => p = once(p, read_u64(&mut c)?)?,
      Some(5) => x = once(x, read_dec_pairs(&mut c)?)?,
      Some(6) => y = once(y, read_dec_pairs(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(UpdateNum {
    k: need(k)?,
    k_ts: need(k_ts)?,
    n: need(n)?,
    p_hi: need(p_hi)?,
    p: need(p)?,
    x: need(x)?,
    y: need(y)?,
  })
}

pub const UPDATE_FEW_MASK: u64 = 1 << 4;

pub fn read_update_few(text: &str, selected: u64) -> Result<UpdateFew, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let mut p = None;
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_UPDATE, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      if i == 4 {
        p = Some(read_u64(&mut c)?);
      } else {
        c.pass()?;
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.end()?;
  Ok(UpdateFew { p: need(p)? })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 4. layers
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_LAYERS: Word = Word::new("layers").unwrap();
const W_CM: Word = Word::new("cm").unwrap();
const W_MM: Word = Word::new("mm").unwrap();
static N_LAYERS_BODY: Names<3> = Names::new(["sensor", "when", "layers"]).unwrap();
static N_LAYER_ITEM: Names<3> = Names::new(["cm", "mm", "n"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayerItem<'a> {
  #[serde(borrow)]
  pub cm: Str<'a>,
  #[serde(borrow)]
  pub mm: Str<'a>,
  pub n: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayersBody<'a> {
  #[serde(borrow)]
  pub sensor: Str<'a>,
  pub when: u64,
  #[serde(borrow)]
  pub layers: Vec<Vec<LayerItem<'a>>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Layers<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: LayersBody<'a>,
}

impl BenchOutput for Layers<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    acc = fold_str(acc, self.body.sensor.as_str());
    acc = mix_u64(acc, self.body.when);
    for grp in &self.body.layers {
      for item in grp {
        acc = fold_str(acc, item.cm.as_str());
        acc = fold_str(acc, item.mm.as_str());
        acc = mix_u64(acc, item.n);
      }
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_field("sensor");
    h.feed_str(self.body.sensor.as_str());
    h.feed_field("when");
    h.feed_u64(self.body.when);
    h.feed_field("layers");
    h.feed_seq_len(self.body.layers.len());
    for grp in &self.body.layers {
      h.feed_seq_len(grp.len());
      for item in grp {
        h.feed_field("cm");
        h.feed_str(item.cm.as_str());
        h.feed_field("mm");
        h.feed_str(item.mm.as_str());
        h.feed_field("n");
        h.feed_u64(item.n);
      }
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    assert!(self.body.sensor.is_borrowed());
    for grp in &self.body.layers {
      for item in grp {
        assert!(item.cm.is_borrowed());
        assert!(item.mm.is_borrowed());
      }
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayerItemNum {
  pub cm: Decimal,
  pub mm: Decimal,
  pub n: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayersBodyNum<'a> {
  #[serde(borrow)]
  pub sensor: Str<'a>,
  pub when: u64,
  pub layers: Vec<Vec<LayerItemNum>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayersNum<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: LayersBodyNum<'a>,
}

impl BenchOutput for LayersNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    acc = fold_str(acc, self.body.sensor.as_str());
    acc = mix_u64(acc, self.body.when);
    for grp in &self.body.layers {
      for item in grp {
        acc = fold_dec(acc, item.cm);
        acc = fold_dec(acc, item.mm);
        acc = mix_u64(acc, item.n);
      }
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_field("sensor");
    h.feed_str(self.body.sensor.as_str());
    h.feed_field("when");
    h.feed_u64(self.body.when);
    h.feed_field("layers");
    h.feed_seq_len(self.body.layers.len());
    for grp in &self.body.layers {
      h.feed_seq_len(grp.len());
      for item in grp {
        h.feed_field("cm");
        h.feed_dec(item.cm);
        h.feed_field("mm");
        h.feed_dec(item.mm);
        h.feed_field("n");
        h.feed_u64(item.n);
      }
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    assert!(self.body.sensor.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayerItemFew<'a> {
  #[serde(borrow)]
  pub cm: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayersBodyFew<'a> {
  #[serde(borrow)]
  pub layers: Vec<Vec<LayerItemFew<'a>>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LayersFew<'a> {
  #[serde(borrow)]
  pub body: LayersBodyFew<'a>,
}

impl BenchOutput for LayersFew<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = 0u64;
    for grp in &self.body.layers {
      for item in grp {
        acc = fold_str(acc, item.cm.as_str());
      }
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.body.layers.len());
    for grp in &self.body.layers {
      h.feed_seq_len(grp.len());
      for item in grp {
        h.feed_field("cm");
        h.feed_str(item.cm.as_str());
      }
    }
  }

  fn assert_expected_borrows(&self) {
    for grp in &self.body.layers {
      for item in grp {
        assert!(item.cm.is_borrowed());
      }
    }
  }
}

#[inline(always)]
fn read_layers_matrix<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<Vec<Vec<LayerItem<'a>>>, ReadError> {
  let mut outer = Vec::new();
  let mut omore = c.enter_array()?;
  while omore {
    let mut inner = Vec::new();
    let mut imore = c.enter_array()?;
    while imore {
      let (mut cm, mut mm, mut n) = (None, None, None);
      let mut m = c.enter_object()?;
      if GUESS {
        if m && c.key_is(&W_CM) {
          cm = Some(read_text(c)?);
          m = c.next_member()?;
        }
        if m && c.key_is(&W_MM) {
          mm = Some(read_text(c)?);
          m = c.next_member()?;
        }
        if m && c.key_is(&W_N) {
          n = Some(read_u64(c)?);
          m = c.next_member()?;
        }
      }
      while m {
        let name = c.key()?;
        match N_LAYER_ITEM.index_of(&name) {
          Some(0) => cm = once(cm, read_text(c)?)?,
          Some(1) => mm = once(mm, read_text(c)?)?,
          Some(2) => n = once(n, read_u64(c)?)?,
          _ => c.pass()?,
        }
        m = c.next_member()?;
      }
      inner.push(LayerItem {
        cm: need(cm)?,
        mm: need(mm)?,
        n: need(n)?,
      });
      imore = c.next_element()?;
    }
    outer.push(inner);
    omore = c.next_element()?;
  }
  Ok(outer)
}

#[inline(always)]
fn read_layers_matrix_num<const GUESS: bool>(
  c: &mut Cursor<'_>,
) -> Result<Vec<Vec<LayerItemNum>>, ReadError> {
  let mut outer = Vec::new();
  let mut omore = c.enter_array()?;
  while omore {
    let mut inner = Vec::new();
    let mut imore = c.enter_array()?;
    while imore {
      let (mut cm, mut mm, mut n) = (None, None, None);
      let mut m = c.enter_object()?;
      if GUESS {
        if m && c.key_is(&W_CM) {
          cm = Some(read_dec(c)?);
          m = c.next_member()?;
        }
        if m && c.key_is(&W_MM) {
          mm = Some(read_dec(c)?);
          m = c.next_member()?;
        }
        if m && c.key_is(&W_N) {
          n = Some(read_u64(c)?);
          m = c.next_member()?;
        }
      }
      while m {
        let name = c.key()?;
        match N_LAYER_ITEM.index_of(&name) {
          Some(0) => cm = once(cm, read_dec(c)?)?,
          Some(1) => mm = once(mm, read_dec(c)?)?,
          Some(2) => n = once(n, read_u64(c)?)?,
          _ => c.pass()?,
        }
        m = c.next_member()?;
      }
      inner.push(LayerItemNum {
        cm: need(cm)?,
        mm: need(mm)?,
        n: need(n)?,
      });
      imore = c.next_element()?;
    }
    outer.push(inner);
    omore = c.next_element()?;
  }
  Ok(outer)
}

pub fn read_layers<'a, const GUESS: bool>(text: &'a str) -> Result<Layers<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_layers_body::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_layers_body::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(Layers {
    station: need(station)?,
    body: need(body)?,
  })
}

#[inline(always)]
fn read_layers_body<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<LayersBody<'a>, ReadError> {
  let (mut sensor, mut when, mut layers) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_SENSOR) {
      sensor = Some(read_text(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_WHEN) {
      when = Some(read_u64(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_LAYERS) {
      layers = Some(read_layers_matrix::<GUESS>(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_LAYERS_BODY.index_of(&name) {
      Some(0) => sensor = once(sensor, read_text(c)?)?,
      Some(1) => when = once(when, read_u64(c)?)?,
      Some(2) => layers = once(layers, read_layers_matrix::<GUESS>(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(LayersBody {
    sensor: need(sensor)?,
    when: need(when)?,
    layers: need(layers)?,
  })
}

pub fn read_layers_num<'a, const GUESS: bool>(text: &'a str) -> Result<LayersNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_layers_body_num::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_layers_body_num::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(LayersNum {
    station: need(station)?,
    body: need(body)?,
  })
}

#[inline(always)]
fn read_layers_body_num<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<LayersBodyNum<'a>, ReadError> {
  let (mut sensor, mut when, mut layers) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_SENSOR) {
      sensor = Some(read_text(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_WHEN) {
      when = Some(read_u64(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_LAYERS) {
      layers = Some(read_layers_matrix_num::<GUESS>(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_LAYERS_BODY.index_of(&name) {
      Some(0) => sensor = once(sensor, read_text(c)?)?,
      Some(1) => when = once(when, read_u64(c)?)?,
      Some(2) => layers = once(layers, read_layers_matrix_num::<GUESS>(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(LayersBodyNum {
    sensor: need(sensor)?,
    when: need(when)?,
    layers: need(layers)?,
  })
}

pub const LAYERS_FEW_MASK: u64 = 1 << 0;

pub fn read_layers_few<'a>(text: &'a str, selected: u64) -> Result<LayersFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LAYERS_BODY, |i| i == 2)?.is_none() {
    return Err(ReadError::Missing);
  }
  let mut outer = Vec::new();
  let mut omore = c.enter_array()?;
  while omore {
    let mut inner = Vec::new();
    let mut imore = c.enter_array()?;
    while imore {
      let mut cm = None;
      if c.enter_object()? {
        let mut missing = selected;
        loop {
          let Some(i) = c.find(&N_LAYER_ITEM, |i| (missing >> i) & 1 != 0)? else {
            break;
          };
          if i == 0 {
            cm = Some(read_text(&mut c)?);
          } else {
            c.pass()?;
          }
          missing &= !(1 << i);
          if missing == 0 {
            c.leave()?;
            break;
          }
          if !c.next_member()? {
            break;
          }
        }
      }
      inner.push(LayerItemFew { cm: need(cm)? });
      imore = c.next_element()?;
    }
    outer.push(inner);
    omore = c.next_element()?;
  }
  c.finish()?;
  c.end()?;
  Ok(LayersFew {
    body: LayersBodyFew { layers: outer },
  })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 5. forty-fields
// ═══════════════════════════════════════════════════════════════════════════════════════════════

macro_rules! define_forty {
  ( lt: $a:lifetime, $( ($idx:literal, $field:ident, $json:literal, $word:ident, $kind:ident, #[$attr_str:meta], $ty_str:ty, $ty_num:ty) ),+ $(,)? ) => {
    $( const $word: Word = Word::new($json).unwrap(); )+
    static N_FORTY: Names<40> = Names::new([ $( $json ),+ ]).unwrap();

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct FortyBody<$a> {
      $(
        #[$attr_str]
        pub $field: $ty_str,
      )+
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct FortyBodyNum {
      $(
        #[serde(rename = $json)]
        pub $field: $ty_num,
      )+
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct FortyFields<$a> {
      #[serde(borrow)]
      pub kind: Str<$a>,
      #[serde(borrow)]
      pub body: FortyBody<$a>,
    }

    impl BenchOutput for FortyFields<'_> {
      fn fast_fold(&self) -> u64 {
        let mut acc = fold_str(0, self.kind.as_str());
        $( acc = define_forty!(@fold_str $kind, acc, self.body.$field); )+
        acc
      }
      fn check_hash(&self, h: &mut CheckHasher) {
        h.feed_field("kind");
        h.feed_str(self.kind.as_str());
        h.feed_field("body");
        $(
          h.feed_field($json);
          define_forty!(@hash_str $kind, h, self.body.$field);
        )+
      }
      fn assert_expected_borrows(&self) {
        assert!(self.kind.is_borrowed());
        $( define_forty!(@borrow_str $kind, self.body.$field); )+
      }
    }

    #[derive(Debug, PartialEq, Eq, Deserialize)]
    pub struct FortyFieldsNum<$a> {
      #[serde(borrow)]
      pub kind: Str<$a>,
      pub body: FortyBodyNum,
    }

    impl BenchOutput for FortyFieldsNum<'_> {
      fn fast_fold(&self) -> u64 {
        let mut acc = fold_str(0, self.kind.as_str());
        $( acc = define_forty!(@fold_num $kind, acc, self.body.$field); )+
        acc
      }
      fn check_hash(&self, h: &mut CheckHasher) {
        h.feed_field("kind");
        h.feed_str(self.kind.as_str());
        h.feed_field("body");
        $(
          h.feed_field($json);
          define_forty!(@hash_num $kind, h, self.body.$field);
        )+
      }
      fn assert_expected_borrows(&self) {
        assert!(self.kind.is_borrowed());
      }
    }

    #[inline(always)]
    fn read_forty_body<$a, const GUESS: bool>(c: &mut Cursor<$a>) -> Result<FortyBody<$a>, ReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_forty!(@read_str $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match N_FORTY.index_of(&name) {
          $( Some($idx) => $field = once($field, define_forty!(@read_str $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok(FortyBody { $( $field: need($field)?, )+ })
    }

    #[inline(always)]
    fn read_forty_body_num<const GUESS: bool>(c: &mut Cursor<'_>) -> Result<FortyBodyNum, ReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_forty!(@read_num $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match N_FORTY.index_of(&name) {
          $( Some($idx) => $field = once($field, define_forty!(@read_num $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok(FortyBodyNum { $( $field: need($field)?, )+ })
    }
  };

  (@read_str int, $c:ident) => { read_u64($c) };
  (@read_str dec, $c:ident) => { read_text($c) };
  (@read_num int, $c:ident) => { read_u64($c) };
  (@read_num dec, $c:ident) => { read_dec($c) };
  (@fold_str int, $acc:ident, $val:expr) => { mix_u64($acc, $val) };
  (@fold_str dec, $acc:ident, $val:expr) => { fold_str($acc, $val.as_str()) };
  (@fold_num int, $acc:ident, $val:expr) => { mix_u64($acc, $val) };
  (@fold_num dec, $acc:ident, $val:expr) => { fold_dec($acc, $val) };
  (@hash_str int, $h:ident, $val:expr) => { $h.feed_u64($val); };
  (@hash_str dec, $h:ident, $val:expr) => { $h.feed_str($val.as_str()); };
  (@hash_num int, $h:ident, $val:expr) => { $h.feed_u64($val); };
  (@hash_num dec, $h:ident, $val:expr) => { $h.feed_dec($val); };
  (@borrow_str int, $val:expr) => {};
  (@borrow_str dec, $val:expr) => { assert!($val.is_borrowed()); };
}

define_forty!(
  lt: 'a,
  (0, f00, "f00Rate", WF00, int, #[serde(rename = "f00Rate")], u64, u64),
  (1, f01, "f01", WF01, dec, #[serde(rename = "f01", borrow)], Str<'a>, Decimal),
  (2, f02, "f02Rate", WF02, int, #[serde(rename = "f02Rate")], u64, u64),
  (3, f03, "f03", WF03, dec, #[serde(rename = "f03", borrow)], Str<'a>, Decimal),
  (4, f04, "f04", WF04, int, #[serde(rename = "f04")], u64, u64),
  (5, f05, "f05Average24", WF05, dec, #[serde(rename = "f05Average24", borrow)], Str<'a>, Decimal),
  (6, f06, "f06Mm", WF06, int, #[serde(rename = "f06Mm")], u64, u64),
  (7, f07, "f07", WF07, dec, #[serde(rename = "f07", borrow)], Str<'a>, Decimal),
  (8, f08, "f08", WF08, int, #[serde(rename = "f08")], u64, u64),
  (9, f09, "f09Mm", WF09, dec, #[serde(rename = "f09Mm", borrow)], Str<'a>, Decimal),
  (10, f10, "f10", WF10, int, #[serde(rename = "f10")], u64, u64),
  (11, f11, "f11Mm", WF11, dec, #[serde(rename = "f11Mm", borrow)], Str<'a>, Decimal),
  (12, f12, "f12", WF12, int, #[serde(rename = "f12")], u64, u64),
  (13, f13, "f13", WF13, dec, #[serde(rename = "f13", borrow)], Str<'a>, Decimal),
  (14, f14, "f14Mm", WF14, int, #[serde(rename = "f14Mm")], u64, u64),
  (15, f15, "f15Average24", WF15, dec, #[serde(rename = "f15Average24", borrow)], Str<'a>, Decimal),
  (16, f16, "f16Average24", WF16, int, #[serde(rename = "f16Average24")], u64, u64),
  (17, f17, "f17Mm", WF17, dec, #[serde(rename = "f17Mm", borrow)], Str<'a>, Decimal),
  (18, f18, "f18Mm", WF18, int, #[serde(rename = "f18Mm")], u64, u64),
  (19, f19, "f19Rate", WF19, dec, #[serde(rename = "f19Rate", borrow)], Str<'a>, Decimal),
  (20, f20, "f20Rate", WF20, int, #[serde(rename = "f20Rate")], u64, u64),
  (21, f21, "f21", WF21, dec, #[serde(rename = "f21", borrow)], Str<'a>, Decimal),
  (22, f22, "f22Mm", WF22, int, #[serde(rename = "f22Mm")], u64, u64),
  (23, f23, "f23Average24", WF23, dec, #[serde(rename = "f23Average24", borrow)], Str<'a>, Decimal),
  (24, f24, "f24", WF24, int, #[serde(rename = "f24")], u64, u64),
  (25, f25, "f25Rate", WF25, dec, #[serde(rename = "f25Rate", borrow)], Str<'a>, Decimal),
  (26, f26, "f26Average24", WF26, int, #[serde(rename = "f26Average24")], u64, u64),
  (27, f27, "f27", WF27, dec, #[serde(rename = "f27", borrow)], Str<'a>, Decimal),
  (28, f28, "f28", WF28, int, #[serde(rename = "f28")], u64, u64),
  (29, f29, "f29Average24", WF29, dec, #[serde(rename = "f29Average24", borrow)], Str<'a>, Decimal),
  (30, f30, "f30Rate", WF30, int, #[serde(rename = "f30Rate")], u64, u64),
  (31, f31, "f31Rate", WF31, dec, #[serde(rename = "f31Rate", borrow)], Str<'a>, Decimal),
  (32, f32, "f32Average24", WF32, int, #[serde(rename = "f32Average24")], u64, u64),
  (33, f33, "f33Rate", WF33, dec, #[serde(rename = "f33Rate", borrow)], Str<'a>, Decimal),
  (34, f34, "f34Average24", WF34, int, #[serde(rename = "f34Average24")], u64, u64),
  (35, f35, "f35Mm", WF35, dec, #[serde(rename = "f35Mm", borrow)], Str<'a>, Decimal),
  (36, f36, "f36Rate", WF36, int, #[serde(rename = "f36Rate")], u64, u64),
  (37, f37, "f37Average24", WF37, dec, #[serde(rename = "f37Average24", borrow)], Str<'a>, Decimal),
  (38, f38, "f38Average24", WF38, int, #[serde(rename = "f38Average24")], u64, u64),
  (39, f39, "f39Average24", WF39, dec, #[serde(rename = "f39Average24", borrow)], Str<'a>, Decimal),
);

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct FortyBodyFew<'a> {
  #[serde(rename = "f05Average24", borrow)]
  pub f05: Str<'a>,
  #[serde(rename = "f15Average24", borrow)]
  pub f15: Str<'a>,
  #[serde(rename = "f25Rate", borrow)]
  pub f25: Str<'a>,
  #[serde(rename = "f35Mm", borrow)]
  pub f35: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct FortyFew<'a> {
  #[serde(borrow)]
  pub body: FortyBodyFew<'a>,
}

impl BenchOutput for FortyFew<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.body.f05.as_str());
    let acc = fold_str(acc, self.body.f15.as_str());
    let acc = fold_str(acc, self.body.f25.as_str());
    fold_str(acc, self.body.f35.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("f05Average24");
    h.feed_str(self.body.f05.as_str());
    h.feed_field("f15Average24");
    h.feed_str(self.body.f15.as_str());
    h.feed_field("f25Rate");
    h.feed_str(self.body.f25.as_str());
    h.feed_field("f35Mm");
    h.feed_str(self.body.f35.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.body.f05.is_borrowed());
    assert!(self.body.f15.is_borrowed());
    assert!(self.body.f25.is_borrowed());
    assert!(self.body.f35.is_borrowed());
  }
}

pub fn read_forty<'a, const GUESS: bool>(text: &'a str) -> Result<FortyFields<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut kind, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_KIND) {
      kind = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_forty_body::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_KIND_BODY.index_of(&name) {
      Some(0) => kind = once(kind, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_forty_body::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(FortyFields {
    kind: need(kind)?,
    body: need(body)?,
  })
}

pub fn read_forty_num<'a, const GUESS: bool>(
  text: &'a str,
) -> Result<FortyFieldsNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut kind, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_KIND) {
      kind = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_forty_body_num::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_KIND_BODY.index_of(&name) {
      Some(0) => kind = once(kind, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_forty_body_num::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(FortyFieldsNum {
    kind: need(kind)?,
    body: need(body)?,
  })
}

pub const FORTY_FEW_MASK: u64 = (1 << 5) | (1 << 15) | (1 << 25) | (1 << 35);

pub fn read_forty_few<'a>(text: &'a str, selected: u64) -> Result<FortyFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_KIND_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  let (mut f05, mut f15, mut f25, mut f35) = (None, None, None, None);
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_FORTY, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      match i {
        5 => f05 = Some(read_text(&mut c)?),
        15 => f15 = Some(read_text(&mut c)?),
        25 => f25 = Some(read_text(&mut c)?),
        35 => f35 = Some(read_text(&mut c)?),
        _ => c.pass()?,
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.finish()?;
  c.end()?;
  Ok(FortyFew {
    body: FortyBodyFew {
      f05: need(f05)?,
      f15: need(f15)?,
      f25: need(f25)?,
      f35: need(f35)?,
    },
  })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 6. events
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_FROM: Word = Word::new("from").unwrap();
const W_SEAL: Word = Word::new("seal").unwrap();
const W_NUM: Word = Word::new("num").unwrap();
static N_EVENT: Names<7> =
  Names::new(["sensor", "from", "cm", "mm", "when", "seal", "num"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct EventItem<'a> {
  #[serde(borrow)]
  pub sensor: Str<'a>,
  #[serde(borrow)]
  pub from: Str<'a>,
  #[serde(borrow)]
  pub cm: Str<'a>,
  #[serde(borrow)]
  pub mm: Str<'a>,
  pub when: u64,
  #[serde(borrow)]
  pub seal: Str<'a>,
  pub num: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Events<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: Vec<EventItem<'a>>,
}

impl BenchOutput for Events<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    for ev in &self.body {
      acc = fold_str(acc, ev.sensor.as_str());
      acc = fold_str(acc, ev.from.as_str());
      acc = fold_str(acc, ev.cm.as_str());
      acc = fold_str(acc, ev.mm.as_str());
      acc = mix_u64(acc, ev.when);
      acc = fold_str(acc, ev.seal.as_str());
      acc = mix_u64(acc, ev.num);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_seq_len(self.body.len());
    for ev in &self.body {
      h.feed_field("sensor");
      h.feed_str(ev.sensor.as_str());
      h.feed_field("from");
      h.feed_str(ev.from.as_str());
      h.feed_field("cm");
      h.feed_str(ev.cm.as_str());
      h.feed_field("mm");
      h.feed_str(ev.mm.as_str());
      h.feed_field("when");
      h.feed_u64(ev.when);
      h.feed_field("seal");
      h.feed_str(ev.seal.as_str());
      h.feed_field("num");
      h.feed_u64(ev.num);
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    for ev in &self.body {
      assert!(ev.sensor.is_borrowed());
      assert!(ev.from.is_borrowed());
      assert!(ev.cm.is_borrowed());
      assert!(ev.mm.is_borrowed());
      assert!(ev.seal.is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct EventItemNum<'a> {
  #[serde(borrow)]
  pub sensor: Str<'a>,
  #[serde(borrow)]
  pub from: Str<'a>,
  pub cm: Decimal,
  pub mm: Decimal,
  pub when: u64,
  #[serde(borrow)]
  pub seal: Str<'a>,
  pub num: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct EventsNum<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: Vec<EventItemNum<'a>>,
}

impl BenchOutput for EventsNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    for ev in &self.body {
      acc = fold_str(acc, ev.sensor.as_str());
      acc = fold_str(acc, ev.from.as_str());
      acc = fold_dec(acc, ev.cm);
      acc = fold_dec(acc, ev.mm);
      acc = mix_u64(acc, ev.when);
      acc = fold_str(acc, ev.seal.as_str());
      acc = mix_u64(acc, ev.num);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_seq_len(self.body.len());
    for ev in &self.body {
      h.feed_field("sensor");
      h.feed_str(ev.sensor.as_str());
      h.feed_field("from");
      h.feed_str(ev.from.as_str());
      h.feed_field("cm");
      h.feed_dec(ev.cm);
      h.feed_field("mm");
      h.feed_dec(ev.mm);
      h.feed_field("when");
      h.feed_u64(ev.when);
      h.feed_field("seal");
      h.feed_str(ev.seal.as_str());
      h.feed_field("num");
      h.feed_u64(ev.num);
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    for ev in &self.body {
      assert!(ev.sensor.is_borrowed());
      assert!(ev.from.is_borrowed());
      assert!(ev.seal.is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct EventItemFew<'a> {
  #[serde(borrow)]
  pub cm: Str<'a>,
  #[serde(borrow)]
  pub mm: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct EventsFew<'a> {
  #[serde(borrow)]
  pub body: Vec<EventItemFew<'a>>,
}

impl BenchOutput for EventsFew<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = 0u64;
    for ev in &self.body {
      acc = fold_str(acc, ev.cm.as_str());
      acc = fold_str(acc, ev.mm.as_str());
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.body.len());
    for ev in &self.body {
      h.feed_field("cm");
      h.feed_str(ev.cm.as_str());
      h.feed_field("mm");
      h.feed_str(ev.mm.as_str());
    }
  }

  fn assert_expected_borrows(&self) {
    for ev in &self.body {
      assert!(ev.cm.is_borrowed());
      assert!(ev.mm.is_borrowed());
    }
  }
}

#[inline(always)]
fn read_events_vec<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<Vec<EventItem<'a>>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut sensor, mut from, mut cm, mut mm, mut when, mut seal, mut num) =
      (None, None, None, None, None, None, None);
    let mut m = c.enter_object()?;
    if GUESS {
      if m && c.key_is(&W_SENSOR) {
        sensor = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_FROM) {
        from = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_CM) {
        cm = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_MM) {
        mm = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_WHEN) {
        when = Some(read_u64(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_SEAL) {
        seal = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_NUM) {
        num = Some(read_u64(c)?);
        m = c.next_member()?;
      }
    }
    while m {
      let name = c.key()?;
      match N_EVENT.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(c)?)?,
        Some(1) => from = once(from, read_text(c)?)?,
        Some(2) => cm = once(cm, read_text(c)?)?,
        Some(3) => mm = once(mm, read_text(c)?)?,
        Some(4) => when = once(when, read_u64(c)?)?,
        Some(5) => seal = once(seal, read_text(c)?)?,
        Some(6) => num = once(num, read_u64(c)?)?,
        _ => c.pass()?,
      }
      m = c.next_member()?;
    }
    out.push(EventItem {
      sensor: need(sensor)?,
      from: need(from)?,
      cm: need(cm)?,
      mm: need(mm)?,
      when: need(when)?,
      seal: need(seal)?,
      num: need(num)?,
    });
    more = c.next_element()?;
  }
  Ok(out)
}

#[inline(always)]
fn read_events_vec_num<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<Vec<EventItemNum<'a>>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut sensor, mut from, mut cm, mut mm, mut when, mut seal, mut num) =
      (None, None, None, None, None, None, None);
    let mut m = c.enter_object()?;
    if GUESS {
      if m && c.key_is(&W_SENSOR) {
        sensor = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_FROM) {
        from = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_CM) {
        cm = Some(read_dec(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_MM) {
        mm = Some(read_dec(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_WHEN) {
        when = Some(read_u64(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_SEAL) {
        seal = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_NUM) {
        num = Some(read_u64(c)?);
        m = c.next_member()?;
      }
    }
    while m {
      let name = c.key()?;
      match N_EVENT.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(c)?)?,
        Some(1) => from = once(from, read_text(c)?)?,
        Some(2) => cm = once(cm, read_dec(c)?)?,
        Some(3) => mm = once(mm, read_dec(c)?)?,
        Some(4) => when = once(when, read_u64(c)?)?,
        Some(5) => seal = once(seal, read_text(c)?)?,
        Some(6) => num = once(num, read_u64(c)?)?,
        _ => c.pass()?,
      }
      m = c.next_member()?;
    }
    out.push(EventItemNum {
      sensor: need(sensor)?,
      from: need(from)?,
      cm: need(cm)?,
      mm: need(mm)?,
      when: need(when)?,
      seal: need(seal)?,
      num: need(num)?,
    });
    more = c.next_element()?;
  }
  Ok(out)
}

pub fn read_events<'a, const GUESS: bool>(text: &'a str) -> Result<Events<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_events_vec::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_events_vec::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(Events {
    station: need(station)?,
    body: need(body)?,
  })
}

pub fn read_events_num<'a, const GUESS: bool>(text: &'a str) -> Result<EventsNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_events_vec_num::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_events_vec_num::<GUESS>(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(EventsNum {
    station: need(station)?,
    body: need(body)?,
  })
}

pub const EVENTS_FEW_MASK: u64 = (1 << 2) | (1 << 3);

pub fn read_events_few<'a>(text: &'a str, selected: u64) -> Result<EventsFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  let mut body = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut cm, mut mm) = (None, None);
    if c.enter_object()? {
      let mut missing = selected;
      loop {
        let Some(i) = c.find(&N_EVENT, |i| (missing >> i) & 1 != 0)? else {
          break;
        };
        match i {
          2 => cm = Some(read_text(&mut c)?),
          3 => mm = Some(read_text(&mut c)?),
          _ => c.pass()?,
        }
        missing &= !(1 << i);
        if missing == 0 {
          c.leave()?;
          break;
        }
        if !c.next_member()? {
          break;
        }
      }
    }
    body.push(EventItemFew {
      cm: need(cm)?,
      mm: need(mm)?,
    });
    more = c.next_element()?;
  }
  c.finish()?;
  c.end()?;
  Ok(EventsFew { body })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 7. request
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_QUERY: Word = Word::new("query").unwrap();
const W_VARIABLES: Word = Word::new("variables").unwrap();
const W_OP_NAME: Word = Word::new("operationName").unwrap();
const W_ID: Word = Word::new("id").unwrap();
static N_REQUEST: Names<3> = Names::new(["query", "variables", "operationName"]).unwrap();
static N_VARS: Names<2> = Names::new(["id", "n"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RequestVars<'a> {
  #[serde(borrow)]
  pub id: Str<'a>,
  pub n: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Request<'a> {
  #[serde(borrow)]
  pub query: Str<'a>,
  #[serde(borrow)]
  pub variables: RequestVars<'a>,
  #[serde(rename = "operationName", borrow)]
  pub operation_name: Str<'a>,
}

impl BenchOutput for Request<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.query.as_str());
    let acc = fold_str(acc, self.variables.id.as_str());
    let acc = mix_u64(acc, self.variables.n);
    fold_str(acc, self.operation_name.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("query");
    h.feed_str(self.query.as_str());
    h.feed_field("variables");
    h.feed_field("id");
    h.feed_str(self.variables.id.as_str());
    h.feed_field("n");
    h.feed_u64(self.variables.n);
    h.feed_field("operationName");
    h.feed_str(self.operation_name.as_str());
  }

  fn assert_expected_borrows(&self) {
    // `query` contains `\n` and `\"` escapes so it must be decoded into `Cow::Owned`.
    assert!(!self.query.is_borrowed());
    assert!(self.variables.id.is_borrowed());
    assert!(self.operation_name.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RequestVarsNum {
  pub id: Decimal,
  pub n: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RequestNum<'a> {
  #[serde(borrow)]
  pub query: Str<'a>,
  pub variables: RequestVarsNum,
  #[serde(rename = "operationName", borrow)]
  pub operation_name: Str<'a>,
}

impl BenchOutput for RequestNum<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.query.as_str());
    let acc = fold_dec(acc, self.variables.id);
    let acc = mix_u64(acc, self.variables.n);
    fold_str(acc, self.operation_name.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("query");
    h.feed_str(self.query.as_str());
    h.feed_field("variables");
    h.feed_field("id");
    h.feed_dec(self.variables.id);
    h.feed_field("n");
    h.feed_u64(self.variables.n);
    h.feed_field("operationName");
    h.feed_str(self.operation_name.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(!self.query.is_borrowed());
    assert!(self.operation_name.is_borrowed());
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RequestFew<'a> {
  #[serde(rename = "operationName", borrow)]
  pub operation_name: Str<'a>,
}

impl BenchOutput for RequestFew<'_> {
  fn fast_fold(&self) -> u64 {
    fold_str(0, self.operation_name.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("operationName");
    h.feed_str(self.operation_name.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.operation_name.is_borrowed());
  }
}

#[inline(always)]
fn read_vars<'a, const GUESS: bool>(c: &mut Cursor<'a>) -> Result<RequestVars<'a>, ReadError> {
  let (mut id, mut n) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_ID) {
      id = Some(read_text(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_N) {
      n = Some(read_u64(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_VARS.index_of(&name) {
      Some(0) => id = once(id, read_text(c)?)?,
      Some(1) => n = once(n, read_u64(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(RequestVars {
    id: need(id)?,
    n: need(n)?,
  })
}

#[inline(always)]
fn read_vars_num<const GUESS: bool>(c: &mut Cursor<'_>) -> Result<RequestVarsNum, ReadError> {
  let (mut id, mut n) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_ID) {
      id = Some(read_dec(c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_N) {
      n = Some(read_u64(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_VARS.index_of(&name) {
      Some(0) => id = once(id, read_dec(c)?)?,
      Some(1) => n = once(n, read_u64(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(RequestVarsNum {
    id: need(id)?,
    n: need(n)?,
  })
}

pub fn read_request<'a, const GUESS: bool>(text: &'a str) -> Result<Request<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut query, mut variables, mut op) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_QUERY) {
      query = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_VARIABLES) {
      variables = Some(read_vars::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_OP_NAME) {
      op = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_REQUEST.index_of(&name) {
      Some(0) => query = once(query, read_text(&mut c)?)?,
      Some(1) => variables = once(variables, read_vars::<GUESS>(&mut c)?)?,
      Some(2) => op = once(op, read_text(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(Request {
    query: need(query)?,
    variables: need(variables)?,
    operation_name: need(op)?,
  })
}

pub fn read_request_num<'a, const GUESS: bool>(text: &'a str) -> Result<RequestNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut query, mut variables, mut op) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_QUERY) {
      query = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_VARIABLES) {
      variables = Some(read_vars_num::<GUESS>(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_OP_NAME) {
      op = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_REQUEST.index_of(&name) {
      Some(0) => query = once(query, read_text(&mut c)?)?,
      Some(1) => variables = once(variables, read_vars_num::<GUESS>(&mut c)?)?,
      Some(2) => op = once(op, read_text(&mut c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(RequestNum {
    query: need(query)?,
    variables: need(variables)?,
    operation_name: need(op)?,
  })
}

pub const REQUEST_FEW_MASK: u64 = 1 << 2;

pub fn read_request_few<'a>(text: &'a str, selected: u64) -> Result<RequestFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let mut op = None;
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_REQUEST, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      if i == 2 {
        op = Some(read_text(&mut c)?);
      } else {
        c.pass()?;
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.end()?;
  Ok(RequestFew {
    operation_name: need(op)?,
  })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 8. all-levels
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_LEVELS: Word = Word::new("levels").unwrap();
static N_LEVELS_BODY: Names<1> = Names::new(["levels"]).unwrap();
static N_LEVEL_WANT: Names<4> = Names::new(["BY100", "LCZ325", "DFRF550", "TU775"]).unwrap();
static N_LEVEL_100: Names<100> = Names::new([
  "MZ0",
  "BTH11",
  "LRH22",
  "VP33",
  "KMBS44",
  "VPB55",
  "BFY66",
  "ELX77",
  "HNPS88",
  "RBZ99",
  "BY100",
  "LKP110",
  "PLZ121",
  "RTV132",
  "EUY143",
  "KV154",
  "ZKD165",
  "KXREH176",
  "UPE187",
  "PF198",
  "LCZV209",
  "SCCC220",
  "ZQ231",
  "MFCAH242",
  "CPHUA253",
  "VNVSE264",
  "ZD275",
  "BYACK286",
  "DYB297",
  "HATM308",
  "AEY319",
  "LCZ325",
  "HHA330",
  "ESS341",
  "EQSSD352",
  "XFSR363",
  "PVC374",
  "NXES385",
  "MKKX396",
  "QAB407",
  "XC418",
  "ZPA429",
  "PYC440",
  "XX451",
  "PUD462",
  "AXX473",
  "UALP484",
  "CTK495",
  "PC506",
  "MRNK517",
  "BE528",
  "YAXCB539",
  "DFRF550",
  "EPRN561",
  "GDPK572",
  "LFL583",
  "KTBBP594",
  "HK605",
  "XMX616",
  "BFXD627",
  "QLM638",
  "EXHF649",
  "EEF660",
  "ZQB671",
  "SXB682",
  "KHM693",
  "EFCH704",
  "MEHSD715",
  "RAKM726",
  "RVX737",
  "KXPQ748",
  "UVTDZ759",
  "UG770",
  "TU775",
  "BP781",
  "ZEUQ792",
  "PQNQ803",
  "TAYN814",
  "DSUN825",
  "RTZU836",
  "KLK847",
  "XYMUH858",
  "YKU869",
  "MRU880",
  "CRZ891",
  "CLG902",
  "YASM913",
  "ZUFUQ924",
  "SZC935",
  "KVC946",
  "YUSRC957",
  "ZEH968",
  "KS979",
  "BF990",
  "DYR1001",
  "ENFM1012",
  "KUZ1023",
  "RUNGA1034",
  "XMGGX1045",
  "NVMH1056",
])
.unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LevelsBody<'a> {
  #[serde(borrow)]
  pub levels: Pairs<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AllLevels<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: LevelsBody<'a>,
}

impl BenchOutput for AllLevels<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    for (k, v) in &self.body.levels.0 {
      acc = fold_str(acc, k.as_str());
      acc = fold_str(acc, v.as_str());
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_field("levels");
    h.feed_seq_len(self.body.levels.0.len());
    for (k, v) in &self.body.levels.0 {
      h.feed_str(k.as_str());
      h.feed_str(v.as_str());
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    for (k, v) in &self.body.levels.0 {
      assert!(k.is_borrowed());
      assert!(v.is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LevelsBodyNum<'a> {
  #[serde(borrow)]
  pub levels: NumPairs<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AllLevelsNum<'a> {
  #[serde(borrow)]
  pub station: Str<'a>,
  #[serde(borrow)]
  pub body: LevelsBodyNum<'a>,
}

impl BenchOutput for AllLevelsNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = fold_str(0, self.station.as_str());
    for (k, v) in &self.body.levels.0 {
      acc = fold_str(acc, k.as_str());
      acc = fold_dec(acc, *v);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("station");
    h.feed_str(self.station.as_str());
    h.feed_field("body");
    h.feed_field("levels");
    h.feed_seq_len(self.body.levels.0.len());
    for (k, v) in &self.body.levels.0 {
      h.feed_str(k.as_str());
      h.feed_dec(*v);
    }
  }

  fn assert_expected_borrows(&self) {
    assert!(self.station.is_borrowed());
    for (k, _) in &self.body.levels.0 {
      assert!(k.is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LevelsFourFew<'a> {
  #[serde(rename = "BY100", borrow)]
  pub k0: Str<'a>,
  #[serde(rename = "LCZ325", borrow)]
  pub k1: Str<'a>,
  #[serde(rename = "DFRF550", borrow)]
  pub k2: Str<'a>,
  #[serde(rename = "TU775", borrow)]
  pub k3: Str<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct LevelsBodyFew<'a> {
  #[serde(borrow)]
  pub levels: LevelsFourFew<'a>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct AllLevelsFew<'a> {
  #[serde(borrow)]
  pub body: LevelsBodyFew<'a>,
}

impl BenchOutput for AllLevelsFew<'_> {
  fn fast_fold(&self) -> u64 {
    let acc = fold_str(0, self.body.levels.k0.as_str());
    let acc = fold_str(acc, self.body.levels.k1.as_str());
    let acc = fold_str(acc, self.body.levels.k2.as_str());
    fold_str(acc, self.body.levels.k3.as_str())
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("BY100");
    h.feed_str(self.body.levels.k0.as_str());
    h.feed_field("LCZ325");
    h.feed_str(self.body.levels.k1.as_str());
    h.feed_field("DFRF550");
    h.feed_str(self.body.levels.k2.as_str());
    h.feed_field("TU775");
    h.feed_str(self.body.levels.k3.as_str());
  }

  fn assert_expected_borrows(&self) {
    assert!(self.body.levels.k0.is_borrowed());
    assert!(self.body.levels.k1.is_borrowed());
    assert!(self.body.levels.k2.is_borrowed());
    assert!(self.body.levels.k3.is_borrowed());
  }
}

#[inline(always)]
fn read_levels_map<'a>(c: &mut Cursor<'a>) -> Result<Pairs<'a>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_object()?;
  while more {
    let k = text_to_str(c.key()?);
    let v = read_text(c)?;
    out.push((k, v));
    more = c.next_member()?;
  }
  Ok(Pairs(out))
}

#[inline(always)]
fn read_levels_map_num<'a>(c: &mut Cursor<'a>) -> Result<NumPairs<'a>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_object()?;
  while more {
    let k = text_to_str(c.key()?);
    let v = read_dec(c)?;
    out.push((k, v));
    more = c.next_member()?;
  }
  Ok(NumPairs(out))
}

pub fn read_all_levels<'a>(text: &'a str) -> Result<AllLevels<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut levels) = (None, None);
  let mut more = c.enter_object()?;
  if more && c.key_is(&W_STATION) {
    station = Some(read_text(&mut c)?);
    more = c.next_member()?;
  }
  if more && c.key_is(&W_BODY) {
    let mut bmore = c.enter_object()?;
    if bmore && c.key_is(&W_LEVELS) {
      levels = Some(read_levels_map(&mut c)?);
      bmore = c.next_member()?;
    }
    while bmore {
      let name = c.key()?;
      match N_LEVELS_BODY.index_of(&name) {
        Some(0) => levels = once(levels, read_levels_map(&mut c)?)?,
        _ => c.pass()?,
      }
      bmore = c.next_member()?;
    }
    more = c.next_member()?;
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => {
        let mut bmore = c.enter_object()?;
        while bmore {
          let bname = c.key()?;
          match N_LEVELS_BODY.index_of(&bname) {
            Some(0) => levels = once(levels, read_levels_map(&mut c)?)?,
            _ => c.pass()?,
          }
          bmore = c.next_member()?;
        }
      }
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(AllLevels {
    station: need(station)?,
    body: LevelsBody {
      levels: need(levels)?,
    },
  })
}

pub fn read_all_levels_num<'a>(text: &'a str) -> Result<AllLevelsNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  let (mut station, mut levels) = (None, None);
  let mut more = c.enter_object()?;
  if more && c.key_is(&W_STATION) {
    station = Some(read_text(&mut c)?);
    more = c.next_member()?;
  }
  if more && c.key_is(&W_BODY) {
    let mut bmore = c.enter_object()?;
    if bmore && c.key_is(&W_LEVELS) {
      levels = Some(read_levels_map_num(&mut c)?);
      bmore = c.next_member()?;
    }
    while bmore {
      let name = c.key()?;
      match N_LEVELS_BODY.index_of(&name) {
        Some(0) => levels = once(levels, read_levels_map_num(&mut c)?)?,
        _ => c.pass()?,
      }
      bmore = c.next_member()?;
    }
    more = c.next_member()?;
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => {
        let mut bmore = c.enter_object()?;
        while bmore {
          let bname = c.key()?;
          match N_LEVELS_BODY.index_of(&bname) {
            Some(0) => levels = once(levels, read_levels_map_num(&mut c)?)?,
            _ => c.pass()?,
          }
          bmore = c.next_member()?;
        }
      }
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  c.end()?;
  Ok(AllLevelsNum {
    station: need(station)?,
    body: LevelsBodyNum {
      levels: need(levels)?,
    },
  })
}

pub const LEVELS_FEW_MASK: u64 = 0b1111;

pub fn read_all_levels_few<'a>(
  text: &'a str,
  selected: u64,
) -> Result<AllLevelsFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LEVELS_BODY, |i| i == 0)?.is_none() {
    return Err(ReadError::Missing);
  }
  let (mut k0, mut k1, mut k2, mut k3) = (None, None, None, None);
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_LEVEL_WANT, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      match i {
        0 => k0 = Some(read_text(&mut c)?),
        1 => k1 = Some(read_text(&mut c)?),
        2 => k2 = Some(read_text(&mut c)?),
        3 => k3 = Some(read_text(&mut c)?),
        _ => c.pass()?,
      }
      missing &= !(1 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.finish()?;
  c.end()?;
  Ok(AllLevelsFew {
    body: LevelsBodyFew {
      levels: LevelsFourFew {
        k0: need(k0)?,
        k1: need(k1)?,
        k2: need(k2)?,
        k3: need(k3)?,
      },
    },
  })
}

pub const LEVELS_FEW100_MASK: u128 = (1 << 10) | (1 << 31) | (1 << 52) | (1 << 73);

pub fn read_all_levels_few100<'a>(
  text: &'a str,
  selected: u128,
) -> Result<AllLevelsFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LEVELS_BODY, |i| i == 0)?.is_none() {
    return Err(ReadError::Missing);
  }
  let (mut k0, mut k1, mut k2, mut k3) = (None, None, None, None);
  if c.enter_object()? {
    let mut missing = selected;
    loop {
      let Some(i) = c.find(&N_LEVEL_100, |i| (missing >> i) & 1 != 0)? else {
        break;
      };
      match i {
        10 => k0 = Some(read_text(&mut c)?),
        31 => k1 = Some(read_text(&mut c)?),
        52 => k2 = Some(read_text(&mut c)?),
        73 => k3 = Some(read_text(&mut c)?),
        _ => c.pass()?,
      }
      missing &= !(1u128 << i);
      if missing == 0 {
        c.leave()?;
        break;
      }
      if !c.next_member()? {
        break;
      }
    }
  }
  c.finish()?;
  c.end()?;
  Ok(AllLevelsFew {
    body: LevelsBodyFew {
      levels: LevelsFourFew {
        k0: need(k0)?,
        k1: need(k1)?,
        k2: need(k2)?,
        k3: need(k3)?,
      },
    },
  })
}

// ═══════════════════════════════════════════════════════════════════════════════════════════════
// 9. stations
// ═══════════════════════════════════════════════════════════════════════════════════════════════

const W_REGISTER: Word = Word::new("register").unwrap();
const W_NAME: Word = Word::new("name").unwrap();
const W_ELEVATION: Word = Word::new("elevationM").unwrap();
const W_SENSOR_COUNT: Word = Word::new("sensorCount").unwrap();
static N_REG_WRAP: Names<1> = Names::new(["register"]).unwrap();
static N_REG_ITEM: Names<3> = Names::new(["name", "elevationM", "sensorCount"]).unwrap();

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RegisterItem<'a> {
  #[serde(borrow)]
  pub name: Str<'a>,
  #[serde(rename = "elevationM")]
  pub elevation_m: u64,
  #[serde(rename = "sensorCount")]
  pub sensor_count: u64,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct RegisterWrap<'a> {
  #[serde(borrow)]
  pub register: Vec<RegisterItem<'a>>,
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct Stations<'a>(
  #[serde(borrow)] pub RegisterWrap<'a>,
  #[serde(borrow)] pub Vec<Now10<'a>>,
);

impl BenchOutput for Stations<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = 0u64;
    for r in &self.0.register {
      acc = fold_str(acc, r.name.as_str());
      acc = mix_u64(acc, r.elevation_m);
      acc = mix_u64(acc, r.sensor_count);
    }
    for now in &self.1 {
      acc = now.fold_into(acc);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("register");
    h.feed_seq_len(self.0.register.len());
    for r in &self.0.register {
      h.feed_field("name");
      h.feed_str(r.name.as_str());
      h.feed_field("elevationM");
      h.feed_u64(r.elevation_m);
      h.feed_field("sensorCount");
      h.feed_u64(r.sensor_count);
    }
    h.feed_seq_len(self.1.len());
    for now in &self.1 {
      now.hash_into(h);
    }
  }

  fn assert_expected_borrows(&self) {
    for r in &self.0.register {
      assert!(r.name.is_borrowed());
    }
    for now in &self.1 {
      now.check_borrows();
    }
  }
}

#[derive(Debug, PartialEq, Eq, Deserialize)]
pub struct StationsNum<'a>(#[serde(borrow)] pub RegisterWrap<'a>, pub Vec<Now10Num>);

impl BenchOutput for StationsNum<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = 0u64;
    for r in &self.0.register {
      acc = fold_str(acc, r.name.as_str());
      acc = mix_u64(acc, r.elevation_m);
      acc = mix_u64(acc, r.sensor_count);
    }
    for now in &self.1 {
      acc = now.fold_into(acc);
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_field("register");
    h.feed_seq_len(self.0.register.len());
    for r in &self.0.register {
      h.feed_field("name");
      h.feed_str(r.name.as_str());
      h.feed_field("elevationM");
      h.feed_u64(r.elevation_m);
      h.feed_field("sensorCount");
      h.feed_u64(r.sensor_count);
    }
    h.feed_seq_len(self.1.len());
    for now in &self.1 {
      now.hash_into(h);
    }
  }

  fn assert_expected_borrows(&self) {
    for r in &self.0.register {
      assert!(r.name.is_borrowed());
    }
  }
}

#[derive(Debug, PartialEq, Eq)]
pub struct StationsFew<'a>(pub Vec<NowFew<'a>>);

impl<'de: 'a, 'a> Deserialize<'de> for StationsFew<'a> {
  fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
    let (_ignored, nows): (IgnoredAny, Vec<NowFew<'de>>) = Deserialize::deserialize(deserializer)?;
    Ok(StationsFew(nows))
  }
}

impl BenchOutput for StationsFew<'_> {
  fn fast_fold(&self) -> u64 {
    let mut acc = mix_u64(0, self.0.len() as u64);
    for now in &self.0 {
      acc = fold_str(acc, now.dewfall.as_str());
      acc = fold_str(acc, now.mean_mm.as_str());
    }
    acc
  }

  fn check_hash(&self, h: &mut CheckHasher) {
    h.feed_seq_len(self.0.len());
    for now in &self.0 {
      h.feed_field("dewfall");
      h.feed_str(now.dewfall.as_str());
      h.feed_field("meanMm");
      h.feed_str(now.mean_mm.as_str());
    }
  }

  fn assert_expected_borrows(&self) {
    for now in &self.0 {
      assert!(now.dewfall.is_borrowed());
      assert!(now.mean_mm.is_borrowed());
    }
  }
}

#[inline(always)]
fn read_register_wrap<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<RegisterWrap<'a>, ReadError> {
  let mut register = None;
  let mut more = c.enter_object()?;
  if GUESS && more && c.key_is(&W_REGISTER) {
    register = Some(read_register_items::<GUESS>(c)?);
    more = c.next_member()?;
  }
  while more {
    let name = c.key()?;
    match N_REG_WRAP.index_of(&name) {
      Some(0) => register = once(register, read_register_items::<GUESS>(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(RegisterWrap {
    register: need(register)?,
  })
}

#[inline(always)]
fn read_register_items<'a, const GUESS: bool>(
  c: &mut Cursor<'a>,
) -> Result<Vec<RegisterItem<'a>>, ReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    let (mut name, mut elev, mut cnt) = (None, None, None);
    let mut m = c.enter_object()?;
    if GUESS {
      if m && c.key_is(&W_NAME) {
        name = Some(read_text(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_ELEVATION) {
        elev = Some(read_u64(c)?);
        m = c.next_member()?;
      }
      if m && c.key_is(&W_SENSOR_COUNT) {
        cnt = Some(read_u64(c)?);
        m = c.next_member()?;
      }
    }
    while m {
      let key = c.key()?;
      match N_REG_ITEM.index_of(&key) {
        Some(0) => name = once(name, read_text(c)?)?,
        Some(1) => elev = once(elev, read_u64(c)?)?,
        Some(2) => cnt = once(cnt, read_u64(c)?)?,
        _ => c.pass()?,
      }
      m = c.next_member()?;
    }
    out.push(RegisterItem {
      name: need(name)?,
      elevation_m: need(elev)?,
      sensor_count: need(cnt)?,
    });
    more = c.next_element()?;
  }
  Ok(out)
}

pub fn read_stations<'a, const GUESS: bool>(text: &'a str) -> Result<Stations<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_array()? {
    return Err(ReadError::Shape);
  }
  let reg = read_register_wrap::<GUESS>(&mut c)?;
  if !c.next_element()? {
    return Err(ReadError::Shape);
  }
  let mut nows = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    nows.push(read_now10::<GUESS>(&mut c)?);
    more = c.next_element()?;
  }
  if c.next_element()? {
    return Err(ReadError::Shape);
  }
  c.end()?;
  Ok(Stations(reg, nows))
}

pub fn read_stations_num<'a, const GUESS: bool>(
  text: &'a str,
) -> Result<StationsNum<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_array()? {
    return Err(ReadError::Shape);
  }
  let reg = read_register_wrap::<GUESS>(&mut c)?;
  if !c.next_element()? {
    return Err(ReadError::Shape);
  }
  let mut nows = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    nows.push(read_now10_num::<GUESS>(&mut c)?);
    more = c.next_element()?;
  }
  if c.next_element()? {
    return Err(ReadError::Shape);
  }
  c.end()?;
  Ok(StationsNum(reg, nows))
}

pub fn read_stations_few<'a>(text: &'a str, selected: u64) -> Result<StationsFew<'a>, ReadError> {
  let mut c = Cursor::new(text, Limits::new());
  if !c.enter_array()? {
    return Err(ReadError::Shape);
  }
  c.pass()?;
  if !c.next_element()? {
    return Err(ReadError::Shape);
  }
  let mut nows = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    nows.push(read_now_few_with(&mut c, &N_NOW10, selected, 0, 6)?);
    more = c.next_element()?;
  }
  c.finish()?;
  c.end()?;
  Ok(StationsFew(nows))
}
