//! Prototype (`proto::Cursor<'a, M>`) readers for every benchmark shape,
//! returning the exact same `crate::shapes::*` structs as `W`.

use std::fmt;

use jsonspan_bench::proto::{Cursor, Error, Mode, Names, Word};

use crate::common::{Decimal, NumPairs, Pairs, Str, proto_text_to_str};
use crate::shapes::{
  AllLevels, AllLevelsFew, AllLevelsNum, Answer, AnswerBody, AnswerBodyFew, AnswerFew, EventItem,
  EventItemFew, EventItemNum, Events, EventsFew, EventsNum, FortyBody, FortyBodyFew, FortyBodyNum,
  FortyFew, FortyFields, FortyFieldsNum, LayerItem, LayerItemFew, LayerItemNum, Layers, LayersBody,
  LayersBodyFew, LayersBodyNum, LayersFew, LayersNum, LevelsBody, LevelsBodyFew, LevelsBodyNum,
  LevelsFourFew, Now1, Now1Num, Now3, Now3Num, Now5, Now5Num, Now7, Now7Num, Now10, Now10Num,
  Now21, Now21Num, NowFew, Reading1, Reading1Body, Reading1BodyNum, Reading1Num, Reading3,
  Reading3Body, Reading3BodyNum, Reading3Num, Reading5, Reading5Body, Reading5BodyNum, Reading5Num,
  Reading7, Reading7Body, Reading7BodyNum, Reading7Num, Reading10, Reading10Body, Reading10BodyNum,
  Reading10Num, Reading21, Reading21Body, Reading21BodyNum, Reading21Num, ReadingBodyFew,
  ReadingFew, ReadingItemFew, ReadingList, ReadingListFew, ReadingListNum, RegisterItem,
  RegisterWrap, Request, RequestFew, RequestNum, RequestVars, RequestVarsNum, Stations,
  StationsFew, StationsNum, Update, UpdateFew, UpdateNum,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtoReadError {
  Json(Error),
  Missing,
  Duplicate,
  Shape,
}

impl From<Error> for ProtoReadError {
  #[inline]
  fn from(e: Error) -> Self {
    Self::Json(e)
  }
}

impl fmt::Display for ProtoReadError {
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
fn once<T>(slot: Option<T>, val: T) -> Result<Option<T>, ProtoReadError> {
  if slot.is_some() {
    Err(ProtoReadError::Duplicate)
  } else {
    Ok(Some(val))
  }
}
#[inline(always)]
fn need<T>(slot: Option<T>) -> Result<T, ProtoReadError> {
  slot.ok_or(ProtoReadError::Missing)
}
#[inline(always)]
fn read_text<'a, M: Mode>(c: &mut Cursor<'a, M>) -> Result<Str<'a>, ProtoReadError> {
  Ok(proto_text_to_str(c.text()?))
}
#[inline(always)]
fn read_dec<M: Mode>(c: &mut Cursor<'_, M>) -> Result<Decimal, ProtoReadError> {
  Ok(Decimal::from_proto_digits(c.quoted_digits::<u64>()?))
}
#[inline(always)]
fn read_u64<M: Mode>(c: &mut Cursor<'_, M>) -> Result<u64, ProtoReadError> {
  Ok(c.int::<u64>()?)
}
#[inline(always)]
fn read_str_pair<'a, M: Mode>(c: &mut Cursor<'a, M>) -> Result<[Str<'a>; 2], ProtoReadError> {
  if !c.enter_array()? {
    return Err(ProtoReadError::Shape);
  }
  let a = read_text(c)?;
  if !c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  let b = read_text(c)?;
  if c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  Ok([a, b])
}
#[inline(always)]
fn read_dec_pair<M: Mode>(c: &mut Cursor<'_, M>) -> Result<[Decimal; 2], ProtoReadError> {
  if !c.enter_array()? {
    return Err(ProtoReadError::Shape);
  }
  let a = read_dec(c)?;
  if !c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  let b = read_dec(c)?;
  if c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  Ok([a, b])
}

macro_rules! define_now_family_proto {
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
    #[inline(always)]
    pub fn $fn_now_str<$a, const GUESS: bool, M: Mode>(
      c: &mut Cursor<$a, M>,
    ) -> Result<$now_str<$a>, ProtoReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_now_family_proto!(@read_str $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match $names.index_of(&name) {
          $( Some($idx) => $field = once($field, define_now_family_proto!(@read_str $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok($now_str {
        $( $field: need($field)?, )+
      })
    }

    #[inline(always)]
    pub fn $fn_now_num<const GUESS: bool, M: Mode>(
      c: &mut Cursor<'_, M>,
    ) -> Result<$now_num, ProtoReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_now_family_proto!(@read_num $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match $names.index_of(&name) {
          $( Some($idx) => $field = once($field, define_now_family_proto!(@read_num $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok($now_num {
        $( $field: need($field)?, )+
      })
    }

    #[inline(always)]
    pub fn $fn_read_str<$a, const GUESS: bool, M: Mode>(
      mut c: Cursor<$a, M>,
    ) -> Result<$read_str<$a>, ProtoReadError> {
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
            now = Some($fn_now_str::<GUESS, _>(&mut c)?);
            bmore = c.next_member()?;
          }
          while bmore {
            let name = c.key()?;
            match N_SENSOR_NOW.index_of(&name) {
              Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
              Some(1) => now = once(now, $fn_now_str::<GUESS, _>(&mut c)?)?,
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
                Some(1) => now = once(now, $fn_now_str::<GUESS, _>(&mut c)?)?,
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

    #[inline(always)]
    pub fn $fn_read_num<$a, const GUESS: bool, M: Mode>(
      mut c: Cursor<$a, M>,
    ) -> Result<$read_num<$a>, ProtoReadError> {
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
            now = Some($fn_now_num::<GUESS, _>(&mut c)?);
            bmore = c.next_member()?;
          }
          while bmore {
            let name = c.key()?;
            match N_SENSOR_NOW.index_of(&name) {
              Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
              Some(1) => now = once(now, $fn_now_num::<GUESS, _>(&mut c)?)?,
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
                Some(1) => now = once(now, $fn_now_num::<GUESS, _>(&mut c)?)?,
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
}

macro_rules! define_forty_proto {
  ( lt: $a:lifetime, $( ($idx:literal, $field:ident, $json:literal, $word:ident, $kind:ident, #[$attr_str:meta], $ty_str:ty, $ty_num:ty) ),+ $(,)? ) => {
    $( const $word: Word = Word::new($json).unwrap(); )+
    static N_FORTY: Names<40> = Names::new([ $( $json ),+ ]).unwrap();

    #[inline(always)]
    fn read_forty_body<$a, const GUESS: bool, M: Mode>(
      c: &mut Cursor<$a, M>,
    ) -> Result<FortyBody<$a>, ProtoReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_forty_proto!(@read_str $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match N_FORTY.index_of(&name) {
          $( Some($idx) => $field = once($field, define_forty_proto!(@read_str $kind, c)?)?, )+
          _ => c.pass()?,
        }
        more = c.next_member()?;
      }
      Ok(FortyBody { $( $field: need($field)?, )+ })
    }

    #[inline(always)]
    fn read_forty_body_num<const GUESS: bool, M: Mode>(
      c: &mut Cursor<'_, M>,
    ) -> Result<FortyBodyNum, ProtoReadError> {
      $( let mut $field = None; )+
      let mut more = c.enter_object()?;
      if GUESS {
        $(
          if more && c.key_is(&$word) {
            $field = Some(define_forty_proto!(@read_num $kind, c)?);
            more = c.next_member()?;
          }
        )+
      }
      while more {
        let name = c.key()?;
        match N_FORTY.index_of(&name) {
          $( Some($idx) => $field = once($field, define_forty_proto!(@read_num $kind, c)?)?, )+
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
}

const W_STATION: Word = Word::new("station").unwrap();

const W_BODY: Word = Word::new("body").unwrap();

const W_SENSOR: Word = Word::new("sensor").unwrap();

const W_NOW: Word = Word::new("now").unwrap();

const W_WHEN: Word = Word::new("when").unwrap();

const W_KIND: Word = Word::new("kind").unwrap();

static N_STATION_BODY: Names<2> = Names::new(["station", "body"]).unwrap();

static N_KIND_BODY: Names<2> = Names::new(["kind", "body"]).unwrap();

static N_SENSOR_NOW: Names<2> = Names::new(["sensor", "now"]).unwrap();

const W_ACTION: Word = Word::new("action").unwrap();

static N_ANSWER_BODY: Names<2> = Names::new(["action", "sensor"]).unwrap();

#[inline(always)]
pub fn read_answer<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Answer<'a>, ProtoReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_answer_body::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_answer_body::<GUESS, _>(&mut c)?)?,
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
fn read_answer_body<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<AnswerBody<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_answer_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<AnswerFew<'a>, ProtoReadError> {
  if !c.enter_object()? {
    return Err(ProtoReadError::Missing);
  }
  if c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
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

#[inline(always)]
fn read_now_few_with<'a, const N: usize, M: Mode>(
  c: &mut Cursor<'a, M>,
  names: &Names<N>,
  selected: u64,
  dewfall_idx: usize,
  mean_idx: usize,
) -> Result<NowFew<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_reading_few_with<'a, const N: usize, M: Mode>(
  mut c: Cursor<'a, M>,
  names: &Names<N>,
  selected: u64,
  dewfall_idx: usize,
  mean_idx: usize,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_SENSOR_NOW, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
  }
  let now = read_now_few_with(&mut c, names, selected, dewfall_idx, mean_idx)?;
  c.finish()?;
  c.end()?;
  Ok(ReadingFew {
    body: ReadingBodyFew { now },
  })
}

#[inline(always)]
pub fn read_reading_few_now3<'a, M: Mode>(
  c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  read_reading_few_with(c, &N_NOW3, selected, 0, 1)
}

#[inline(always)]
pub fn read_reading_few_now5<'a, M: Mode>(
  c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  read_reading_few_with(c, &N_NOW5, selected, 0, 3)
}

#[inline(always)]
pub fn read_reading_few_now7<'a, M: Mode>(
  c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  read_reading_few_with(c, &N_NOW7, selected, 0, 5)
}

#[inline(always)]
pub fn read_reading_few_now10<'a, M: Mode>(
  c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  read_reading_few_with(c, &N_NOW10, selected, 0, 6)
}

#[inline(always)]
pub fn read_reading_few_now21<'a, M: Mode>(
  c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingFew<'a>, ProtoReadError> {
  read_reading_few_with(c, &N_NOW21, selected, 0, 6)
}

#[inline(always)]
pub fn read_reading_list_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<ReadingListFew<'a>, ProtoReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    if !c.enter_object()? || c.find(&N_SENSOR_NOW, |i| i == 1)?.is_none() {
      return Err(ProtoReadError::Missing);
    }
    let now = read_now_few_with(&mut c, &N_NOW10, selected, 0, 6)?;
    c.leave()?;
    out.push(ReadingItemFew { now });
    more = c.next_element()?;
  }
  c.end()?;
  Ok(ReadingListFew(out))
}

define_now_family_proto!(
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

define_now_family_proto!(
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

define_now_family_proto!(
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

define_now_family_proto!(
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

define_now_family_proto!(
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

define_now_family_proto!(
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

#[inline(always)]
pub fn read_reading_list<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<ReadingList<'a>, ProtoReadError> {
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
        now = Some(read_now10::<GUESS, _>(&mut c)?);
        omore = c.next_member()?;
      }
    }
    while omore {
      let name = c.key()?;
      match N_SENSOR_NOW.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
        Some(1) => now = once(now, read_now10::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_reading_list_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<ReadingListNum<'a>, ProtoReadError> {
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
        now = Some(read_now10_num::<GUESS, _>(&mut c)?);
        omore = c.next_member()?;
      }
    }
    while omore {
      let name = c.key()?;
      match N_SENSOR_NOW.index_of(&name) {
        Some(0) => sensor = once(sensor, read_text(&mut c)?)?,
        Some(1) => now = once(now, read_now10_num::<GUESS, _>(&mut c)?)?,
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

const W_K_LO: Word = Word::new("k").unwrap();

const W_K_HI: Word = Word::new("K").unwrap();

const W_N: Word = Word::new("n").unwrap();

const W_P_HI: Word = Word::new("P").unwrap();

const W_P_LO: Word = Word::new("p").unwrap();

const W_X: Word = Word::new("x").unwrap();

const W_Y: Word = Word::new("y").unwrap();

static N_UPDATE: Names<7> = Names::new(["k", "K", "n", "P", "p", "x", "y"]).unwrap();

#[inline(always)]
fn read_str_pairs<'a, M: Mode>(c: &mut Cursor<'a, M>) -> Result<Vec<[Str<'a>; 2]>, ProtoReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    out.push(read_str_pair(c)?);
    more = c.next_element()?;
  }
  Ok(out)
}

#[inline(always)]
fn read_dec_pairs<M: Mode>(c: &mut Cursor<'_, M>) -> Result<Vec<[Decimal; 2]>, ProtoReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    out.push(read_dec_pair(c)?);
    more = c.next_element()?;
  }
  Ok(out)
}

#[inline(always)]
pub fn read_update<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Update<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_update_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<UpdateNum<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_update_few<M: Mode>(
  mut c: Cursor<'_, M>,
  selected: u64,
) -> Result<UpdateFew, ProtoReadError> {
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

const W_LAYERS: Word = Word::new("layers").unwrap();

const W_CM: Word = Word::new("cm").unwrap();

const W_MM: Word = Word::new("mm").unwrap();

static N_LAYERS_BODY: Names<3> = Names::new(["sensor", "when", "layers"]).unwrap();

static N_LAYER_ITEM: Names<3> = Names::new(["cm", "mm", "n"]).unwrap();

#[inline(always)]
fn read_layers_matrix<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<Vec<Vec<LayerItem<'a>>>, ProtoReadError> {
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
fn read_layers_matrix_num<const GUESS: bool, M: Mode>(
  c: &mut Cursor<'_, M>,
) -> Result<Vec<Vec<LayerItemNum>>, ProtoReadError> {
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

#[inline(always)]
pub fn read_layers<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Layers<'a>, ProtoReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_layers_body::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_layers_body::<GUESS, _>(&mut c)?)?,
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
fn read_layers_body<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<LayersBody<'a>, ProtoReadError> {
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
      layers = Some(read_layers_matrix::<GUESS, _>(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_LAYERS_BODY.index_of(&name) {
      Some(0) => sensor = once(sensor, read_text(c)?)?,
      Some(1) => when = once(when, read_u64(c)?)?,
      Some(2) => layers = once(layers, read_layers_matrix::<GUESS, _>(c)?)?,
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

#[inline(always)]
pub fn read_layers_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<LayersNum<'a>, ProtoReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_layers_body_num::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_layers_body_num::<GUESS, _>(&mut c)?)?,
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
fn read_layers_body_num<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<LayersBodyNum<'a>, ProtoReadError> {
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
      layers = Some(read_layers_matrix_num::<GUESS, _>(c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_LAYERS_BODY.index_of(&name) {
      Some(0) => sensor = once(sensor, read_text(c)?)?,
      Some(1) => when = once(when, read_u64(c)?)?,
      Some(2) => layers = once(layers, read_layers_matrix_num::<GUESS, _>(c)?)?,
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

#[inline(always)]
pub fn read_layers_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<LayersFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LAYERS_BODY, |i| i == 2)?.is_none() {
    return Err(ProtoReadError::Missing);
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

define_forty_proto!(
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

#[inline(always)]
pub fn read_forty<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<FortyFields<'a>, ProtoReadError> {
  let (mut kind, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_KIND) {
      kind = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_forty_body::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_KIND_BODY.index_of(&name) {
      Some(0) => kind = once(kind, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_forty_body::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_forty_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<FortyFieldsNum<'a>, ProtoReadError> {
  let (mut kind, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_KIND) {
      kind = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_forty_body_num::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_KIND_BODY.index_of(&name) {
      Some(0) => kind = once(kind, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_forty_body_num::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_forty_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<FortyFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_KIND_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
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

const W_FROM: Word = Word::new("from").unwrap();

const W_SEAL: Word = Word::new("seal").unwrap();

const W_NUM: Word = Word::new("num").unwrap();

static N_EVENT: Names<7> =
  Names::new(["sensor", "from", "cm", "mm", "when", "seal", "num"]).unwrap();

#[inline(always)]
fn read_events_vec<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<Vec<EventItem<'a>>, ProtoReadError> {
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
fn read_events_vec_num<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<Vec<EventItemNum<'a>>, ProtoReadError> {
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

#[inline(always)]
pub fn read_events<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Events<'a>, ProtoReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_events_vec::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_events_vec::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_events_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<EventsNum<'a>, ProtoReadError> {
  let (mut station, mut body) = (None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_STATION) {
      station = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_BODY) {
      body = Some(read_events_vec_num::<GUESS, _>(&mut c)?);
      more = c.next_member()?;
    }
  }
  while more {
    let name = c.key()?;
    match N_STATION_BODY.index_of(&name) {
      Some(0) => station = once(station, read_text(&mut c)?)?,
      Some(1) => body = once(body, read_events_vec_num::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_events_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<EventsFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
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

const W_QUERY: Word = Word::new("query").unwrap();

const W_VARIABLES: Word = Word::new("variables").unwrap();

const W_OP_NAME: Word = Word::new("operationName").unwrap();

const W_ID: Word = Word::new("id").unwrap();

static N_REQUEST: Names<3> = Names::new(["query", "variables", "operationName"]).unwrap();

static N_VARS: Names<2> = Names::new(["id", "n"]).unwrap();

#[inline(always)]
fn read_vars<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<RequestVars<'a>, ProtoReadError> {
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
fn read_vars_num<const GUESS: bool, M: Mode>(
  c: &mut Cursor<'_, M>,
) -> Result<RequestVarsNum, ProtoReadError> {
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

#[inline(always)]
pub fn read_request<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Request<'a>, ProtoReadError> {
  let (mut query, mut variables, mut op) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_QUERY) {
      query = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_VARIABLES) {
      variables = Some(read_vars::<GUESS, _>(&mut c)?);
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
      Some(1) => variables = once(variables, read_vars::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_request_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<RequestNum<'a>, ProtoReadError> {
  let (mut query, mut variables, mut op) = (None, None, None);
  let mut more = c.enter_object()?;
  if GUESS {
    if more && c.key_is(&W_QUERY) {
      query = Some(read_text(&mut c)?);
      more = c.next_member()?;
    }
    if more && c.key_is(&W_VARIABLES) {
      variables = Some(read_vars_num::<GUESS, _>(&mut c)?);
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
      Some(1) => variables = once(variables, read_vars_num::<GUESS, _>(&mut c)?)?,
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

#[inline(always)]
pub fn read_request_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<RequestFew<'a>, ProtoReadError> {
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

#[inline(always)]
fn read_levels_map<'a, M: Mode>(c: &mut Cursor<'a, M>) -> Result<Pairs<'a>, ProtoReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_object()?;
  while more {
    let k = proto_text_to_str(c.key()?);
    let v = read_text(c)?;
    out.push((k, v));
    more = c.next_member()?;
  }
  Ok(Pairs(out))
}

#[inline(always)]
fn read_levels_map_num<'a, M: Mode>(c: &mut Cursor<'a, M>) -> Result<NumPairs<'a>, ProtoReadError> {
  let mut out = Vec::new();
  let mut more = c.enter_object()?;
  while more {
    let k = proto_text_to_str(c.key()?);
    let v = read_dec(c)?;
    out.push((k, v));
    more = c.next_member()?;
  }
  Ok(NumPairs(out))
}

#[inline(always)]
pub fn read_all_levels<'a, M: Mode>(mut c: Cursor<'a, M>) -> Result<AllLevels<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_all_levels_num<'a, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<AllLevelsNum<'a>, ProtoReadError> {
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

#[inline(always)]
pub fn read_all_levels_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<AllLevelsFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LEVELS_BODY, |i| i == 0)?.is_none() {
    return Err(ProtoReadError::Missing);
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

#[inline(always)]
pub fn read_all_levels_few100<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u128,
) -> Result<AllLevelsFew<'a>, ProtoReadError> {
  if !c.enter_object()? || c.find(&N_STATION_BODY, |i| i == 1)?.is_none() {
    return Err(ProtoReadError::Missing);
  }
  if !c.enter_object()? || c.find(&N_LEVELS_BODY, |i| i == 0)?.is_none() {
    return Err(ProtoReadError::Missing);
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

const W_REGISTER: Word = Word::new("register").unwrap();

const W_NAME: Word = Word::new("name").unwrap();

const W_ELEVATION: Word = Word::new("elevationM").unwrap();

const W_SENSOR_COUNT: Word = Word::new("sensorCount").unwrap();

static N_REG_WRAP: Names<1> = Names::new(["register"]).unwrap();

static N_REG_ITEM: Names<3> = Names::new(["name", "elevationM", "sensorCount"]).unwrap();

#[inline(always)]
fn read_register_wrap<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<RegisterWrap<'a>, ProtoReadError> {
  let mut register = None;
  let mut more = c.enter_object()?;
  if GUESS && more && c.key_is(&W_REGISTER) {
    register = Some(read_register_items::<GUESS, _>(c)?);
    more = c.next_member()?;
  }
  while more {
    let name = c.key()?;
    match N_REG_WRAP.index_of(&name) {
      Some(0) => register = once(register, read_register_items::<GUESS, _>(c)?)?,
      _ => c.pass()?,
    }
    more = c.next_member()?;
  }
  Ok(RegisterWrap {
    register: need(register)?,
  })
}

#[inline(always)]
fn read_register_items<'a, const GUESS: bool, M: Mode>(
  c: &mut Cursor<'a, M>,
) -> Result<Vec<RegisterItem<'a>>, ProtoReadError> {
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

#[inline(always)]
pub fn read_stations<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<Stations<'a>, ProtoReadError> {
  if !c.enter_array()? {
    return Err(ProtoReadError::Shape);
  }
  let reg = read_register_wrap::<GUESS, _>(&mut c)?;
  if !c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  let mut nows = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    nows.push(read_now10::<GUESS, _>(&mut c)?);
    more = c.next_element()?;
  }
  if c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  c.end()?;
  Ok(Stations(reg, nows))
}

#[inline(always)]
pub fn read_stations_num<'a, const GUESS: bool, M: Mode>(
  mut c: Cursor<'a, M>,
) -> Result<StationsNum<'a>, ProtoReadError> {
  if !c.enter_array()? {
    return Err(ProtoReadError::Shape);
  }
  let reg = read_register_wrap::<GUESS, _>(&mut c)?;
  if !c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  let mut nows = Vec::new();
  let mut more = c.enter_array()?;
  while more {
    nows.push(read_now10_num::<GUESS, _>(&mut c)?);
    more = c.next_element()?;
  }
  if c.next_element()? {
    return Err(ProtoReadError::Shape);
  }
  c.end()?;
  Ok(StationsNum(reg, nows))
}

#[inline(always)]
pub fn read_stations_few<'a, M: Mode>(
  mut c: Cursor<'a, M>,
  selected: u64,
) -> Result<StationsFew<'a>, ProtoReadError> {
  if !c.enter_array()? {
    return Err(ProtoReadError::Shape);
  }
  c.pass()?;
  if !c.next_element()? {
    return Err(ProtoReadError::Shape);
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
