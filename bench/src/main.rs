#![forbid(unsafe_code)]

mod common;
mod measured;
mod shapes;
mod tape;

use std::env;
use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::process;
use std::time::{Duration, Instant};

use common::{BenchOutput, CheckHasher};

const ALL_SHAPES: &[&str] = &[
  "answer",
  "reading",
  "update",
  "layers",
  "forty-fields",
  "events",
  "request",
  "all-levels",
  "stations",
  "reading-73",
  "reading-110",
  "reading-150",
  "reading-200",
  "reading-300-sp",
  "reading-500",
  "reading-1k",
  "reading-2.6k",
  "reading-21k",
  "reading-66k",
  "tape-vars-2k",
  "tape-list-100k",
];

fn main() {
  let args: Vec<String> = env::args().collect();
  let mut do_check = false;
  let mut once = false;
  let mut row = String::new();
  let mut shape = String::new();
  let mut who = String::new();
  let mut data_dir = String::new();
  let mut warmup_ms: u64 = 15;
  let mut measure_ms: u64 = 30;
  let mut seed: u64 = 1;

  let mut i = 1;
  while i < args.len() {
    match args[i].as_str() {
      "--check" => do_check = true,
      "--once" => once = true,
      "--row" => {
        i += 1;
        row = args[i].clone();
      }
      "--shape" => {
        i += 1;
        shape = args[i].clone();
      }
      "--who" => {
        i += 1;
        who = args[i].clone();
      }
      "--data" => {
        i += 1;
        data_dir = args[i].clone();
      }
      "--warmup-ms" => {
        i += 1;
        warmup_ms = args[i].parse().expect("invalid --warmup-ms");
      }
      "--measure-ms" => {
        i += 1;
        measure_ms = args[i].parse().expect("invalid --measure-ms");
      }
      "--seed" => {
        i += 1;
        seed = args[i].parse().expect("invalid --seed");
      }
      other => {
        eprintln!("unknown argument: {other}");
        process::exit(2);
      }
    }
    i += 1;
  }

  if data_dir.is_empty() {
    eprintln!("missing --data <dir>");
    process::exit(2);
  }

  if do_check {
    run_check(Path::new(&data_dir));
    return;
  }

  if row.is_empty() || shape.is_empty() || who.is_empty() {
    eprintln!("missing --row, --shape, or --who");
    process::exit(2);
  }

  run_bench(
    Path::new(&data_dir),
    &row,
    &shape,
    &who,
    once,
    warmup_ms,
    measure_ms,
    seed,
  );
}

// ── --check verification

fn check_three<T: BenchOutput + PartialEq + std::fmt::Debug>(
  label: &str,
  idx: usize,
  expected_hex: &str,
  js: T,
  js_table: Option<T>,
  sd: T,
  sn: T,
) {
  assert_eq!(js, sd, "{label}[{idx}]: jsonspan != serde_json");
  assert_eq!(js, sn, "{label}[{idx}]: jsonspan != sonic-rs");
  if let Some(ref jt) = js_table {
    assert_eq!(
      &js, jt,
      "{label}[{idx}]: jsonspan all-texts != all-by-table"
    );
  }
  js.assert_expected_borrows();
  sd.assert_expected_borrows();
  sn.assert_expected_borrows();
  if let Some(ref jt) = js_table {
    jt.assert_expected_borrows();
  }
  let fold_js = js.fast_fold();
  assert_eq!(
    fold_js,
    sd.fast_fold(),
    "{label}[{idx}]: fold mismatch serde"
  );
  assert_eq!(
    fold_js,
    sn.fast_fold(),
    "{label}[{idx}]: fold mismatch sonic"
  );
  if let Some(ref jt) = js_table {
    assert_eq!(
      fold_js,
      jt.fast_fold(),
      "{label}[{idx}]: fold mismatch table"
    );
  }
  let mut h = CheckHasher::new();
  js.check_hash(&mut h);
  let got = h.finish_hex();
  assert_eq!(
    got, expected_hex,
    "{label}[{idx}]: checksum mismatch against Python ({got} != {expected_hex})"
  );
}

fn run_check(data_dir: &Path) {
  let mut checked_msgs: usize = 0;

  for &shape in ALL_SHAPES {
    let jsonl = fs::read_to_string(data_dir.join(format!("{shape}.jsonl")))
      .unwrap_or_else(|e| panic!("failed reading {shape}.jsonl: {e}"));
    let chks = fs::read_to_string(data_dir.join(format!("{shape}.chk")))
      .unwrap_or_else(|e| panic!("failed reading {shape}.chk: {e}"));
    let lines: Vec<&str> = jsonl.lines().collect();
    let chk_lines: Vec<&str> = chks.lines().collect();
    assert_eq!(
      lines.len(),
      chk_lines.len(),
      "{shape}: line/chk count mismatch"
    );

    for (idx, (&msg, &chk_line)) in lines.iter().zip(chk_lines.iter()).enumerate() {
      let parts: Vec<&str> = chk_line.split('\t').collect();
      assert_eq!(parts.len(), 4, "{shape}[{idx}]: expected 4 chk columns");
      let (c_texts, c_nums, c_few, c_tape) = (parts[0], parts[1], parts[2], parts[3]);

      // pass & check on every shape
      let p_js = measured::measured_read_pass_jsonspan(msg).unwrap();
      let c_js = measured::measured_read_check_jsonspan(msg).unwrap();
      let c_sd = measured::measured_read_ignored_serde(msg).unwrap();
      let c_sn = measured::measured_read_ignored_sonic(msg).unwrap();
      assert_eq!(p_js, msg.len(), "{shape}[{idx}]: pass offset");
      assert_eq!(c_js, msg.len(), "{shape}[{idx}]: check len");
      assert_eq!(c_sd, msg.len(), "{shape}[{idx}]: serde ignored");
      assert_eq!(c_sn, msg.len(), "{shape}[{idx}]: sonic ignored");

      if c_texts != "-" {
        check_all_texts(shape, idx, msg, c_texts);
      }
      if c_nums != "-" {
        check_all_numbers(shape, idx, msg, c_nums);
      }
      if c_few != "-" {
        check_few(shape, idx, msg, c_few);
      }
      if c_tape != "-" {
        let t_js = measured::measured_read_tape_jsonspan(msg).unwrap();
        let t_sm = measured::measured_read_tape_smear(msg).unwrap();
        tape::assert_eq_tapes(&t_js, &t_sm);
        assert_eq!(t_js.fast_fold(), tape::fold_smear_tape(&t_sm));
        let mut h1 = CheckHasher::new();
        t_js.check_hash(&mut h1);
        let mut h2 = CheckHasher::new();
        tape::check_hash_smear_tape(&t_sm, &mut h2);
        assert_eq!(h1.finish_hex(), c_tape, "tape/{shape}[{idx}] jsonspan chk");
        assert_eq!(h2.finish_hex(), c_tape, "tape/{shape}[{idx}] smear chk");
      }
      checked_msgs += 1;
    }
  }

  // Verify duplicate-key rejection parity for tape (`{"a":1,"a":2}` -> second `"` at byte 7).
  let dup = r#"{"a":1,"a":2}"#;
  let dup_js = measured::measured_read_tape_jsonspan(dup).unwrap_err();
  let dup_sm = measured::measured_read_tape_smear(dup).unwrap_err();
  assert_eq!(dup_js, tape::TapeError::DuplicateKey(7));
  assert_eq!(
    dup_sm.kind(),
    graphql_proto::json::ReadErrorKind::DuplicateKey
  );
  assert_eq!(dup_sm.offset(), 7);

  // Empirical probes documenting what sonic-rs leaves unchecked under IgnoredAny.
  let deep = format!("{}{}", "[".repeat(200), "]".repeat(200));
  let probes: &[(&str, &str)] = &[
    ("invalid_u_hex", r#""\uZZZZ""#),
    ("lone_high_surrogate", r#""\uD800""#),
    ("lone_low_surrogate", r#""\uDC00""#),
    ("u_eats_quote", r#""\u12"34""#),
    ("depth_200", deep.as_str()),
  ];
  for &(name, sample) in probes {
    let r_js = measured::measured_read_check_jsonspan(sample).is_ok();
    let r_sd = measured::measured_read_ignored_serde(sample).is_ok();
    let r_sn = measured::measured_read_ignored_sonic(sample).is_ok();
    assert!(
      !r_js,
      "jsonspan Checked::new unexpectedly accepted probe {name}"
    );
    println!("probe:{name} jsonspan_accept={r_js} serde_json_accept={r_sd} sonic_rs_accept={r_sn}");
  }

  println!(
    "check: OK ({checked_msgs} messages across {} shapes)",
    ALL_SHAPES.len()
  );
}

fn check_all_texts(shape: &str, idx: usize, msg: &str, chk: &str) {
  match shape {
    "answer" => check_three(
      "all-texts/answer",
      idx,
      chk,
      measured::measured_read_all_texts_answer_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_answer_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_answer_serde(msg).unwrap(),
      measured::measured_read_all_texts_answer_sonic(msg).unwrap(),
    ),
    "reading-73" => check_three(
      "all-texts/reading-73",
      idx,
      chk,
      measured::measured_read_all_texts_reading1_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading1_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading1_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading1_sonic(msg).unwrap(),
    ),
    "reading-110" => check_three(
      "all-texts/reading-110",
      idx,
      chk,
      measured::measured_read_all_texts_reading3_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading3_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading3_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading3_sonic(msg).unwrap(),
    ),
    "reading-150" => check_three(
      "all-texts/reading-150",
      idx,
      chk,
      measured::measured_read_all_texts_reading5_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading5_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading5_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading5_sonic(msg).unwrap(),
    ),
    "reading-200" => check_three(
      "all-texts/reading-200",
      idx,
      chk,
      measured::measured_read_all_texts_reading7_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading7_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading7_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading7_sonic(msg).unwrap(),
    ),
    "reading" | "reading-300-sp" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_all_texts_reading10_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading10_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading10_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading10_sonic(msg).unwrap(),
    ),
    "reading-500" => check_three(
      "all-texts/reading-500",
      idx,
      chk,
      measured::measured_read_all_texts_reading21_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading21_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading21_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading21_sonic(msg).unwrap(),
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_all_texts_reading_list_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_reading_list_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_reading_list_serde(msg).unwrap(),
      measured::measured_read_all_texts_reading_list_sonic(msg).unwrap(),
    ),
    "update" => check_three(
      "all-texts/update",
      idx,
      chk,
      measured::measured_read_all_texts_update_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_update_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_update_serde(msg).unwrap(),
      measured::measured_read_all_texts_update_sonic(msg).unwrap(),
    ),
    "layers" => check_three(
      "all-texts/layers",
      idx,
      chk,
      measured::measured_read_all_texts_layers_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_layers_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_layers_serde(msg).unwrap(),
      measured::measured_read_all_texts_layers_sonic(msg).unwrap(),
    ),
    "forty-fields" => check_three(
      "all-texts/forty-fields",
      idx,
      chk,
      measured::measured_read_all_texts_forty_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_forty_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_forty_serde(msg).unwrap(),
      measured::measured_read_all_texts_forty_sonic(msg).unwrap(),
    ),
    "events" => check_three(
      "all-texts/events",
      idx,
      chk,
      measured::measured_read_all_texts_events_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_events_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_events_serde(msg).unwrap(),
      measured::measured_read_all_texts_events_sonic(msg).unwrap(),
    ),
    "request" => check_three(
      "all-texts/request",
      idx,
      chk,
      measured::measured_read_all_texts_request_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_request_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_request_serde(msg).unwrap(),
      measured::measured_read_all_texts_request_sonic(msg).unwrap(),
    ),
    "all-levels" => check_three(
      "all-texts/all-levels",
      idx,
      chk,
      measured::measured_read_all_texts_levels_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_texts_levels_serde(msg).unwrap(),
      measured::measured_read_all_texts_levels_sonic(msg).unwrap(),
    ),
    "stations" => check_three(
      "all-texts/stations",
      idx,
      chk,
      measured::measured_read_all_texts_stations_jsonspan(msg).unwrap(),
      Some(measured::measured_read_all_by_table_stations_jsonspan(msg).unwrap()),
      measured::measured_read_all_texts_stations_serde(msg).unwrap(),
      measured::measured_read_all_texts_stations_sonic(msg).unwrap(),
    ),
    other => panic!("unexpected shape in check_all_texts: {other}"),
  }
}

fn check_all_numbers(shape: &str, idx: usize, msg: &str, chk: &str) {
  match shape {
    "reading-73" => check_three(
      "all-numbers/reading-73",
      idx,
      chk,
      measured::measured_read_all_numbers_reading1_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading1_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading1_sonic(msg).unwrap(),
    ),
    "reading-110" => check_three(
      "all-numbers/reading-110",
      idx,
      chk,
      measured::measured_read_all_numbers_reading3_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading3_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading3_sonic(msg).unwrap(),
    ),
    "reading-150" => check_three(
      "all-numbers/reading-150",
      idx,
      chk,
      measured::measured_read_all_numbers_reading5_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading5_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading5_sonic(msg).unwrap(),
    ),
    "reading-200" => check_three(
      "all-numbers/reading-200",
      idx,
      chk,
      measured::measured_read_all_numbers_reading7_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading7_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading7_sonic(msg).unwrap(),
    ),
    "reading" | "reading-300-sp" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_all_numbers_reading10_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading10_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading10_sonic(msg).unwrap(),
    ),
    "reading-500" => check_three(
      "all-numbers/reading-500",
      idx,
      chk,
      measured::measured_read_all_numbers_reading21_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading21_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading21_sonic(msg).unwrap(),
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_all_numbers_reading_list_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_reading_list_serde(msg).unwrap(),
      measured::measured_read_all_numbers_reading_list_sonic(msg).unwrap(),
    ),
    "update" => check_three(
      "all-numbers/update",
      idx,
      chk,
      measured::measured_read_all_numbers_update_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_update_serde(msg).unwrap(),
      measured::measured_read_all_numbers_update_sonic(msg).unwrap(),
    ),
    "layers" => check_three(
      "all-numbers/layers",
      idx,
      chk,
      measured::measured_read_all_numbers_layers_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_layers_serde(msg).unwrap(),
      measured::measured_read_all_numbers_layers_sonic(msg).unwrap(),
    ),
    "forty-fields" => check_three(
      "all-numbers/forty-fields",
      idx,
      chk,
      measured::measured_read_all_numbers_forty_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_forty_serde(msg).unwrap(),
      measured::measured_read_all_numbers_forty_sonic(msg).unwrap(),
    ),
    "events" => check_three(
      "all-numbers/events",
      idx,
      chk,
      measured::measured_read_all_numbers_events_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_events_serde(msg).unwrap(),
      measured::measured_read_all_numbers_events_sonic(msg).unwrap(),
    ),
    "request" => check_three(
      "all-numbers/request",
      idx,
      chk,
      measured::measured_read_all_numbers_request_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_request_serde(msg).unwrap(),
      measured::measured_read_all_numbers_request_sonic(msg).unwrap(),
    ),
    "all-levels" => check_three(
      "all-numbers/all-levels",
      idx,
      chk,
      measured::measured_read_all_numbers_levels_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_levels_serde(msg).unwrap(),
      measured::measured_read_all_numbers_levels_sonic(msg).unwrap(),
    ),
    "stations" => check_three(
      "all-numbers/stations",
      idx,
      chk,
      measured::measured_read_all_numbers_stations_jsonspan(msg).unwrap(),
      None,
      measured::measured_read_all_numbers_stations_serde(msg).unwrap(),
      measured::measured_read_all_numbers_stations_sonic(msg).unwrap(),
    ),
    other => panic!("unexpected shape in check_all_numbers: {other}"),
  }
}

fn check_few(shape: &str, idx: usize, msg: &str, chk: &str) {
  match shape {
    "answer" => check_three(
      "few/answer",
      idx,
      chk,
      measured::measured_read_few_answer_jsonspan(msg, black_box(shapes::ANSWER_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_answer_serde(msg).unwrap(),
      measured::measured_read_few_answer_sonic(msg).unwrap(),
    ),
    "reading-110" => check_three(
      "few/reading-110",
      idx,
      chk,
      measured::measured_read_few_reading3_jsonspan(msg, black_box(shapes::NOW3_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_reading3_serde(msg).unwrap(),
      measured::measured_read_few_reading3_sonic(msg).unwrap(),
    ),
    "reading-150" => check_three(
      "few/reading-150",
      idx,
      chk,
      measured::measured_read_few_reading5_jsonspan(msg, black_box(shapes::NOW5_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_reading5_serde(msg).unwrap(),
      measured::measured_read_few_reading5_sonic(msg).unwrap(),
    ),
    "reading-200" => check_three(
      "few/reading-200",
      idx,
      chk,
      measured::measured_read_few_reading7_jsonspan(msg, black_box(shapes::NOW7_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_reading7_serde(msg).unwrap(),
      measured::measured_read_few_reading7_sonic(msg).unwrap(),
    ),
    "reading" | "reading-300-sp" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_few_reading10_jsonspan(msg, black_box(shapes::NOW10_FEW_MASK))
        .unwrap(),
      None,
      measured::measured_read_few_reading10_serde(msg).unwrap(),
      measured::measured_read_few_reading10_sonic(msg).unwrap(),
    ),
    "reading-500" => check_three(
      "few/reading-500",
      idx,
      chk,
      measured::measured_read_few_reading21_jsonspan(msg, black_box(shapes::NOW10_FEW_MASK))
        .unwrap(),
      None,
      measured::measured_read_few_reading21_serde(msg).unwrap(),
      measured::measured_read_few_reading21_sonic(msg).unwrap(),
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_three(
      shape,
      idx,
      chk,
      measured::measured_read_few_reading_list_jsonspan(msg, black_box(shapes::NOW10_FEW_MASK))
        .unwrap(),
      None,
      measured::measured_read_few_reading_list_serde(msg).unwrap(),
      measured::measured_read_few_reading_list_sonic(msg).unwrap(),
    ),
    "update" => check_three(
      "few/update",
      idx,
      chk,
      measured::measured_read_few_update_jsonspan(msg, black_box(shapes::UPDATE_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_update_serde(msg).unwrap(),
      measured::measured_read_few_update_sonic(msg).unwrap(),
    ),
    "layers" => check_three(
      "few/layers",
      idx,
      chk,
      measured::measured_read_few_layers_jsonspan(msg, black_box(shapes::LAYERS_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_layers_serde(msg).unwrap(),
      measured::measured_read_few_layers_sonic(msg).unwrap(),
    ),
    "forty-fields" => check_three(
      "few/forty-fields",
      idx,
      chk,
      measured::measured_read_few_forty_jsonspan(msg, black_box(shapes::FORTY_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_forty_serde(msg).unwrap(),
      measured::measured_read_few_forty_sonic(msg).unwrap(),
    ),
    "events" => check_three(
      "few/events",
      idx,
      chk,
      measured::measured_read_few_events_jsonspan(msg, black_box(shapes::EVENTS_FEW_MASK)).unwrap(),
      None,
      measured::measured_read_few_events_serde(msg).unwrap(),
      measured::measured_read_few_events_sonic(msg).unwrap(),
    ),
    "request" => check_three(
      "few/request",
      idx,
      chk,
      measured::measured_read_few_request_jsonspan(msg, black_box(shapes::REQUEST_FEW_MASK))
        .unwrap(),
      None,
      measured::measured_read_few_request_serde(msg).unwrap(),
      measured::measured_read_few_request_sonic(msg).unwrap(),
    ),
    "all-levels" => check_three(
      "few/all-levels",
      idx,
      chk,
      measured::measured_read_few_levels_jsonspan(msg, black_box(shapes::LEVELS_FEW_MASK)).unwrap(),
      Some(
        measured::measured_read_few100_levels_jsonspan(msg, black_box(shapes::LEVELS_FEW100_MASK))
          .unwrap(),
      ),
      measured::measured_read_few_levels_serde(msg).unwrap(),
      measured::measured_read_few_levels_sonic(msg).unwrap(),
    ),
    "stations" => check_three(
      "few/stations",
      idx,
      chk,
      measured::measured_read_few_stations_jsonspan(msg, black_box(shapes::NOW10_FEW_MASK))
        .unwrap(),
      None,
      measured::measured_read_few_stations_serde(msg).unwrap(),
      measured::measured_read_few_stations_sonic(msg).unwrap(),
    ),
    other => panic!("unexpected shape in check_few: {other}"),
  }
}

// ── Benchmark driver

fn xorshift64(state: &mut u64) -> u64 {
  let mut x = *state;
  x ^= x << 13;
  x ^= x >> 7;
  x ^= x << 17;
  *state = x;
  x
}

fn make_permutations(n: usize, seed: u64) -> Vec<Vec<usize>> {
  let mut rng = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
  if rng == 0 {
    rng = 1;
  }
  let mut perms = Vec::with_capacity(16);
  for _ in 0..16 {
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
      let j = (xorshift64(&mut rng) as usize) % (i + 1);
      order.swap(i, j);
    }
    perms.push(order);
  }
  perms
}

fn drive<F: FnMut(&str) -> u64>(
  msgs: &[&str],
  once: bool,
  warmup_ms: u64,
  measure_ms: u64,
  seed: u64,
  mut f: F,
) {
  let n = msgs.len();
  let pass_bytes: u64 = msgs.iter().map(|m| m.len() as u64).sum();

  if once {
    let mut sum = 0u64;
    for &msg in msgs {
      sum = sum.wrapping_add(f(msg));
    }
    println!("bytes={pass_bytes} msgs={n} sum={sum}");
    return;
  }

  let perms = make_permutations(n, seed);
  let mut pass_idx = 0usize;
  let mut sum = 0u64;

  // Warmup: run complete passes for at least `warmup_ms`.
  let warm_goal = Duration::from_millis(warmup_ms);
  let warm_start = Instant::now();
  while warm_start.elapsed() < warm_goal {
    let order = &perms[pass_idx & 15];
    let shift = (pass_idx.wrapping_mul(131)) % n;
    for k in 0..n {
      let pos = if k + shift < n {
        k + shift
      } else {
        k + shift - n
      };
      sum = sum.wrapping_add(f(msgs[order[pos]]));
    }
    pass_idx += 1;
  }

  // Timed run: run complete passes for at least `measure_ms`.
  let goal = Duration::from_millis(measure_ms);
  let mut total_msgs = 0u64;
  let mut total_bytes = 0u64;
  let start = Instant::now();
  loop {
    let order = &perms[pass_idx & 15];
    let shift = (pass_idx.wrapping_mul(131)) % n;
    for k in 0..n {
      let pos = if k + shift < n {
        k + shift
      } else {
        k + shift - n
      };
      sum = sum.wrapping_add(f(msgs[order[pos]]));
    }
    pass_idx += 1;
    total_msgs += n as u64;
    total_bytes += pass_bytes;
    if start.elapsed() >= goal {
      break;
    }
  }
  let elapsed_ns = start.elapsed().as_nanos() as u64;
  let ns_per_msg = elapsed_ns as f64 / total_msgs as f64;
  let bytes_per_msg = total_bytes as f64 / total_msgs as f64;
  println!(
    "ns_per_msg={ns_per_msg:.4} bytes_per_msg={bytes_per_msg:.2} total_msgs={total_msgs} total_bytes={total_bytes} elapsed_ns={elapsed_ns} sum={sum}"
  );
}

macro_rules! run_out {
  ($msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $call:expr) => {
    drive($msgs, $once, $w, $m, $s, |msg| {
      let val = ($call)(black_box(msg)).expect("parse failed");
      val.fast_fold()
    })
  };
}

macro_rules! run_few_out {
  ($msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $call:expr, $mask:expr) => {
    drive($msgs, $once, $w, $m, $s, |msg| {
      let val = ($call)(black_box(msg), black_box($mask)).expect("parse failed");
      val.fast_fold()
    })
  };
}

#[allow(clippy::too_many_arguments)]
fn run_bench(
  data_dir: &Path,
  row: &str,
  shape: &str,
  who: &str,
  once: bool,
  warmup_ms: u64,
  measure_ms: u64,
  seed: u64,
) {
  let jsonl = fs::read_to_string(data_dir.join(format!("{shape}.jsonl")))
    .unwrap_or_else(|e| panic!("failed reading {shape}.jsonl: {e}"));
  let msgs: Vec<&str> = jsonl.lines().collect();
  assert!(!msgs.is_empty(), "empty shape file: {shape}");

  match (row, shape, who) {
    // pass & check
    ("pass", _, "jsonspan") => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
      measured::measured_read_pass_jsonspan(black_box(msg)).expect("pass failed") as u64
    }),
    ("check", _, "jsonspan") => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
      measured::measured_read_check_jsonspan(black_box(msg)).expect("check failed") as u64
    }),
    ("pass" | "check", _, "serde_json") => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
      measured::measured_read_ignored_serde(black_box(msg)).expect("serde ignored failed") as u64
    }),
    ("pass" | "check", _, "sonic-rs") => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
      measured::measured_read_ignored_sonic(black_box(msg)).expect("sonic ignored failed") as u64
    }),

    // tape
    ("tape", "request" | "tape-vars-2k" | "tape-list-100k", "jsonspan") => {
      drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        let t = measured::measured_read_tape_jsonspan(black_box(msg)).expect("tape failed");
        t.fast_fold()
      })
    }
    ("tape", "request" | "tape-vars-2k" | "tape-list-100k", "smear") => {
      drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        let t = measured::measured_read_tape_smear(black_box(msg)).expect("smear tape failed");
        tape::fold_smear_tape(&t)
      })
    }

    // all-texts
    ("all-texts", "answer", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_answer_jsonspan
    ),
    ("all-by-table", "answer", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_answer_jsonspan
    ),
    ("all-texts" | "all-by-table", "answer", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_answer_serde
    ),
    ("all-texts" | "all-by-table", "answer", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_answer_sonic
    ),

    ("all-texts", "reading-73", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading1_jsonspan
    ),
    ("all-by-table", "reading-73", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading1_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading-73", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading1_serde
    ),
    ("all-texts" | "all-by-table", "reading-73", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading1_sonic
    ),

    ("all-texts", "reading-110", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading3_jsonspan
    ),
    ("all-by-table", "reading-110", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading3_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading-110", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading3_serde
    ),
    ("all-texts" | "all-by-table", "reading-110", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading3_sonic
    ),

    ("all-texts", "reading-150", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading5_jsonspan
    ),
    ("all-by-table", "reading-150", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading5_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading-150", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading5_serde
    ),
    ("all-texts" | "all-by-table", "reading-150", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading5_sonic
    ),

    ("all-texts", "reading-200", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading7_jsonspan
    ),
    ("all-by-table", "reading-200", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading7_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading-200", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading7_serde
    ),
    ("all-texts" | "all-by-table", "reading-200", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading7_sonic
    ),

    ("all-texts", "reading" | "reading-300-sp", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading10_jsonspan
    ),
    ("all-by-table", "reading" | "reading-300-sp", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading10_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading" | "reading-300-sp", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading10_serde
    ),
    ("all-texts" | "all-by-table", "reading" | "reading-300-sp", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading10_sonic
    ),

    ("all-texts", "reading-500", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading21_jsonspan
    ),
    ("all-by-table", "reading-500", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_reading21_jsonspan
    ),
    ("all-texts" | "all-by-table", "reading-500", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading21_serde
    ),
    ("all-texts" | "all-by-table", "reading-500", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading21_sonic
    ),

    ("all-texts", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "jsonspan") => {
      run_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_all_texts_reading_list_jsonspan
      )
    }
    ("all-by-table", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "jsonspan") => {
      run_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_all_by_table_reading_list_jsonspan
      )
    }
    (
      "all-texts" | "all-by-table",
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k",
      "serde_json",
    ) => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading_list_serde
    ),
    (
      "all-texts" | "all-by-table",
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k",
      "sonic-rs",
    ) => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_reading_list_sonic
    ),

    ("all-texts", "update", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_update_jsonspan
    ),
    ("all-by-table", "update", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_update_jsonspan
    ),
    ("all-texts" | "all-by-table", "update", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_update_serde
    ),
    ("all-texts" | "all-by-table", "update", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_update_sonic
    ),

    ("all-texts", "layers", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_layers_jsonspan
    ),
    ("all-by-table", "layers", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_layers_jsonspan
    ),
    ("all-texts" | "all-by-table", "layers", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_layers_serde
    ),
    ("all-texts" | "all-by-table", "layers", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_layers_sonic
    ),

    ("all-texts", "forty-fields", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_forty_jsonspan
    ),
    ("all-by-table", "forty-fields", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_forty_jsonspan
    ),
    ("all-texts" | "all-by-table", "forty-fields", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_forty_serde
    ),
    ("all-texts" | "all-by-table", "forty-fields", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_forty_sonic
    ),

    ("all-texts", "events", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_events_jsonspan
    ),
    ("all-by-table", "events", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_events_jsonspan
    ),
    ("all-texts" | "all-by-table", "events", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_events_serde
    ),
    ("all-texts" | "all-by-table", "events", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_events_sonic
    ),

    ("all-texts", "request", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_request_jsonspan
    ),
    ("all-by-table", "request", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_request_jsonspan
    ),
    ("all-texts" | "all-by-table", "request", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_request_serde
    ),
    ("all-texts" | "all-by-table", "request", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_request_sonic
    ),

    ("all-texts", "all-levels", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_levels_jsonspan
    ),
    ("all-texts", "all-levels", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_levels_serde
    ),
    ("all-texts", "all-levels", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_levels_sonic
    ),

    ("all-texts", "stations", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_stations_jsonspan
    ),
    ("all-by-table", "stations", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_by_table_stations_jsonspan
    ),
    ("all-texts" | "all-by-table", "stations", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_stations_serde
    ),
    ("all-texts" | "all-by-table", "stations", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_texts_stations_sonic
    ),

    // all-numbers
    ("all-numbers", "reading-73", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading1_jsonspan
    ),
    ("all-numbers", "reading-73", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading1_serde
    ),
    ("all-numbers", "reading-73", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading1_sonic
    ),

    ("all-numbers", "reading-110", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading3_jsonspan
    ),
    ("all-numbers", "reading-110", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading3_serde
    ),
    ("all-numbers", "reading-110", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading3_sonic
    ),

    ("all-numbers", "reading-150", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading5_jsonspan
    ),
    ("all-numbers", "reading-150", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading5_serde
    ),
    ("all-numbers", "reading-150", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading5_sonic
    ),

    ("all-numbers", "reading-200", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading7_jsonspan
    ),
    ("all-numbers", "reading-200", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading7_serde
    ),
    ("all-numbers", "reading-200", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading7_sonic
    ),

    ("all-numbers", "reading" | "reading-300-sp", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading10_jsonspan
    ),
    ("all-numbers", "reading" | "reading-300-sp", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading10_serde
    ),
    ("all-numbers", "reading" | "reading-300-sp", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading10_sonic
    ),

    ("all-numbers", "reading-500", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading21_jsonspan
    ),
    ("all-numbers", "reading-500", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading21_serde
    ),
    ("all-numbers", "reading-500", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading21_sonic
    ),

    ("all-numbers", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "jsonspan") => {
      run_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_all_numbers_reading_list_jsonspan
      )
    }
    (
      "all-numbers",
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k",
      "serde_json",
    ) => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_reading_list_serde
    ),
    ("all-numbers", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "sonic-rs") => {
      run_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_all_numbers_reading_list_sonic
      )
    }

    ("all-numbers", "update", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_update_jsonspan
    ),
    ("all-numbers", "update", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_update_serde
    ),
    ("all-numbers", "update", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_update_sonic
    ),

    ("all-numbers", "layers", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_layers_jsonspan
    ),
    ("all-numbers", "layers", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_layers_serde
    ),
    ("all-numbers", "layers", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_layers_sonic
    ),

    ("all-numbers", "forty-fields", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_forty_jsonspan
    ),
    ("all-numbers", "forty-fields", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_forty_serde
    ),
    ("all-numbers", "forty-fields", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_forty_sonic
    ),

    ("all-numbers", "events", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_events_jsonspan
    ),
    ("all-numbers", "events", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_events_serde
    ),
    ("all-numbers", "events", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_events_sonic
    ),

    ("all-numbers", "request", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_request_jsonspan
    ),
    ("all-numbers", "request", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_request_serde
    ),
    ("all-numbers", "request", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_request_sonic
    ),

    ("all-numbers", "all-levels", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_levels_jsonspan
    ),
    ("all-numbers", "all-levels", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_levels_serde
    ),
    ("all-numbers", "all-levels", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_levels_sonic
    ),

    ("all-numbers", "stations", "jsonspan") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_stations_jsonspan
    ),
    ("all-numbers", "stations", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_stations_serde
    ),
    ("all-numbers", "stations", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_all_numbers_stations_sonic
    ),

    // few & few-100
    ("few", "answer", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_answer_jsonspan,
      shapes::ANSWER_FEW_MASK
    ),
    ("few", "answer", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_answer_serde
    ),
    ("few", "answer", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_answer_sonic
    ),

    ("few", "reading-110", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading3_jsonspan,
      shapes::NOW3_FEW_MASK
    ),
    ("few", "reading-110", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading3_serde
    ),
    ("few", "reading-110", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading3_sonic
    ),

    ("few", "reading-150", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading5_jsonspan,
      shapes::NOW5_FEW_MASK
    ),
    ("few", "reading-150", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading5_serde
    ),
    ("few", "reading-150", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading5_sonic
    ),

    ("few", "reading-200", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading7_jsonspan,
      shapes::NOW7_FEW_MASK
    ),
    ("few", "reading-200", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading7_serde
    ),
    ("few", "reading-200", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading7_sonic
    ),

    ("few", "reading" | "reading-300-sp", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading10_jsonspan,
      shapes::NOW10_FEW_MASK
    ),
    ("few", "reading" | "reading-300-sp", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading10_serde
    ),
    ("few", "reading" | "reading-300-sp", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading10_sonic
    ),

    ("few", "reading-500", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading21_jsonspan,
      shapes::NOW10_FEW_MASK
    ),
    ("few", "reading-500", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading21_serde
    ),
    ("few", "reading-500", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading21_sonic
    ),

    ("few", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "jsonspan") => {
      run_few_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_few_reading_list_jsonspan,
        shapes::NOW10_FEW_MASK
      )
    }
    ("few", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "serde_json") => {
      run_out!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        measured::measured_read_few_reading_list_serde
      )
    }
    ("few", "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_reading_list_sonic
    ),

    ("few", "update", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_update_jsonspan,
      shapes::UPDATE_FEW_MASK
    ),
    ("few", "update", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_update_serde
    ),
    ("few", "update", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_update_sonic
    ),

    ("few", "layers", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_layers_jsonspan,
      shapes::LAYERS_FEW_MASK
    ),
    ("few", "layers", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_layers_serde
    ),
    ("few", "layers", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_layers_sonic
    ),

    ("few", "forty-fields", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_forty_jsonspan,
      shapes::FORTY_FEW_MASK
    ),
    ("few", "forty-fields", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_forty_serde
    ),
    ("few", "forty-fields", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_forty_sonic
    ),

    ("few", "events", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_events_jsonspan,
      shapes::EVENTS_FEW_MASK
    ),
    ("few", "events", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_events_serde
    ),
    ("few", "events", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_events_sonic
    ),

    ("few", "request", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_request_jsonspan,
      shapes::REQUEST_FEW_MASK
    ),
    ("few", "request", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_request_serde
    ),
    ("few", "request", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_request_sonic
    ),

    ("few", "all-levels", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_levels_jsonspan,
      shapes::LEVELS_FEW_MASK
    ),
    ("few-100", "all-levels", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few100_levels_jsonspan,
      shapes::LEVELS_FEW100_MASK
    ),
    ("few" | "few-100", "all-levels", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_levels_serde
    ),
    ("few" | "few-100", "all-levels", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_levels_sonic
    ),

    ("few", "stations", "jsonspan") => run_few_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_stations_jsonspan,
      shapes::NOW10_FEW_MASK
    ),
    ("few", "stations", "serde_json") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_stations_serde
    ),
    ("few", "stations", "sonic-rs") => run_out!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      measured::measured_read_few_stations_sonic
    ),

    _ => {
      eprintln!("unsupported combination: row={row} shape={shape} who={who}");
      process::exit(2);
    }
  }
}
