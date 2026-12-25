#![forbid(unsafe_code)]

mod common;
mod hostile;
mod measured;
mod measured_proto;
mod proto_shapes;
mod shapes;
mod tape;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::process;
use std::time::{Duration, Instant};

use common::{BenchOutput, CheckHasher};
use jsonspan_bench::proto::IndexBuf;
use memspan::{Tier, TierKind};
use serde::Deserialize;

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

#[derive(Deserialize)]
struct HostileEntry {
  way: String,
}

fn parse_tier(name: &str) -> Option<Tier> {
  match name {
    "" | "current" => None,
    "baseline" => Some(Tier::baseline()),
    "sse2" => Some(Tier::current().at_most(TierKind::Sse2)),
    "avx2" => Some(Tier::current().at_most(TierKind::Avx2)),
    "neon" => Some(Tier::current().at_most(TierKind::Neon)),
    "scalar" => Some(Tier::scalar()),
    other => {
      eprintln!("unknown --tier: {other}");
      process::exit(2);
    }
  }
}

fn preallocate_index(msgs: &[&str]) -> IndexBuf {
  let max_len = msgs.iter().map(|m| m.len()).max().unwrap_or(0);
  let mut idx = IndexBuf::new();
  if max_len > 0 {
    let dummy = vec![b' '; max_len];
    idx.fill(&dummy, Tier::scalar());
  }
  idx
}

fn main() {
  let args: Vec<String> = env::args().collect();
  let mut do_check = false;
  let mut print_tier = false;
  let mut once = false;
  let mut row = String::new();
  let mut shape = String::new();
  let mut who = String::new();
  let mut data_dir = String::new();
  let mut hostile_dir = String::new();
  let mut tier_arg = String::new();
  let mut warmup_ms: u64 = 15;
  let mut measure_ms: u64 = 30;
  let mut seed: u64 = 1;

  let mut i = 1;
  while i < args.len() {
    match args[i].as_str() {
      "--check" => do_check = true,
      "--print-tier" => print_tier = true,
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
      "--hostile" => {
        i += 1;
        hostile_dir = args[i].clone();
      }
      "--tier" => {
        i += 1;
        tier_arg = args[i].clone();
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

  let tier_override = parse_tier(&tier_arg);

  if print_tier {
    let eff = tier_override.unwrap_or_else(Tier::current);
    println!(
      "current={:?} baseline={:?} effective={:?}",
      Tier::current().kind(),
      Tier::baseline().kind(),
      eff.kind()
    );
    return;
  }

  if data_dir.is_empty() {
    eprintln!("missing --data <dir>");
    process::exit(2);
  }

  if do_check {
    let hdir = if hostile_dir.is_empty() {
      None
    } else {
      Some(Path::new(hostile_dir.as_str()))
    };
    run_check(Path::new(&data_dir), hdir, tier_override);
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
    tier_override,
    once,
    warmup_ms,
    measure_ms,
    seed,
  );
}

// ── --check verification

fn check_same<T: BenchOutput + PartialEq + std::fmt::Debug>(
  label: &str,
  idx: usize,
  who: &str,
  expected: &T,
  got: T,
) {
  assert_eq!(expected, &got, "{label}[{idx}]: W != {who}");
  got.assert_expected_borrows();
  assert_eq!(
    expected.fast_fold(),
    got.fast_fold(),
    "{label}[{idx}]: fold mismatch W vs {who}"
  );
}

fn check_three<T: BenchOutput + PartialEq + std::fmt::Debug>(
  label: &str,
  idx: usize,
  expected_hex: &str,
  js: &T,
  js_table: Option<T>,
  sd: T,
  sn: T,
) {
  assert_eq!(js, &sd, "{label}[{idx}]: jsonspan != serde_json");
  assert_eq!(js, &sn, "{label}[{idx}]: jsonspan != sonic-rs");
  if let Some(ref jt) = js_table {
    assert_eq!(js, jt, "{label}[{idx}]: jsonspan all-texts != all-by-table");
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

macro_rules! check_proto_guess_mod {
  ($label:expr, $idx:expr, $msg:expr, $expected:expr, $ibuf:expr, $tier:expr, $m:path) => {{
    use $m as m;
    check_same(
      $label,
      $idx,
      "d",
      $expected,
      m::measured_read_guess_d($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-known",
      $expected,
      m::measured_read_guess_d_known($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-tier",
      $expected,
      m::measured_read_guess_d_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p",
      $expected,
      m::measured_read_guess_p($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p-tier",
      $expected,
      m::measured_read_guess_p_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-place",
      $expected,
      m::measured_read_guess_s_place($msg, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-quotes",
      $expected,
      m::measured_read_guess_s_quotes($msg, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/d",
      $expected,
      m::measured_read_table_d($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/d-known",
      $expected,
      m::measured_read_table_d_known($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/d-tier",
      $expected,
      m::measured_read_table_d_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/p",
      $expected,
      m::measured_read_table_p($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/p-tier",
      $expected,
      m::measured_read_table_p_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/s-place",
      $expected,
      m::measured_read_table_s_place($msg, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "table/s-quotes",
      $expected,
      m::measured_read_table_s_quotes($msg, $ibuf, $tier).unwrap(),
    );
  }};
}

macro_rules! check_proto_plain_mod {
  ($label:expr, $idx:expr, $msg:expr, $expected:expr, $ibuf:expr, $tier:expr, $m:path) => {{
    use $m as m;
    check_same(
      $label,
      $idx,
      "d",
      $expected,
      m::measured_read_d($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-known",
      $expected,
      m::measured_read_d_known($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-tier",
      $expected,
      m::measured_read_d_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p",
      $expected,
      m::measured_read_p($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p-tier",
      $expected,
      m::measured_read_p_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-place",
      $expected,
      m::measured_read_s_place($msg, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-quotes",
      $expected,
      m::measured_read_s_quotes($msg, $ibuf, $tier).unwrap(),
    );
  }};
}

macro_rules! check_proto_num_mod {
  ($label:expr, $idx:expr, $msg:expr, $expected:expr, $ibuf:expr, $tier:expr, $m:path) => {{
    use $m as m;
    check_same(
      $label,
      $idx,
      "d",
      $expected,
      m::measured_read_num_d($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-known",
      $expected,
      m::measured_read_num_d_known($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-tier",
      $expected,
      m::measured_read_num_d_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p",
      $expected,
      m::measured_read_num_p($msg).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p-tier",
      $expected,
      m::measured_read_num_p_tier($msg, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-place",
      $expected,
      m::measured_read_num_s_place($msg, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-quotes",
      $expected,
      m::measured_read_num_s_quotes($msg, $ibuf, $tier).unwrap(),
    );
  }};
}

macro_rules! check_proto_few_mod {
  ($label:expr, $idx:expr, $msg:expr, $expected:expr, $mask:expr, $ibuf:expr, $tier:expr, $m:path) => {{
    use $m as m;
    let mask = black_box($mask);
    check_same(
      $label,
      $idx,
      "d",
      $expected,
      m::measured_read_few_d($msg, mask).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-known",
      $expected,
      m::measured_read_few_d_known($msg, mask).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "d-tier",
      $expected,
      m::measured_read_few_d_tier($msg, mask, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p",
      $expected,
      m::measured_read_few_p($msg, mask).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "p-tier",
      $expected,
      m::measured_read_few_p_tier($msg, mask, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-place",
      $expected,
      m::measured_read_few_s_place($msg, mask, $ibuf, $tier).unwrap(),
    );
    check_same(
      $label,
      $idx,
      "s-quotes",
      $expected,
      m::measured_read_few_s_quotes($msg, mask, $ibuf, $tier).unwrap(),
    );
  }};
}

fn check_tape_variants(
  shape: &str,
  idx: usize,
  msg: &str,
  c_tape: &str,
  ibuf: &mut IndexBuf,
  tier: Tier,
) {
  let t_js = measured::measured_read_tape_jsonspan(msg).unwrap();
  let t_sm = measured::measured_read_tape_smear(msg).unwrap();
  tape::assert_eq_tapes(&t_js, &t_sm);
  let want_fold = tape::fold_smear_tape(&t_sm);
  assert_eq!(t_js.fast_fold(), want_fold);
  let mut h1 = CheckHasher::new();
  t_js.check_hash(&mut h1);
  let mut h2 = CheckHasher::new();
  tape::check_hash_smear_tape(&t_sm, &mut h2);
  assert_eq!(h1.finish_hex(), c_tape, "tape/{shape}[{idx}] jsonspan chk");
  assert_eq!(h2.finish_hex(), c_tape, "tape/{shape}[{idx}] smear chk");

  let variants: [(&str, tape::Tape); 7] = [
    ("d", measured_proto::measured_read_tape_d(msg).unwrap()),
    (
      "d-known",
      measured_proto::measured_read_tape_d_known(msg).unwrap(),
    ),
    (
      "d-tier",
      measured_proto::measured_read_tape_d_tier(msg, tier).unwrap(),
    ),
    ("p", measured_proto::measured_read_tape_p(msg).unwrap()),
    (
      "p-tier",
      measured_proto::measured_read_tape_p_tier(msg, tier).unwrap(),
    ),
    (
      "s-place",
      measured_proto::measured_read_tape_s_place(msg, ibuf, tier).unwrap(),
    ),
    (
      "s-quotes",
      measured_proto::measured_read_tape_s_quotes(msg, ibuf, tier).unwrap(),
    ),
  ];
  for (who, t) in variants {
    tape::assert_eq_tapes(&t, &t_sm);
    assert_eq!(t.fast_fold(), want_fold, "tape/{shape}[{idx}] {who} fold");
  }
}

fn run_check(data_dir: &Path, hostile_dir: Option<&Path>, tier_override: Option<Tier>) {
  let tier = tier_override.unwrap_or_else(Tier::current);
  let mut ibuf = IndexBuf::new();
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

      // Rule 0 index parity
      let r0_cur = measured_proto::measured_read_rule0_s_index(msg, &mut ibuf, tier);
      let r0_known = measured_proto::measured_read_rule0_s_index_known(msg, &mut ibuf);
      assert_eq!(r0_cur, r0_known, "{shape}[{idx}]: rule0 mismatch");

      // pass & check on every shape
      let p_js = measured::measured_read_pass_jsonspan(msg).unwrap();
      let c_js = measured::measured_read_check_jsonspan(msg).unwrap();
      let c_sd = measured::measured_read_ignored_serde(msg).unwrap();
      let c_sn = measured::measured_read_ignored_sonic(msg).unwrap();
      assert_eq!(p_js, msg.len(), "{shape}[{idx}]: pass offset");
      assert_eq!(c_js, msg.len(), "{shape}[{idx}]: check len");
      assert_eq!(c_sd, msg.len(), "{shape}[{idx}]: serde ignored");
      assert_eq!(c_sn, msg.len(), "{shape}[{idx}]: sonic ignored");
      assert_eq!(
        measured_proto::measured_read_pass_d(msg).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/d"
      );
      assert_eq!(
        measured_proto::measured_read_pass_d_known(msg).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/d-known"
      );
      assert_eq!(
        measured_proto::measured_read_pass_d_tier(msg, tier).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/d-tier"
      );
      assert_eq!(
        measured_proto::measured_read_pass_p(msg).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/p"
      );
      assert_eq!(
        measured_proto::measured_read_pass_p_tier(msg, tier).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/p-tier"
      );
      assert_eq!(
        measured_proto::measured_read_pass_s_place(msg, &mut ibuf, tier).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/s-place"
      );
      assert_eq!(
        measured_proto::measured_read_pass_s_quotes(msg, &mut ibuf, tier).unwrap(),
        msg.len(),
        "{shape}[{idx}]: pass/s-quotes"
      );

      if c_texts != "-" {
        check_all_texts(shape, idx, msg, c_texts, &mut ibuf, tier);
      }
      if c_nums != "-" {
        check_all_numbers(shape, idx, msg, c_nums, &mut ibuf, tier);
      }
      if c_few != "-" {
        check_few(shape, idx, msg, c_few, &mut ibuf, tier);
      }
      if c_tape != "-" {
        check_tape_variants(shape, idx, msg, c_tape, &mut ibuf, tier);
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
  assert_eq!(
    measured_proto::measured_read_tape_d(dup).unwrap_err(),
    tape::ProtoTapeError::DuplicateKey(7)
  );
  assert_eq!(
    measured_proto::measured_read_tape_p(dup).unwrap_err(),
    tape::ProtoTapeError::DuplicateKey(7)
  );
  assert_eq!(
    measured_proto::measured_read_tape_s_place(dup, &mut ibuf, tier).unwrap_err(),
    tape::ProtoTapeError::DuplicateKey(7)
  );
  assert_eq!(
    measured_proto::measured_read_tape_s_quotes(dup, &mut ibuf, tier).unwrap_err(),
    tape::ProtoTapeError::DuplicateKey(7)
  );

  // Verify all Part 2 hostile fixtures if provided.
  let mut checked_hostile: usize = 0;
  if let Some(hdir) = hostile_dir {
    let manifest_raw = fs::read_to_string(hdir.join("manifest.json"))
      .unwrap_or_else(|e| panic!("failed reading hostile manifest.json: {e}"));
    let manifest: BTreeMap<String, HostileEntry> =
      serde_json::from_str(&manifest_raw).expect("invalid hostile manifest.json");
    for (name, entry) in &manifest {
      let jsonl = fs::read_to_string(hdir.join(format!("{name}.jsonl")))
        .unwrap_or_else(|e| panic!("failed reading hostile {name}.jsonl: {e}"));
      for (idx, msg) in jsonl.lines().enumerate() {
        check_hostile_msg(name, &entry.way, idx, msg, &mut ibuf, tier);
        checked_hostile += 1;
      }
    }
  }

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
    "check: OK ({checked_msgs} shape msgs across {} shapes, {checked_hostile} hostile msgs, tier={:?})",
    ALL_SHAPES.len(),
    tier.kind()
  );
}

macro_rules! verify_hostile_way {
  ($name:expr, $idx:expr, $msg:expr, $ibuf:expr, $tier:expr, $fw:ident, $fd:ident, $fdk:ident, $fdt:ident, $fp:ident, $fpt:ident, $fsp:ident, $fsq:ident) => {{
    let w_res = measured_proto::$fw($msg)
      .unwrap_or_else(|e| panic!("hostile {}[{}] W failed: {e:?}", $name, $idx));
    assert_eq!(
      w_res,
      measured_proto::$fd($msg).unwrap(),
      "hostile {}[{}] d",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fdk($msg).unwrap(),
      "hostile {}[{}] d-known",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fdt($msg, $tier).unwrap(),
      "hostile {}[{}] d-tier",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fp($msg).unwrap(),
      "hostile {}[{}] p",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fpt($msg, $tier).unwrap(),
      "hostile {}[{}] p-tier",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fsp($msg, $ibuf, $tier).unwrap(),
      "hostile {}[{}] s-place",
      $name,
      $idx
    );
    assert_eq!(
      w_res,
      measured_proto::$fsq($msg, $ibuf, $tier).unwrap(),
      "hostile {}[{}] s-quotes",
      $name,
      $idx
    );
  }};
}

fn check_hostile_msg(
  name: &str,
  way: &str,
  idx: usize,
  msg: &str,
  ibuf: &mut IndexBuf,
  tier: Tier,
) {
  match way {
    "all-read" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_all_read_w,
      measured_read_hostile_all_read_d,
      measured_read_hostile_all_read_d_known,
      measured_read_hostile_all_read_d_tier,
      measured_read_hostile_all_read_p,
      measured_read_hostile_all_read_p_tier,
      measured_read_hostile_all_read_s_place,
      measured_read_hostile_all_read_s_quotes
    ),
    "pass-once" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_pass_once_w,
      measured_read_hostile_pass_once_d,
      measured_read_hostile_pass_once_d_known,
      measured_read_hostile_pass_once_d_tier,
      measured_read_hostile_pass_once_p,
      measured_read_hostile_pass_once_p_tier,
      measured_read_hostile_pass_once_s_place,
      measured_read_hostile_pass_once_s_quotes
    ),
    "find-nothing" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_find_nothing_w,
      measured_read_hostile_find_nothing_d,
      measured_read_hostile_find_nothing_d_known,
      measured_read_hostile_find_nothing_d_tier,
      measured_read_hostile_find_nothing_p,
      measured_read_hostile_find_nothing_p_tier,
      measured_read_hostile_find_nothing_s_place,
      measured_read_hostile_find_nothing_s_quotes
    ),
    "list-pass" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_list_pass_w,
      measured_read_hostile_list_pass_d,
      measured_read_hostile_list_pass_d_known,
      measured_read_hostile_list_pass_d_tier,
      measured_read_hostile_list_pass_p,
      measured_read_hostile_list_pass_p_tier,
      measured_read_hostile_list_pass_s_place,
      measured_read_hostile_list_pass_s_quotes
    ),
    "list-one-field" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_list_one_field_w,
      measured_read_hostile_list_one_field_d,
      measured_read_hostile_list_one_field_d_known,
      measured_read_hostile_list_one_field_d_tier,
      measured_read_hostile_list_one_field_p,
      measured_read_hostile_list_one_field_p_tier,
      measured_read_hostile_list_one_field_s_place,
      measured_read_hostile_list_one_field_s_quotes
    ),
    "list-early" => verify_hostile_way!(
      name,
      idx,
      msg,
      ibuf,
      tier,
      measured_read_hostile_list_early_w,
      measured_read_hostile_list_early_d,
      measured_read_hostile_list_early_d_known,
      measured_read_hostile_list_early_d_tier,
      measured_read_hostile_list_early_p,
      measured_read_hostile_list_early_p_tier,
      measured_read_hostile_list_early_s_place,
      measured_read_hostile_list_early_s_quotes
    ),
    other => panic!("unknown hostile way {other} for {name}"),
  }
}

fn check_all_texts(shape: &str, idx: usize, msg: &str, chk: &str, ibuf: &mut IndexBuf, tier: Tier) {
  macro_rules! check_gt {
    ($lbl:expr, $js:ident, $jt:ident, $sd:ident, $sn:ident, $pm:path) => {{
      let js = measured::$js(msg).unwrap();
      check_three(
        $lbl,
        idx,
        chk,
        &js,
        Some(measured::$jt(msg).unwrap()),
        measured::$sd(msg).unwrap(),
        measured::$sn(msg).unwrap(),
      );
      check_proto_guess_mod!($lbl, idx, msg, &js, ibuf, tier, $pm);
    }};
  }
  match shape {
    "answer" => check_gt!(
      "all-texts/answer",
      measured_read_all_texts_answer_jsonspan,
      measured_read_all_by_table_answer_jsonspan,
      measured_read_all_texts_answer_serde,
      measured_read_all_texts_answer_sonic,
      measured_proto::p_answer
    ),
    "reading-73" => check_gt!(
      "all-texts/reading-73",
      measured_read_all_texts_reading1_jsonspan,
      measured_read_all_by_table_reading1_jsonspan,
      measured_read_all_texts_reading1_serde,
      measured_read_all_texts_reading1_sonic,
      measured_proto::p_reading1
    ),
    "reading-110" => check_gt!(
      "all-texts/reading-110",
      measured_read_all_texts_reading3_jsonspan,
      measured_read_all_by_table_reading3_jsonspan,
      measured_read_all_texts_reading3_serde,
      measured_read_all_texts_reading3_sonic,
      measured_proto::p_reading3
    ),
    "reading-150" => check_gt!(
      "all-texts/reading-150",
      measured_read_all_texts_reading5_jsonspan,
      measured_read_all_by_table_reading5_jsonspan,
      measured_read_all_texts_reading5_serde,
      measured_read_all_texts_reading5_sonic,
      measured_proto::p_reading5
    ),
    "reading-200" => check_gt!(
      "all-texts/reading-200",
      measured_read_all_texts_reading7_jsonspan,
      measured_read_all_by_table_reading7_jsonspan,
      measured_read_all_texts_reading7_serde,
      measured_read_all_texts_reading7_sonic,
      measured_proto::p_reading7
    ),
    "reading" | "reading-300-sp" => check_gt!(
      shape,
      measured_read_all_texts_reading10_jsonspan,
      measured_read_all_by_table_reading10_jsonspan,
      measured_read_all_texts_reading10_serde,
      measured_read_all_texts_reading10_sonic,
      measured_proto::p_reading10
    ),
    "reading-500" => check_gt!(
      "all-texts/reading-500",
      measured_read_all_texts_reading21_jsonspan,
      measured_read_all_by_table_reading21_jsonspan,
      measured_read_all_texts_reading21_serde,
      measured_read_all_texts_reading21_sonic,
      measured_proto::p_reading21
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_gt!(
      shape,
      measured_read_all_texts_reading_list_jsonspan,
      measured_read_all_by_table_reading_list_jsonspan,
      measured_read_all_texts_reading_list_serde,
      measured_read_all_texts_reading_list_sonic,
      measured_proto::p_reading_list
    ),
    "update" => check_gt!(
      "all-texts/update",
      measured_read_all_texts_update_jsonspan,
      measured_read_all_by_table_update_jsonspan,
      measured_read_all_texts_update_serde,
      measured_read_all_texts_update_sonic,
      measured_proto::p_update
    ),
    "layers" => check_gt!(
      "all-texts/layers",
      measured_read_all_texts_layers_jsonspan,
      measured_read_all_by_table_layers_jsonspan,
      measured_read_all_texts_layers_serde,
      measured_read_all_texts_layers_sonic,
      measured_proto::p_layers
    ),
    "forty-fields" => check_gt!(
      "all-texts/forty-fields",
      measured_read_all_texts_forty_jsonspan,
      measured_read_all_by_table_forty_jsonspan,
      measured_read_all_texts_forty_serde,
      measured_read_all_texts_forty_sonic,
      measured_proto::p_forty
    ),
    "events" => check_gt!(
      "all-texts/events",
      measured_read_all_texts_events_jsonspan,
      measured_read_all_by_table_events_jsonspan,
      measured_read_all_texts_events_serde,
      measured_read_all_texts_events_sonic,
      measured_proto::p_events
    ),
    "request" => check_gt!(
      "all-texts/request",
      measured_read_all_texts_request_jsonspan,
      measured_read_all_by_table_request_jsonspan,
      measured_read_all_texts_request_serde,
      measured_read_all_texts_request_sonic,
      measured_proto::p_request
    ),
    "all-levels" => {
      let js = measured::measured_read_all_texts_levels_jsonspan(msg).unwrap();
      check_three(
        "all-texts/all-levels",
        idx,
        chk,
        &js,
        None,
        measured::measured_read_all_texts_levels_serde(msg).unwrap(),
        measured::measured_read_all_texts_levels_sonic(msg).unwrap(),
      );
      check_proto_plain_mod!(
        "all-texts/all-levels",
        idx,
        msg,
        &js,
        ibuf,
        tier,
        measured_proto::p_levels
      );
    }
    "stations" => check_gt!(
      "all-texts/stations",
      measured_read_all_texts_stations_jsonspan,
      measured_read_all_by_table_stations_jsonspan,
      measured_read_all_texts_stations_serde,
      measured_read_all_texts_stations_sonic,
      measured_proto::p_stations
    ),
    other => panic!("unexpected shape in check_all_texts: {other}"),
  }
}

fn check_all_numbers(
  shape: &str,
  idx: usize,
  msg: &str,
  chk: &str,
  ibuf: &mut IndexBuf,
  tier: Tier,
) {
  macro_rules! check_num {
    ($lbl:expr, $js:ident, $sd:ident, $sn:ident, $pm:path) => {{
      let js = measured::$js(msg).unwrap();
      check_three(
        $lbl,
        idx,
        chk,
        &js,
        None,
        measured::$sd(msg).unwrap(),
        measured::$sn(msg).unwrap(),
      );
      check_proto_num_mod!($lbl, idx, msg, &js, ibuf, tier, $pm);
    }};
  }
  match shape {
    "reading-73" => check_num!(
      "all-numbers/reading-73",
      measured_read_all_numbers_reading1_jsonspan,
      measured_read_all_numbers_reading1_serde,
      measured_read_all_numbers_reading1_sonic,
      measured_proto::p_reading1_num
    ),
    "reading-110" => check_num!(
      "all-numbers/reading-110",
      measured_read_all_numbers_reading3_jsonspan,
      measured_read_all_numbers_reading3_serde,
      measured_read_all_numbers_reading3_sonic,
      measured_proto::p_reading3_num
    ),
    "reading-150" => check_num!(
      "all-numbers/reading-150",
      measured_read_all_numbers_reading5_jsonspan,
      measured_read_all_numbers_reading5_serde,
      measured_read_all_numbers_reading5_sonic,
      measured_proto::p_reading5_num
    ),
    "reading-200" => check_num!(
      "all-numbers/reading-200",
      measured_read_all_numbers_reading7_jsonspan,
      measured_read_all_numbers_reading7_serde,
      measured_read_all_numbers_reading7_sonic,
      measured_proto::p_reading7_num
    ),
    "reading" | "reading-300-sp" => check_num!(
      shape,
      measured_read_all_numbers_reading10_jsonspan,
      measured_read_all_numbers_reading10_serde,
      measured_read_all_numbers_reading10_sonic,
      measured_proto::p_reading10_num
    ),
    "reading-500" => check_num!(
      "all-numbers/reading-500",
      measured_read_all_numbers_reading21_jsonspan,
      measured_read_all_numbers_reading21_serde,
      measured_read_all_numbers_reading21_sonic,
      measured_proto::p_reading21_num
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_num!(
      shape,
      measured_read_all_numbers_reading_list_jsonspan,
      measured_read_all_numbers_reading_list_serde,
      measured_read_all_numbers_reading_list_sonic,
      measured_proto::p_reading_list_num
    ),
    "update" => check_num!(
      "all-numbers/update",
      measured_read_all_numbers_update_jsonspan,
      measured_read_all_numbers_update_serde,
      measured_read_all_numbers_update_sonic,
      measured_proto::p_update_num
    ),
    "layers" => check_num!(
      "all-numbers/layers",
      measured_read_all_numbers_layers_jsonspan,
      measured_read_all_numbers_layers_serde,
      measured_read_all_numbers_layers_sonic,
      measured_proto::p_layers_num
    ),
    "forty-fields" => check_num!(
      "all-numbers/forty-fields",
      measured_read_all_numbers_forty_jsonspan,
      measured_read_all_numbers_forty_serde,
      measured_read_all_numbers_forty_sonic,
      measured_proto::p_forty_num
    ),
    "events" => check_num!(
      "all-numbers/events",
      measured_read_all_numbers_events_jsonspan,
      measured_read_all_numbers_events_serde,
      measured_read_all_numbers_events_sonic,
      measured_proto::p_events_num
    ),
    "request" => check_num!(
      "all-numbers/request",
      measured_read_all_numbers_request_jsonspan,
      measured_read_all_numbers_request_serde,
      measured_read_all_numbers_request_sonic,
      measured_proto::p_request_num
    ),
    "all-levels" => {
      let js = measured::measured_read_all_numbers_levels_jsonspan(msg).unwrap();
      check_three(
        "all-numbers/all-levels",
        idx,
        chk,
        &js,
        None,
        measured::measured_read_all_numbers_levels_serde(msg).unwrap(),
        measured::measured_read_all_numbers_levels_sonic(msg).unwrap(),
      );
      check_proto_plain_mod!(
        "all-numbers/all-levels",
        idx,
        msg,
        &js,
        ibuf,
        tier,
        measured_proto::p_levels_num
      );
    }
    "stations" => check_num!(
      "all-numbers/stations",
      measured_read_all_numbers_stations_jsonspan,
      measured_read_all_numbers_stations_serde,
      measured_read_all_numbers_stations_sonic,
      measured_proto::p_stations_num
    ),
    other => panic!("unexpected shape in check_all_numbers: {other}"),
  }
}

fn check_few(shape: &str, idx: usize, msg: &str, chk: &str, ibuf: &mut IndexBuf, tier: Tier) {
  macro_rules! check_f {
    ($lbl:expr, $js:ident, $sd:ident, $sn:ident, $mask:expr, $pm:path) => {{
      let js = measured::$js(msg, black_box($mask)).unwrap();
      check_three(
        $lbl,
        idx,
        chk,
        &js,
        None,
        measured::$sd(msg).unwrap(),
        measured::$sn(msg).unwrap(),
      );
      check_proto_few_mod!($lbl, idx, msg, &js, $mask, ibuf, tier, $pm);
    }};
  }
  match shape {
    "answer" => check_f!(
      "few/answer",
      measured_read_few_answer_jsonspan,
      measured_read_few_answer_serde,
      measured_read_few_answer_sonic,
      shapes::ANSWER_FEW_MASK,
      measured_proto::p_answer_few
    ),
    "reading-110" => check_f!(
      "few/reading-110",
      measured_read_few_reading3_jsonspan,
      measured_read_few_reading3_serde,
      measured_read_few_reading3_sonic,
      shapes::NOW3_FEW_MASK,
      measured_proto::p_reading3_few
    ),
    "reading-150" => check_f!(
      "few/reading-150",
      measured_read_few_reading5_jsonspan,
      measured_read_few_reading5_serde,
      measured_read_few_reading5_sonic,
      shapes::NOW5_FEW_MASK,
      measured_proto::p_reading5_few
    ),
    "reading-200" => check_f!(
      "few/reading-200",
      measured_read_few_reading7_jsonspan,
      measured_read_few_reading7_serde,
      measured_read_few_reading7_sonic,
      shapes::NOW7_FEW_MASK,
      measured_proto::p_reading7_few
    ),
    "reading" | "reading-300-sp" => check_f!(
      shape,
      measured_read_few_reading10_jsonspan,
      measured_read_few_reading10_serde,
      measured_read_few_reading10_sonic,
      shapes::NOW10_FEW_MASK,
      measured_proto::p_reading10_few
    ),
    "reading-500" => check_f!(
      "few/reading-500",
      measured_read_few_reading21_jsonspan,
      measured_read_few_reading21_serde,
      measured_read_few_reading21_sonic,
      shapes::NOW10_FEW_MASK,
      measured_proto::p_reading21_few
    ),
    "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => check_f!(
      shape,
      measured_read_few_reading_list_jsonspan,
      measured_read_few_reading_list_serde,
      measured_read_few_reading_list_sonic,
      shapes::NOW10_FEW_MASK,
      measured_proto::p_reading_list_few
    ),
    "update" => check_f!(
      "few/update",
      measured_read_few_update_jsonspan,
      measured_read_few_update_serde,
      measured_read_few_update_sonic,
      shapes::UPDATE_FEW_MASK,
      measured_proto::p_update_few
    ),
    "layers" => check_f!(
      "few/layers",
      measured_read_few_layers_jsonspan,
      measured_read_few_layers_serde,
      measured_read_few_layers_sonic,
      shapes::LAYERS_FEW_MASK,
      measured_proto::p_layers_few
    ),
    "forty-fields" => check_f!(
      "few/forty-fields",
      measured_read_few_forty_jsonspan,
      measured_read_few_forty_serde,
      measured_read_few_forty_sonic,
      shapes::FORTY_FEW_MASK,
      measured_proto::p_forty_few
    ),
    "events" => check_f!(
      "few/events",
      measured_read_few_events_jsonspan,
      measured_read_few_events_serde,
      measured_read_few_events_sonic,
      shapes::EVENTS_FEW_MASK,
      measured_proto::p_events_few
    ),
    "request" => check_f!(
      "few/request",
      measured_read_few_request_jsonspan,
      measured_read_few_request_serde,
      measured_read_few_request_sonic,
      shapes::REQUEST_FEW_MASK,
      measured_proto::p_request_few
    ),
    "all-levels" => {
      let js = measured::measured_read_few_levels_jsonspan(msg, black_box(shapes::LEVELS_FEW_MASK))
        .unwrap();
      check_three(
        "few/all-levels",
        idx,
        chk,
        &js,
        Some(
          measured::measured_read_few100_levels_jsonspan(
            msg,
            black_box(shapes::LEVELS_FEW100_MASK),
          )
          .unwrap(),
        ),
        measured::measured_read_few_levels_serde(msg).unwrap(),
        measured::measured_read_few_levels_sonic(msg).unwrap(),
      );
      check_proto_few_mod!(
        "few/all-levels",
        idx,
        msg,
        &js,
        shapes::LEVELS_FEW_MASK,
        ibuf,
        tier,
        measured_proto::p_levels_few
      );
      check_proto_few_mod!(
        "few-100/all-levels",
        idx,
        msg,
        &js,
        shapes::LEVELS_FEW100_MASK,
        ibuf,
        tier,
        measured_proto::p_levels_few100
      );
    }
    "stations" => check_f!(
      "few/stations",
      measured_read_few_stations_jsonspan,
      measured_read_few_stations_serde,
      measured_read_few_stations_sonic,
      shapes::NOW10_FEW_MASK,
      measured_proto::p_stations_few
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

macro_rules! dispatch_all_guess {
  (
    $msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $tier_opt:expr,
    $row:expr, $who:expr,
    $js_g:ident, $js_t:ident, $sd:ident, $sn:ident, $pm:path
  ) => {{
    use $pm as pm;
    let is_table = $row == "all-by-table";
    match $who {
      "jsonspan" | "w" => {
        if is_table {
          run_out!($msgs, $once, $w, $m, $s, measured::$js_t);
        } else {
          run_out!($msgs, $once, $w, $m, $s, measured::$js_g);
        }
      }
      "serde_json" => run_out!($msgs, $once, $w, $m, $s, measured::$sd),
      "sonic-rs" => run_out!($msgs, $once, $w, $m, $s, measured::$sn),
      "d" => match ($tier_opt, is_table) {
        (None, false) => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_guess_d),
        (None, true) => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_table_d),
        (Some(t), false) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_guess_d_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
        (Some(t), true) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_table_d_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "d-known" => {
        if is_table {
          run_out!($msgs, $once, $w, $m, $s, pm::measured_read_table_d_known);
        } else {
          run_out!($msgs, $once, $w, $m, $s, pm::measured_read_guess_d_known);
        }
      }
      "p" => match ($tier_opt, is_table) {
        (None, false) => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_guess_p),
        (None, true) => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_table_p),
        (Some(t), false) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_guess_p_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
        (Some(t), true) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_table_p_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        if is_table {
          drive($msgs, $once, $w, $m, $s, |msg| {
            pm::measured_read_table_s_place(black_box(msg), &mut idx, t)
              .expect("parse failed")
              .fast_fold()
          });
        } else {
          drive($msgs, $once, $w, $m, $s, |msg| {
            pm::measured_read_guess_s_place(black_box(msg), &mut idx, t)
              .expect("parse failed")
              .fast_fold()
          });
        }
      }
      "s-quotes" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        if is_table {
          drive($msgs, $once, $w, $m, $s, |msg| {
            pm::measured_read_table_s_quotes(black_box(msg), &mut idx, t)
              .expect("parse failed")
              .fast_fold()
          });
        } else {
          drive($msgs, $once, $w, $m, $s, |msg| {
            pm::measured_read_guess_s_quotes(black_box(msg), &mut idx, t)
              .expect("parse failed")
              .fast_fold()
          });
        }
      }
      other => {
        eprintln!("unsupported who={other} for row={}", $row);
        process::exit(2);
      }
    }
  }};
}

macro_rules! dispatch_all_plain {
  (
    $msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $tier_opt:expr,
    $who:expr,
    $js:ident, $sd:ident, $sn:ident, $pm:path
  ) => {{
    use $pm as pm;
    match $who {
      "jsonspan" | "w" => run_out!($msgs, $once, $w, $m, $s, measured::$js),
      "serde_json" => run_out!($msgs, $once, $w, $m, $s, measured::$sd),
      "sonic-rs" => run_out!($msgs, $once, $w, $m, $s, measured::$sn),
      "d" => match $tier_opt {
        None => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_d),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_d_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "d-known" => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_d_known),
      "p" => match $tier_opt {
        None => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_p),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_p_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_s_place(black_box(msg), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      "s-quotes" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_s_quotes(black_box(msg), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      other => {
        eprintln!("unsupported who={other}");
        process::exit(2);
      }
    }
  }};
}

macro_rules! dispatch_num {
  (
    $msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $tier_opt:expr,
    $who:expr,
    $js:ident, $sd:ident, $sn:ident, $pm:path
  ) => {{
    use $pm as pm;
    match $who {
      "jsonspan" | "w" => run_out!($msgs, $once, $w, $m, $s, measured::$js),
      "serde_json" => run_out!($msgs, $once, $w, $m, $s, measured::$sd),
      "sonic-rs" => run_out!($msgs, $once, $w, $m, $s, measured::$sn),
      "d" => match $tier_opt {
        None => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_num_d),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_num_d_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "d-known" => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_num_d_known),
      "p" => match $tier_opt {
        None => run_out!($msgs, $once, $w, $m, $s, pm::measured_read_num_p),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_num_p_tier(black_box(msg), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_num_s_place(black_box(msg), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      "s-quotes" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_num_s_quotes(black_box(msg), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      other => {
        eprintln!("unsupported who={other}");
        process::exit(2);
      }
    }
  }};
}

macro_rules! dispatch_few {
  (
    $msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $tier_opt:expr,
    $who:expr,
    $js:ident, $sd:ident, $sn:ident, $mask:expr, $pm:path
  ) => {{
    use $pm as pm;
    match $who {
      "jsonspan" | "w" => run_few_out!($msgs, $once, $w, $m, $s, measured::$js, $mask),
      "serde_json" => run_out!($msgs, $once, $w, $m, $s, measured::$sd),
      "sonic-rs" => run_out!($msgs, $once, $w, $m, $s, measured::$sn),
      "d" => match $tier_opt {
        None => run_few_out!($msgs, $once, $w, $m, $s, pm::measured_read_few_d, $mask),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_few_d_tier(black_box(msg), black_box($mask), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "d-known" => run_few_out!(
        $msgs,
        $once,
        $w,
        $m,
        $s,
        pm::measured_read_few_d_known,
        $mask
      ),
      "p" => match $tier_opt {
        None => run_few_out!($msgs, $once, $w, $m, $s, pm::measured_read_few_p, $mask),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_few_p_tier(black_box(msg), black_box($mask), t)
            .expect("parse failed")
            .fast_fold()
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_few_s_place(black_box(msg), black_box($mask), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      "s-quotes" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          pm::measured_read_few_s_quotes(black_box(msg), black_box($mask), &mut idx, t)
            .expect("parse failed")
            .fast_fold()
        });
      }
      other => {
        eprintln!("unsupported who={other}");
        process::exit(2);
      }
    }
  }};
}

macro_rules! dispatch_hostile {
  (
    $msgs:expr, $once:expr, $w:expr, $m:expr, $s:expr, $tier_opt:expr,
    $who:expr,
    $fw:ident, $fd:ident, $fdk:ident, $fdt:ident, $fp:ident, $fpt:ident, $fsp:ident, $fsq:ident
  ) => {{
    match $who {
      "jsonspan" | "w" => drive($msgs, $once, $w, $m, $s, |msg| {
        measured_proto::$fw(black_box(msg)).expect("hostile W failed")
      }),
      "d" => match $tier_opt {
        None => drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fd(black_box(msg)).expect("hostile D failed")
        }),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fdt(black_box(msg), t).expect("hostile D-tier failed")
        }),
      },
      "d-known" => drive($msgs, $once, $w, $m, $s, |msg| {
        measured_proto::$fdk(black_box(msg)).expect("hostile D-known failed")
      }),
      "p" => match $tier_opt {
        None => drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fp(black_box(msg)).expect("hostile P failed")
        }),
        Some(t) => drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fpt(black_box(msg), t).expect("hostile P-tier failed")
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fsp(black_box(msg), &mut idx, t).expect("hostile S-place failed")
        });
      }
      "s-quotes" => {
        let mut idx = preallocate_index($msgs);
        let t = $tier_opt.unwrap_or_else(Tier::current);
        drive($msgs, $once, $w, $m, $s, |msg| {
          measured_proto::$fsq(black_box(msg), &mut idx, t).expect("hostile S-quotes failed")
        });
      }
      other => {
        eprintln!("unsupported hostile who={other}");
        process::exit(2);
      }
    }
  }};
}

#[allow(clippy::too_many_arguments)]
fn run_bench(
  data_dir: &Path,
  row: &str,
  shape: &str,
  who: &str,
  tier_override: Option<Tier>,
  once: bool,
  warmup_ms: u64,
  measure_ms: u64,
  seed: u64,
) {
  let jsonl = fs::read_to_string(data_dir.join(format!("{shape}.jsonl")))
    .unwrap_or_else(|e| panic!("failed reading {shape}.jsonl: {e}"));
  let msgs: Vec<&str> = jsonl.lines().collect();
  assert!(!msgs.is_empty(), "empty shape file: {shape}");

  match row {
    // ── Rule 0: S index pass alone
    "rule0" => match who {
      "s-index" => {
        let mut idx = preallocate_index(&msgs);
        let t = tier_override.unwrap_or_else(Tier::current);
        drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_rule0_s_index(black_box(msg), &mut idx, t) as u64
        });
      }
      "s-index-known" => {
        let mut idx = preallocate_index(&msgs);
        drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_rule0_s_index_known(black_box(msg), &mut idx) as u64
        });
      }
      other => {
        eprintln!("unsupported rule0 who={other}");
        process::exit(2);
      }
    },

    // ── pass & check
    "pass" => match who {
      "jsonspan" | "w" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_pass_jsonspan(black_box(msg)).expect("pass failed") as u64
      }),
      "serde_json" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_ignored_serde(black_box(msg)).expect("serde ignored failed") as u64
      }),
      "sonic-rs" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_ignored_sonic(black_box(msg)).expect("sonic ignored failed") as u64
      }),
      "d" => match tier_override {
        None => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_d(black_box(msg)).expect("pass D failed") as u64
        }),
        Some(t) => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_d_tier(black_box(msg), t).expect("pass D-tier failed")
            as u64
        }),
      },
      "d-known" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured_proto::measured_read_pass_d_known(black_box(msg)).expect("pass D-known failed")
          as u64
      }),
      "p" => match tier_override {
        None => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_p(black_box(msg)).expect("pass P failed") as u64
        }),
        Some(t) => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_p_tier(black_box(msg), t).expect("pass P-tier failed")
            as u64
        }),
      },
      "s-place" => {
        let mut idx = preallocate_index(&msgs);
        let t = tier_override.unwrap_or_else(Tier::current);
        drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_s_place(black_box(msg), &mut idx, t)
            .expect("pass S-place failed") as u64
        });
      }
      "s-quotes" => {
        let mut idx = preallocate_index(&msgs);
        let t = tier_override.unwrap_or_else(Tier::current);
        drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_pass_s_quotes(black_box(msg), &mut idx, t)
            .expect("pass S-quotes failed") as u64
        });
      }
      other => {
        eprintln!("unsupported pass who={other}");
        process::exit(2);
      }
    },

    "check" => match who {
      "jsonspan" | "w" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_check_jsonspan(black_box(msg)).expect("check failed") as u64
      }),
      "serde_json" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_ignored_serde(black_box(msg)).expect("serde ignored failed") as u64
      }),
      "sonic-rs" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
        measured::measured_read_ignored_sonic(black_box(msg)).expect("sonic ignored failed") as u64
      }),
      other => {
        eprintln!("unsupported check who={other}");
        process::exit(2);
      }
    },

    // ── tape
    "tape" => {
      assert!(
        matches!(shape, "request" | "tape-vars-2k" | "tape-list-100k"),
        "unsupported tape shape: {shape}"
      );
      match who {
        "jsonspan" | "w" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured::measured_read_tape_jsonspan(black_box(msg))
            .expect("tape failed")
            .fast_fold()
        }),
        "smear" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          let t = measured::measured_read_tape_smear(black_box(msg)).expect("smear tape failed");
          tape::fold_smear_tape(&t)
        }),
        "d" => match tier_override {
          None => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_d(black_box(msg))
              .expect("tape D failed")
              .fast_fold()
          }),
          Some(t) => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_d_tier(black_box(msg), t)
              .expect("tape D-tier failed")
              .fast_fold()
          }),
        },
        "d-known" => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
          measured_proto::measured_read_tape_d_known(black_box(msg))
            .expect("tape D-known failed")
            .fast_fold()
        }),
        "p" => match tier_override {
          None => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_p(black_box(msg))
              .expect("tape P failed")
              .fast_fold()
          }),
          Some(t) => drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_p_tier(black_box(msg), t)
              .expect("tape P-tier failed")
              .fast_fold()
          }),
        },
        "s-place" => {
          let mut idx = preallocate_index(&msgs);
          let t = tier_override.unwrap_or_else(Tier::current);
          drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_s_place(black_box(msg), &mut idx, t)
              .expect("tape S-place failed")
              .fast_fold()
          });
        }
        "s-quotes" => {
          let mut idx = preallocate_index(&msgs);
          let t = tier_override.unwrap_or_else(Tier::current);
          drive(&msgs, once, warmup_ms, measure_ms, seed, |msg| {
            measured_proto::measured_read_tape_s_quotes(black_box(msg), &mut idx, t)
              .expect("tape S-quotes failed")
              .fast_fold()
          });
        }
        other => {
          eprintln!("unsupported tape who={other}");
          process::exit(2);
        }
      }
    }

    // ── hostile ways of reading
    "hostile-all-read" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_all_read_w,
      measured_read_hostile_all_read_d,
      measured_read_hostile_all_read_d_known,
      measured_read_hostile_all_read_d_tier,
      measured_read_hostile_all_read_p,
      measured_read_hostile_all_read_p_tier,
      measured_read_hostile_all_read_s_place,
      measured_read_hostile_all_read_s_quotes
    ),
    "hostile-pass-once" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_pass_once_w,
      measured_read_hostile_pass_once_d,
      measured_read_hostile_pass_once_d_known,
      measured_read_hostile_pass_once_d_tier,
      measured_read_hostile_pass_once_p,
      measured_read_hostile_pass_once_p_tier,
      measured_read_hostile_pass_once_s_place,
      measured_read_hostile_pass_once_s_quotes
    ),
    "hostile-find-nothing" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_find_nothing_w,
      measured_read_hostile_find_nothing_d,
      measured_read_hostile_find_nothing_d_known,
      measured_read_hostile_find_nothing_d_tier,
      measured_read_hostile_find_nothing_p,
      measured_read_hostile_find_nothing_p_tier,
      measured_read_hostile_find_nothing_s_place,
      measured_read_hostile_find_nothing_s_quotes
    ),
    "hostile-list-pass" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_list_pass_w,
      measured_read_hostile_list_pass_d,
      measured_read_hostile_list_pass_d_known,
      measured_read_hostile_list_pass_d_tier,
      measured_read_hostile_list_pass_p,
      measured_read_hostile_list_pass_p_tier,
      measured_read_hostile_list_pass_s_place,
      measured_read_hostile_list_pass_s_quotes
    ),
    "hostile-list-one-field" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_list_one_field_w,
      measured_read_hostile_list_one_field_d,
      measured_read_hostile_list_one_field_d_known,
      measured_read_hostile_list_one_field_d_tier,
      measured_read_hostile_list_one_field_p,
      measured_read_hostile_list_one_field_p_tier,
      measured_read_hostile_list_one_field_s_place,
      measured_read_hostile_list_one_field_s_quotes
    ),
    "hostile-list-early" => dispatch_hostile!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_hostile_list_early_w,
      measured_read_hostile_list_early_d,
      measured_read_hostile_list_early_d_known,
      measured_read_hostile_list_early_d_tier,
      measured_read_hostile_list_early_p,
      measured_read_hostile_list_early_p_tier,
      measured_read_hostile_list_early_s_place,
      measured_read_hostile_list_early_s_quotes
    ),

    // ── all-texts & all-by-table
    "all-texts" | "all-by-table" => match shape {
      "answer" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_answer_jsonspan,
        measured_read_all_by_table_answer_jsonspan,
        measured_read_all_texts_answer_serde,
        measured_read_all_texts_answer_sonic,
        measured_proto::p_answer
      ),
      "reading-73" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading1_jsonspan,
        measured_read_all_by_table_reading1_jsonspan,
        measured_read_all_texts_reading1_serde,
        measured_read_all_texts_reading1_sonic,
        measured_proto::p_reading1
      ),
      "reading-110" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading3_jsonspan,
        measured_read_all_by_table_reading3_jsonspan,
        measured_read_all_texts_reading3_serde,
        measured_read_all_texts_reading3_sonic,
        measured_proto::p_reading3
      ),
      "reading-150" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading5_jsonspan,
        measured_read_all_by_table_reading5_jsonspan,
        measured_read_all_texts_reading5_serde,
        measured_read_all_texts_reading5_sonic,
        measured_proto::p_reading5
      ),
      "reading-200" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading7_jsonspan,
        measured_read_all_by_table_reading7_jsonspan,
        measured_read_all_texts_reading7_serde,
        measured_read_all_texts_reading7_sonic,
        measured_proto::p_reading7
      ),
      "reading" | "reading-300-sp" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading10_jsonspan,
        measured_read_all_by_table_reading10_jsonspan,
        measured_read_all_texts_reading10_serde,
        measured_read_all_texts_reading10_sonic,
        measured_proto::p_reading10
      ),
      "reading-500" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading21_jsonspan,
        measured_read_all_by_table_reading21_jsonspan,
        measured_read_all_texts_reading21_serde,
        measured_read_all_texts_reading21_sonic,
        measured_proto::p_reading21
      ),
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_reading_list_jsonspan,
        measured_read_all_by_table_reading_list_jsonspan,
        measured_read_all_texts_reading_list_serde,
        measured_read_all_texts_reading_list_sonic,
        measured_proto::p_reading_list
      ),
      "update" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_update_jsonspan,
        measured_read_all_by_table_update_jsonspan,
        measured_read_all_texts_update_serde,
        measured_read_all_texts_update_sonic,
        measured_proto::p_update
      ),
      "layers" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_layers_jsonspan,
        measured_read_all_by_table_layers_jsonspan,
        measured_read_all_texts_layers_serde,
        measured_read_all_texts_layers_sonic,
        measured_proto::p_layers
      ),
      "forty-fields" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_forty_jsonspan,
        measured_read_all_by_table_forty_jsonspan,
        measured_read_all_texts_forty_serde,
        measured_read_all_texts_forty_sonic,
        measured_proto::p_forty
      ),
      "events" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_events_jsonspan,
        measured_read_all_by_table_events_jsonspan,
        measured_read_all_texts_events_serde,
        measured_read_all_texts_events_sonic,
        measured_proto::p_events
      ),
      "request" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_request_jsonspan,
        measured_read_all_by_table_request_jsonspan,
        measured_read_all_texts_request_serde,
        measured_read_all_texts_request_sonic,
        measured_proto::p_request
      ),
      "all-levels" if row == "all-texts" => dispatch_all_plain!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_texts_levels_jsonspan,
        measured_read_all_texts_levels_serde,
        measured_read_all_texts_levels_sonic,
        measured_proto::p_levels
      ),
      "stations" => dispatch_all_guess!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        row,
        who,
        measured_read_all_texts_stations_jsonspan,
        measured_read_all_by_table_stations_jsonspan,
        measured_read_all_texts_stations_serde,
        measured_read_all_texts_stations_sonic,
        measured_proto::p_stations
      ),
      other => {
        eprintln!("unsupported {row} shape={other}");
        process::exit(2);
      }
    },

    // ── all-numbers
    "all-numbers" => match shape {
      "reading-73" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading1_jsonspan,
        measured_read_all_numbers_reading1_serde,
        measured_read_all_numbers_reading1_sonic,
        measured_proto::p_reading1_num
      ),
      "reading-110" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading3_jsonspan,
        measured_read_all_numbers_reading3_serde,
        measured_read_all_numbers_reading3_sonic,
        measured_proto::p_reading3_num
      ),
      "reading-150" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading5_jsonspan,
        measured_read_all_numbers_reading5_serde,
        measured_read_all_numbers_reading5_sonic,
        measured_proto::p_reading5_num
      ),
      "reading-200" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading7_jsonspan,
        measured_read_all_numbers_reading7_serde,
        measured_read_all_numbers_reading7_sonic,
        measured_proto::p_reading7_num
      ),
      "reading" | "reading-300-sp" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading10_jsonspan,
        measured_read_all_numbers_reading10_serde,
        measured_read_all_numbers_reading10_sonic,
        measured_proto::p_reading10_num
      ),
      "reading-500" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading21_jsonspan,
        measured_read_all_numbers_reading21_serde,
        measured_read_all_numbers_reading21_sonic,
        measured_proto::p_reading21_num
      ),
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_reading_list_jsonspan,
        measured_read_all_numbers_reading_list_serde,
        measured_read_all_numbers_reading_list_sonic,
        measured_proto::p_reading_list_num
      ),
      "update" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_update_jsonspan,
        measured_read_all_numbers_update_serde,
        measured_read_all_numbers_update_sonic,
        measured_proto::p_update_num
      ),
      "layers" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_layers_jsonspan,
        measured_read_all_numbers_layers_serde,
        measured_read_all_numbers_layers_sonic,
        measured_proto::p_layers_num
      ),
      "forty-fields" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_forty_jsonspan,
        measured_read_all_numbers_forty_serde,
        measured_read_all_numbers_forty_sonic,
        measured_proto::p_forty_num
      ),
      "events" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_events_jsonspan,
        measured_read_all_numbers_events_serde,
        measured_read_all_numbers_events_sonic,
        measured_proto::p_events_num
      ),
      "request" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_request_jsonspan,
        measured_read_all_numbers_request_serde,
        measured_read_all_numbers_request_sonic,
        measured_proto::p_request_num
      ),
      "all-levels" => dispatch_all_plain!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_levels_jsonspan,
        measured_read_all_numbers_levels_serde,
        measured_read_all_numbers_levels_sonic,
        measured_proto::p_levels_num
      ),
      "stations" => dispatch_num!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_all_numbers_stations_jsonspan,
        measured_read_all_numbers_stations_serde,
        measured_read_all_numbers_stations_sonic,
        measured_proto::p_stations_num
      ),
      other => {
        eprintln!("unsupported all-numbers shape={other}");
        process::exit(2);
      }
    },

    // ── few & few-100
    "few" => match shape {
      "answer" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_answer_jsonspan,
        measured_read_few_answer_serde,
        measured_read_few_answer_sonic,
        shapes::ANSWER_FEW_MASK,
        measured_proto::p_answer_few
      ),
      "reading-110" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading3_jsonspan,
        measured_read_few_reading3_serde,
        measured_read_few_reading3_sonic,
        shapes::NOW3_FEW_MASK,
        measured_proto::p_reading3_few
      ),
      "reading-150" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading5_jsonspan,
        measured_read_few_reading5_serde,
        measured_read_few_reading5_sonic,
        shapes::NOW5_FEW_MASK,
        measured_proto::p_reading5_few
      ),
      "reading-200" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading7_jsonspan,
        measured_read_few_reading7_serde,
        measured_read_few_reading7_sonic,
        shapes::NOW7_FEW_MASK,
        measured_proto::p_reading7_few
      ),
      "reading" | "reading-300-sp" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading10_jsonspan,
        measured_read_few_reading10_serde,
        measured_read_few_reading10_sonic,
        shapes::NOW10_FEW_MASK,
        measured_proto::p_reading10_few
      ),
      "reading-500" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading21_jsonspan,
        measured_read_few_reading21_serde,
        measured_read_few_reading21_sonic,
        shapes::NOW10_FEW_MASK,
        measured_proto::p_reading21_few
      ),
      "reading-1k" | "reading-2.6k" | "reading-21k" | "reading-66k" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_reading_list_jsonspan,
        measured_read_few_reading_list_serde,
        measured_read_few_reading_list_sonic,
        shapes::NOW10_FEW_MASK,
        measured_proto::p_reading_list_few
      ),
      "update" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_update_jsonspan,
        measured_read_few_update_serde,
        measured_read_few_update_sonic,
        shapes::UPDATE_FEW_MASK,
        measured_proto::p_update_few
      ),
      "layers" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_layers_jsonspan,
        measured_read_few_layers_serde,
        measured_read_few_layers_sonic,
        shapes::LAYERS_FEW_MASK,
        measured_proto::p_layers_few
      ),
      "forty-fields" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_forty_jsonspan,
        measured_read_few_forty_serde,
        measured_read_few_forty_sonic,
        shapes::FORTY_FEW_MASK,
        measured_proto::p_forty_few
      ),
      "events" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_events_jsonspan,
        measured_read_few_events_serde,
        measured_read_few_events_sonic,
        shapes::EVENTS_FEW_MASK,
        measured_proto::p_events_few
      ),
      "request" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_request_jsonspan,
        measured_read_few_request_serde,
        measured_read_few_request_sonic,
        shapes::REQUEST_FEW_MASK,
        measured_proto::p_request_few
      ),
      "all-levels" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_levels_jsonspan,
        measured_read_few_levels_serde,
        measured_read_few_levels_sonic,
        shapes::LEVELS_FEW_MASK,
        measured_proto::p_levels_few
      ),
      "stations" => dispatch_few!(
        &msgs,
        once,
        warmup_ms,
        measure_ms,
        seed,
        tier_override,
        who,
        measured_read_few_stations_jsonspan,
        measured_read_few_stations_serde,
        measured_read_few_stations_sonic,
        shapes::NOW10_FEW_MASK,
        measured_proto::p_stations_few
      ),
      other => {
        eprintln!("unsupported few shape={other}");
        process::exit(2);
      }
    },

    "few-100" if shape == "all-levels" => dispatch_few!(
      &msgs,
      once,
      warmup_ms,
      measure_ms,
      seed,
      tier_override,
      who,
      measured_read_few100_levels_jsonspan,
      measured_read_few_levels_serde,
      measured_read_few_levels_sonic,
      shapes::LEVELS_FEW100_MASK,
      measured_proto::p_levels_few100
    ),

    other => {
      eprintln!("unsupported combination: row={other} shape={shape} who={who}");
      process::exit(2);
    }
  }
}
