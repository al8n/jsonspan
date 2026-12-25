#!/usr/bin/env python3
"""Run interleaved Part 1 benchmarks across all rows and shapes, keeping every sample."""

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
    """Return list of (group_name, shape, [(row, who), ...]) to interleave in each round."""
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


def _cmd_out(cmd):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True).strip()
    except Exception:
        return ""


def collect_machine_info(build_label: str, slot: str):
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
        "l1d_cache": "",
        "l2_cache": "",
        "l3_cache": "",
        "l2_per_core": "",
        "vector_features": [],
        "raw_flags": "",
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
    ap = argparse.ArgumentParser(description="Run interleaved jsonspan Part 1 benchmarks.")
    ap.add_argument("--bin", required=False, default="", help="Path to jsonspan-bench binary")
    ap.add_argument("--data", required=False, default="", help="Path to generated messages dir")
    ap.add_argument("--out", required=False, default="", help="Output JSON path")
    ap.add_argument("--build", default="default", help="Build label (default or native)")
    ap.add_argument("--slot", default="1", help="Matrix slot label")
    ap.add_argument("--runs", type=int, default=40, help="Process starts per cell (default: 40)")
    ap.add_argument("--warmup-ms", type=int, default=15)
    ap.add_argument("--measure-ms", type=int, default=30)
    ap.add_argument("--seed", type=int, default=101)
    ap.add_argument("--check-log", default="", help="Optional path to --check stdout log to embed")
    ap.add_argument("--only-check-plan", action="store_true", help="Print plan summary and exit")
    args = ap.parse_args()

    groups = build_groups()
    total_cells = sum(len(c) for _, _, c in groups)
    if args.only_check_plan:
        print(f"groups={len(groups)} cells={total_cells} runs={args.runs} total_starts={total_cells * args.runs}")
        for g, s, c in groups[:5]:
            print(f"  {g} / {s}: {c}")
        return

    if not args.bin or not args.data or not args.out:
        ap.error("--bin, --data, and --out are required")

    t0 = time.monotonic()
    info = collect_machine_info(args.build, args.slot)
    print(
        f"CPU: {info['cpu_model']} ({info['arch']}) | L2: {info['l2_cache']} (per-core: {info['l2_per_core']}) | "
        f"features: {' '.join(info['vector_features'])}",
        flush=True,
    )

    rng = random.Random(args.seed + hash((args.build, args.slot)) % 100000)
    results = {}
    done_groups = 0

    for group_name, shape, contenders in groups:
        samples = {(row, who): [] for row, who in contenders}
        bytes_per_msg = {}
        sums = {(row, who): [] for row, who in contenders}

        for r_idx in range(args.runs):
            order = list(contenders)
            rng.shuffle(order)
            for row, who in order:
                run_seed = rng.getrandbits(63) or 1
                cmd = [
                    args.bin,
                    "--row", row,
                    "--shape", shape,
                    "--who", who,
                    "--data", args.data,
                    "--warmup-ms", str(args.warmup_ms),
                    "--measure-ms", str(args.measure_ms),
                    "--seed", str(run_seed),
                ]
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
                f"[{args.build}] {done_groups}/{len(groups)} groups done ({elapsed:.1f}s)",
                flush=True,
            )

    check_probes = []
    if args.check_log and os.path.exists(args.check_log):
        with open(args.check_log, "r", encoding="utf-8") as f:
            check_probes = [ln.strip() for ln in f if ln.strip().startswith("probe:")]

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    payload = {
        "part": 1,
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
