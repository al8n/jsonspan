#!/usr/bin/env python3
"""Run interleaved Part 1 or Part 2 benchmarks across all rows and shapes, keeping every sample."""

import argparse
import json
import os
import platform
import random
import re
import statistics
import subprocess
import sys
import time

NINE_SHAPES = [
    "answer",
    "reading",
    "update",
    "layers",
    "forty-fields",
    "events",
    "request",
    "all-levels",
    "stations",
]

GROWING_READINGS = [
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
]

ALL_MAIN_SHAPES = NINE_SHAPES + GROWING_READINGS
TAPE_SHAPES = ["request", "tape-vars-2k", "tape-list-100k"]


def build_groups():
    """Return Part 1 list of (group_name, shape, [(row, who), ...]) to interleave in each round."""
    groups = []

    # 1. all-texts (+ all-by-table for jsonspan where schema has fixed struct names)
    for shape in ALL_MAIN_SHAPES:
        contenders = [
            ("all-texts", "jsonspan"),
            ("all-texts", "serde_json"),
            ("all-texts", "sonic-rs"),
        ]
        if shape != "all-levels":
            contenders.insert(1, ("all-by-table", "jsonspan"))
        groups.append(("all-texts", shape, contenders))

    # 2. all-numbers (every shape with quoted numbers — all except `answer`)
    for shape in ALL_MAIN_SHAPES:
        if shape == "answer":
            continue
        groups.append((
            "all-numbers",
            shape,
            [
                ("all-numbers", "jsonspan"),
                ("all-numbers", "serde_json"),
                ("all-numbers", "sonic-rs"),
            ],
        ))

    # 3. few (+ few-100 on all-levels; reading-73 has only 1 field in `now`)
    for shape in ALL_MAIN_SHAPES:
        if shape == "reading-73":
            continue
        contenders = [
            ("few", "jsonspan"),
            ("few", "serde_json"),
            ("few", "sonic-rs"),
        ]
        if shape == "all-levels":
            contenders.insert(1, ("few-100", "jsonspan"))
        groups.append(("few", shape, contenders))

    # 4. pass & check (serde_json and sonic-rs run IgnoredAny once per round alongside both)
    for shape in ALL_MAIN_SHAPES:
        groups.append((
            "skip-check",
            shape,
            [
                ("pass", "jsonspan"),
                ("check", "jsonspan"),
                ("check", "serde_json"),
                ("check", "sonic-rs"),
            ],
        ))

    # 5. tape
    for shape in TAPE_SHAPES:
        groups.append((
            "tape",
            shape,
            [
                ("tape", "jsonspan"),
                ("tape", "smear"),
            ],
        ))

    return groups


def build_part2_groups():
    """Return Part 2 list of (group_name, shape, [(row, who), ...]) for timing (367 cells/build)."""
    groups = []

    # 0. Rule 0: S index pass alone (per 64-byte block)
    for shape in ("reading-500", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
        groups.append(("rule0", shape, [("rule0", "s-index"), ("rule0", "s-index-known")]))

    # 1. pass (Rules 1, 2, 3: all sizes >= 256 B & 73..500 B; SSE2 via d-known in default)
    pass_full = [
        "answer", "reading", "update", "layers", "forty-fields", "events", "request",
        "all-levels", "stations", "reading-73", "reading-200", "reading-300-sp",
        "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k",
    ]
    for shape in pass_full:
        groups.append((
            "pass",
            shape,
            [("pass", "w"), ("pass", "d"), ("pass", "d-known"), ("pass", "s-place")],
        ))
    for shape in ("reading-110", "reading-150"):
        groups.append((
            "pass",
            shape,
            [("pass", "w"), ("pass", "d"), ("pass", "d-known")],
        ))

    # 2. few & few-100 (Rules 1, 2, 4: find + leave + kept words)
    few_six = ("reading", "layers", "events", "all-levels", "stations")
    for shape in few_six:
        groups.append((
            "few",
            shape,
            [
                ("few", "w"),
                ("few", "d"),
                ("few", "p"),
                ("few", "d-known"),
                ("few", "s-place"),
                ("few", "s-quotes"),
            ],
        ))
    groups.append((
        "few-100",
        "all-levels",
        [
            ("few-100", "w"),
            ("few-100", "d"),
            ("few-100", "p"),
            ("few-100", "d-known"),
            ("few-100", "s-place"),
            ("few-100", "s-quotes"),
        ],
    ))
    groups.append((
        "few",
        "forty-fields",
        [
            ("few", "w"),
            ("few", "d"),
            ("few", "d-known"),
            ("few", "s-place"),
            ("few", "s-quotes"),
        ],
    ))
    for shape in ("answer", "update", "request"):
        groups.append((
            "few",
            shape,
            [("few", "w"), ("few", "d"), ("few", "d-known"), ("few", "s-place")],
        ))
    for shape in ("reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k"):
        contenders = [
            ("few", "w"),
            ("few", "d"),
            ("few", "d-known"),
            ("few", "s-place"),
            ("few", "s-quotes"),
        ]
        if shape in ("reading-2.6k", "reading-66k"):
            contenders.insert(2, ("few", "p"))
        groups.append(("few", shape, contenders))
    for shape in ("reading-110", "reading-200", "reading-300-sp"):
        groups.append((
            "few",
            shape,
            [("few", "w"), ("few", "d"), ("few", "d-known")],
        ))

    # 3. all-texts (Rules 1, 2, 4)
    for shape in ("reading", "layers", "stations"):
        groups.append((
            "all-texts",
            shape,
            [
                ("all-texts", "w"),
                ("all-texts", "d"),
                ("all-texts", "p"),
                ("all-texts", "d-known"),
                ("all-texts", "s-place"),
                ("all-texts", "s-quotes"),
            ],
        ))
    for shape in ("update", "forty-fields", "events", "all-levels", "reading-73", "reading-500", "reading-66k"):
        groups.append((
            "all-texts",
            shape,
            [
                ("all-texts", "w"),
                ("all-texts", "d"),
                ("all-texts", "d-known"),
                ("all-texts", "s-place"),
                ("all-texts", "s-quotes"),
            ],
        ))
    for shape in ("answer", "request"):
        groups.append((
            "all-texts",
            shape,
            [("all-texts", "w"), ("all-texts", "d"), ("all-texts", "d-known"), ("all-texts", "s-place")],
        ))
    for shape in ("reading-1k", "reading-2.6k", "reading-21k"):
        groups.append((
            "all-texts",
            shape,
            [("all-texts", "w"), ("all-texts", "d"), ("all-texts", "s-place"), ("all-texts", "s-quotes")],
        ))
    for shape in ("reading-110", "reading-150", "reading-200", "reading-300-sp"):
        groups.append((
            "all-texts",
            shape,
            [("all-texts", "w"), ("all-texts", "d"), ("all-texts", "d-known")],
        ))

    # 4. all-by-table (Rule 1: S comes closest here)
    for shape in ("reading-73", "reading", "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
        groups.append((
            "all-by-table",
            shape,
            [
                ("all-by-table", "w"),
                ("all-by-table", "d"),
                ("all-by-table", "s-place"),
                ("all-by-table", "s-quotes"),
            ],
        ))

    # 5. all-numbers (Rule 1 sanity across sizes)
    for shape in ("reading", "reading-2.6k", "reading-66k"):
        groups.append((
            "all-numbers",
            shape,
            [
                ("all-numbers", "w"),
                ("all-numbers", "d"),
                ("all-numbers", "s-place"),
                ("all-numbers", "s-quotes"),
            ],
        ))

    # 6. tape (Rule 5: smear vs W/D/P/D-known/S)
    for shape in TAPE_SHAPES:
        groups.append((
            "tape",
            shape,
            [
                ("tape", "w"),
                ("tape", "d"),
                ("tape", "p"),
                ("tape", "d-known"),
                ("tape", "s-place"),
                ("tape", "s-quotes"),
                ("tape", "smear"),
            ],
        ))

    # 7. hostile wall times (Rule 6: times printed alongside Callgrind counts + mixed-small)
    hostile_16k = [
        ("hostile-all-read", "ord-16k", ("w", "d", "p", "d-known")),
        ("hostile-all-read", "all-zero-16k", ("w", "d", "p", "d-known")),
        ("hostile-all-read", "all-mixed-16k", ("w", "d", "p", "d-known")),
        ("hostile-pass-once", "pass-brackets-16k", ("w", "d", "p", "d-known", "s-place")),
        ("hostile-find-nothing", "find-esc-colon-16k", ("w", "d", "p", "d-known", "s-place")),
        ("hostile-list-pass", "list-pass-arr0-16k", ("w", "d", "p", "d-known", "s-place")),
        ("hostile-list-one-field", "list-field-arr0-16k", ("w", "d", "p", "d-known", "s-place")),
        ("hostile-list-early", "list-early-deep-16k", ("w", "d", "p", "d-known")),
    ]
    for row, shape, whos in hostile_16k:
        groups.append(("hostile", shape, [(row, w) for w in whos]))

    hostile_64k = [
        ("hostile-all-read", "ord-64k"),
        ("hostile-pass-once", "pass-brackets-64k"),
        ("hostile-find-nothing", "find-esc-colon-64k"),
        ("hostile-list-pass", "list-pass-arr0-64k"),
    ]
    for row, shape in hostile_64k:
        groups.append(("hostile", shape, [(row, "w"), (row, "d")]))

    return groups


def _cmd_out(cmd):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True).strip()
    except Exception:
        return ""


def collect_machine_info(build_label: str, slot: str, bin_path: str = "", tier_arg: str = ""):
    info = {
        "build": build_label,
        "slot": slot,
        "arch": platform.machine(),
        "kernel": platform.release(),
        "rustc": _cmd_out(["rustc", "--version"]),
        "git_sha": _cmd_out(["git", "rev-parse", "--short", "HEAD"]),
        "cpu_model": "unknown",
        "vendor": "",
        "cpus": os.cpu_count() or 0,
        "cpu_mhz": 0.0,
        "l1d_cache": "",
        "l2_cache": "",
        "l3_cache": "",
        "l2_per_core": "",
        "vector_features": [],
        "raw_flags": "",
        "memspan_tier": "",
    }

    lscpu = _cmd_out(["lscpu"])
    for line in lscpu.splitlines():
        if ":" not in line:
            continue
        k, v = (part.strip() for part in line.split(":", 1))
        if k == "Model name" and v:
            info["cpu_model"] = v
        elif k == "Vendor ID":
            info["vendor"] = v
        elif k == "L1d cache":
            info["l1d_cache"] = v
        elif k == "L2 cache":
            info["l2_cache"] = v
        elif k == "L3 cache":
            info["l3_cache"] = v
        elif k in ("CPU max MHz", "CPU MHz") and v and info["cpu_mhz"] == 0.0:
            try:
                info["cpu_mhz"] = float(v.replace(",", "."))
            except ValueError:
                pass
        elif k in ("Flags", "Features") and v:
            info["raw_flags"] = v

    if os.path.exists("/proc/cpuinfo"):
        try:
            with open("/proc/cpuinfo", "r", encoding="utf-8", errors="replace") as f:
                txt = f.read()
            if info["cpu_model"] == "unknown":
                m = re.search(r"^model name\s*:\s*(.+)$", txt, re.M)
                if m:
                    info["cpu_model"] = m.group(1).strip()
            if info["cpu_mhz"] == 0.0:
                m = re.search(r"^cpu MHz\s*:\s*([0-9.]+)", txt, re.M)
                if m:
                    info["cpu_mhz"] = float(m.group(1))
            if not info["raw_flags"]:
                m = re.search(r"^(?:flags|Features)\s*:\s*(.+)$", txt, re.M)
                if m:
                    info["raw_flags"] = m.group(1).strip()
        except OSError:
            pass

    # Check per-core L2 size from sysfs on Linux.
    cache_root = "/sys/devices/system/cpu/cpu0/cache"
    if os.path.isdir(cache_root):
        for entry in sorted(os.listdir(cache_root)):
            idx_dir = os.path.join(cache_root, entry)
            try:
                lvl = open(os.path.join(idx_dir, "level")).read().strip()
                ctype = open(os.path.join(idx_dir, "type")).read().strip()
                size = open(os.path.join(idx_dir, "size")).read().strip()
                if lvl == "2":
                    info["l2_per_core"] = f"{size} ({ctype})"
            except OSError:
                pass

    flags_set = set(info["raw_flags"].split())
    interesting = [
        "sse2", "sse4_2", "avx", "avx2", "bmi1", "bmi2", "popcnt", "pclmulqdq",
        "avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl",
        "avx512vbmi", "avx512_vbmi2", "avx512vbmi2",
        "avx512_bitalg", "avx512bitalg",
        "avx512_vpopcntdq", "avx512vpopcntdq",
        "avx512_vnni", "avx512vnni",
        "gfni", "vpclmulqdq",
        "asimd", "neon", "pmull", "sve", "sve2", "crc32", "dotprod",
    ]
    info["vector_features"] = [f for f in interesting if f in flags_set]

    if bin_path:
        cmd = [bin_path, "--print-tier"]
        if tier_arg:
            cmd.extend(["--tier", tier_arg])
        info["memspan_tier"] = _cmd_out(cmd)

    return info


def parse_bench_line(line: str) -> dict:
    out = {}
    for tok in line.strip().split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            if k in ("ns_per_msg", "bytes_per_msg"):
                out[k] = float(v)
            else:
                out[k] = int(v)
    if "ns_per_msg" not in out or "bytes_per_msg" not in out:
        raise RuntimeError(f"unexpected bench output: {line!r}")
    return out


def quantiles(xs: list[float]) -> tuple[float, float, float]:
    s = sorted(xs)
    n = len(s)
    med = statistics.median(s)
    mid = n // 2
    q1 = statistics.median(s[:mid]) if mid > 0 else s[0]
    q3 = statistics.median(s[mid + (n % 2):]) if mid > 0 else s[-1]
    return q1, med, q3


def main():
    ap = argparse.ArgumentParser(description="Run interleaved jsonspan Part 1 or Part 2 benchmarks.")
    ap.add_argument("--part", type=int, default=1, choices=[1, 2], help="Benchmark part (1 or 2)")
    ap.add_argument("--bin", required=False, default="", help="Path to jsonspan-bench binary")
    ap.add_argument("--data", required=False, default="", help="Path to generated messages dir")
    ap.add_argument("--hostile", required=False, default="", help="Path to generated hostile fixtures dir (Part 2)")
    ap.add_argument("--out", required=False, default="", help="Output JSON path")
    ap.add_argument("--build", default="default", help="Build label (default or native)")
    ap.add_argument("--slot", default="1", help="Matrix slot label")
    ap.add_argument("--tier", default="", help="Optional tier override passed to binary")
    ap.add_argument("--runs", type=int, default=40, help="Process starts per cell (default: 40)")
    ap.add_argument("--warmup-ms", type=int, default=15)
    ap.add_argument("--measure-ms", type=int, default=30)
    ap.add_argument("--seed", type=int, default=101)
    ap.add_argument("--check-log", default="", help="Optional path to --check stdout log to embed")
    ap.add_argument("--only-check-plan", action="store_true", help="Print plan summary and exit")
    args = ap.parse_args()

    groups = build_groups() if args.part == 1 else build_part2_groups()
    total_cells = sum(len(c) for _, _, c in groups)
    if args.only_check_plan:
        by_group = {}
        for g, _, c in groups:
            by_group[g] = by_group.get(g, 0) + len(c)
        print(f"part={args.part} groups={len(groups)} cells={total_cells} runs={args.runs} total_starts={total_cells * args.runs}")
        for g, cnt in by_group.items():
            print(f"  {g:16s}: {cnt} cells")
        return

    if not args.bin or not args.data or not args.out:
        ap.error("--bin, --data, and --out are required")
    if args.part == 2 and not args.hostile:
        ap.error("--hostile is required for --part 2")

    t0 = time.monotonic()
    info = collect_machine_info(args.build, args.slot, args.bin, args.tier)
    print(
        f"CPU: {info['cpu_model']} ({info['arch']}, {info['cpu_mhz']:.0f} MHz) | "
        f"L2: {info['l2_cache']} (per-core: {info['l2_per_core']}) | "
        f"tier: {info['memspan_tier']} | features: {' '.join(info['vector_features'])}",
        flush=True,
    )

    rng = random.Random(args.seed + hash((args.part, args.build, args.slot)) % 100000)
    results = {}
    done_groups = 0

    for group_name, shape, contenders in groups:
        samples = {(row, who): [] for row, who in contenders}
        bytes_per_msg = {}
        sums = {(row, who): [] for row, who in contenders}

        for _ in range(args.runs):
            order = list(contenders)
            rng.shuffle(order)
            for row, who in order:
                run_seed = rng.getrandbits(63) or 1
                src_dir = args.hostile if row.startswith("hostile-") else args.data
                cmd = [
                    args.bin,
                    "--row", row,
                    "--shape", shape,
                    "--who", who,
                    "--data", src_dir,
                    "--warmup-ms", str(args.warmup_ms),
                    "--measure-ms", str(args.measure_ms),
                    "--seed", str(run_seed),
                ]
                if args.tier:
                    cmd.extend(["--tier", args.tier])
                proc = subprocess.run(cmd, capture_output=True, text=True, check=True)
                parsed = parse_bench_line(proc.stdout.strip().splitlines()[-1])
                samples[(row, who)].append(parsed["ns_per_msg"])
                bytes_per_msg[(row, who)] = parsed["bytes_per_msg"]
                sums[(row, who)].append(parsed["sum"])

        for row, who in contenders:
            xs = samples[(row, who)]
            q1, med, q3 = quantiles(xs)
            b = bytes_per_msg[(row, who)]
            gb_s = b / med if med > 0 else 0.0
            key = f"{row}|{shape}|{who}"
            results[key] = {
                "group": group_name,
                "row": row,
                "shape": shape,
                "who": who,
                "bytes_per_msg": b,
                "runs": len(xs),
                "median_ns": round(med, 4),
                "q1_ns": round(q1, 4),
                "q3_ns": round(q3, 4),
                "min_ns": round(min(xs), 4),
                "max_ns": round(max(xs), 4),
                "gb_per_s": round(gb_s, 4),
                "samples_ns": xs,
                "sums": sums[(row, who)],
            }

        done_groups += 1
        if done_groups % 15 == 0 or done_groups == len(groups):
            elapsed = time.monotonic() - t0
            print(
                f"[part{args.part}/{args.build}] {done_groups}/{len(groups)} groups done ({elapsed:.1f}s)",
                flush=True,
            )

    check_probes = []
    if args.check_log and os.path.exists(args.check_log):
        with open(args.check_log, "r", encoding="utf-8") as f:
            check_probes = [ln.strip() for ln in f if ln.strip().startswith("probe:")]

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    payload = {
        "part": args.part,
        "kind": "timing",
        "elapsed_s": round(time.monotonic() - t0, 2),
        "runs_per_cell": args.runs,
        "warmup_ms": args.warmup_ms,
        "measure_ms": args.measure_ms,
        "machine": info,
        "check_probes": check_probes,
        "cells": results,
    }
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(payload, f, indent=2)
        f.write("\n")
    print(f"Wrote {len(results)} cells to {args.out} in {payload['elapsed_s']}s", flush=True)


if __name__ == "__main__":
    main()
