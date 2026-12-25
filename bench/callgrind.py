#!/usr/bin/env python3
"""Collect Valgrind Callgrind instruction counts for Part 1 or Part 2 cells.

Counting is enabled strictly for the measured function (`--collect-atstart=no`
with `--toggle-collect='*measured_read_*'`), one pass over the message set.
"""

import argparse
import json
import os
import re
import subprocess
import tempfile
import time

from run import build_groups, collect_machine_info


def parse_callgrind_summary(path: str) -> int:
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        for line in f:
            if line.startswith("summary:"):
                parts = line.split(":", 1)[1].strip().split()
                if parts:
                    return int(parts[0])
    raise RuntimeError(f"no summary: line found in {path}")


def parse_annotate(path: str, inclusive: bool = False, limit: int = 10) -> list[dict]:
    cmd = [
        "callgrind_annotate",
        f"--inclusive={'yes' if inclusive else 'no'}",
        "--auto=no",
        "--threshold=99",
        path,
    ]
    funcs = []
    try:
        out = subprocess.check_output(cmd, stderr=subprocess.DEVNULL, text=True)
        pat = re.compile(r"^\s*([0-9,]+)\s+\(\s*([0-9.]+)%\)\s+(.+)$")
        in_body = False
        for line in out.splitlines():
            if "PROGRAM TOTALS" in line:
                in_body = True
                continue
            if not in_body:
                continue
            m = pat.match(line)
            if m:
                ir = int(m.group(1).replace(",", ""))
                pct = float(m.group(2))
                label = m.group(3).strip()
                funcs.append({"ir": ir, "pct": pct, "fn": label})
                if len(funcs) >= limit:
                    break
    except Exception:
        funcs = []
    if not funcs and not inclusive:
        funcs = parse_raw_self_ir(path, limit)
    return funcs


def parse_raw_self_ir(path: str, limit: int = 10) -> list[dict]:
    """Fallback parser directly from callgrind.out self Ir lines."""
    fn_names = {}
    totals = {}
    cur_fn = None
    in_callee = False
    summary = 0
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        for line in f:
            line = line.strip()
            if not line or line.startswith("#"):
                continue
            if line.startswith("summary:"):
                summary = int(line.split(":", 1)[1].strip().split()[0])
            elif line.startswith("fn="):
                in_callee = False
                rest = line[3:]
                if rest.startswith("("):
                    close = rest.find(")")
                    fid = rest[1:close]
                    name = rest[close + 1:].strip()
                    if name:
                        fn_names[fid] = name
                    cur_fn = fn_names.get(fid, fid)
                else:
                    cur_fn = rest
            elif line.startswith("cfn=") or line.startswith("calls="):
                in_callee = True
            elif line[0].isdigit() or line[0] in "+-*":
                if not in_callee and cur_fn is not None:
                    parts = line.split()
                    if len(parts) >= 2 and parts[-1].isdigit():
                        totals[cur_fn] = totals.get(cur_fn, 0) + int(parts[-1])
                in_callee = False
    ranked = sorted(totals.items(), key=lambda kv: kv[1], reverse=True)[:limit]
    denom = summary or sum(totals.values()) or 1
    return [{"ir": ir, "pct": round(100.0 * ir / denom, 2), "fn": name} for name, ir in ranked]


def parse_once_stdout(stdout: str) -> tuple[int, int, int]:
    line = stdout.strip().splitlines()[-1]
    vals = {}
    for tok in line.split():
        if "=" in tok:
            k, v = tok.split("=", 1)
            vals[k] = int(v)
    return vals["bytes"], vals["msgs"], vals["sum"]


def build_part2_callgrind_cells(hostile_dir: str, mode: str) -> list[tuple[str, str, str]]:
    """Return deduplicated list of (row, shape, who) for Part 2 Callgrind."""
    with open(os.path.join(hostile_dir, "manifest.json"), "r", encoding="utf-8") as f:
        hmanifest = json.load(f)

    cells: list[tuple[str, str, str]] = []

    if mode == "full":
        for shape in ("reading-500", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
            cells.append(("rule0", shape, "s-index"))
            cells.append(("rule0", shape, "s-index-known"))

        pass_shapes = (
            "answer", "reading-73", "reading-200", "reading", "reading-300-sp", "reading-500",
            "reading-1k", "reading-2.6k", "reading-21k", "reading-66k",
            "update", "layers", "forty-fields", "events", "request", "all-levels", "stations",
        )
        for shape in pass_shapes:
            for who in ("w", "d", "s-place"):
                cells.append(("pass", shape, who))
        for shape in ("reading-73", "reading", "reading-500", "reading-21k", "stations"):
            cells.append(("pass", shape, "d-known"))

        few_rows = [
            ("few", "reading"), ("few", "layers"), ("few", "events"),
            ("few", "all-levels"), ("few-100", "all-levels"), ("few", "stations"),
            ("few", "forty-fields"), ("few", "reading-2.6k"), ("few", "reading-21k"),
            ("few", "reading-66k"),
        ]
        for row, shape in few_rows:
            for who in ("w", "d", "p", "s-place", "s-quotes"):
                cells.append((row, shape, who))
        for shape in ("reading", "layers", "stations", "all-levels"):
            cells.append(("few", shape, "d-known"))

        all_shapes = (
            "answer", "reading-73", "reading-200", "reading", "reading-500",
            "reading-2.6k", "reading-21k", "reading-66k",
            "update", "layers", "forty-fields", "events", "request", "all-levels", "stations",
        )
        for shape in all_shapes:
            for who in ("w", "d", "s-place", "s-quotes"):
                cells.append(("all-texts", shape, who))
        for shape in ("reading", "layers", "stations"):
            cells.append(("all-texts", shape, "p"))

        for shape in ("reading", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
            for who in ("w", "d", "s-place", "s-quotes"):
                cells.append(("all-by-table", shape, who))

        for shape in ("request", "tape-vars-2k", "tape-list-100k"):
            for who in ("w", "d", "p", "s-place", "s-quotes", "smear"):
                cells.append(("tape", shape, who))

        # Every hostile piece + ordinary baseline at 4 KB, 16 KB, and 64 KB!
        for name, entry in hmanifest.items():
            row = f"hostile-{entry['way']}"
            for who in ("w", "d", "p", "s-place", "s-quotes"):
                cells.append((row, name, who))

    elif mode == "sse2":
        for shape in ("reading-500", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
            cells.append(("rule0", shape, "s-index"))
        for shape in (
            "reading-73", "reading-200", "reading", "reading-300-sp", "reading-500",
            "reading-1k", "reading-2.6k", "reading-21k", "reading-66k",
            "layers", "all-levels", "stations",
        ):
            cells.append(("pass", shape, "d"))
        for shape in ("reading", "layers", "events", "all-levels", "stations", "reading-66k"):
            cells.append(("few", shape, "d"))
            cells.append(("few", shape, "p"))
        for shape in ("reading-73", "reading", "reading-500", "reading-66k", "layers", "stations"):
            cells.append(("all-texts", shape, "d"))
        for name, entry in hmanifest.items():
            row = f"hostile-{entry['way']}"
            cells.append((row, name, "d"))
            cells.append((row, name, "p"))
            if entry["size_tag"] == "16k":
                cells.append((row, name, "s-place"))

    elif mode == "known":
        for shape in ("reading-500", "reading-2.6k", "reading-21k", "reading-66k", "stations"):
            cells.append(("rule0", shape, "s-index"))
            cells.append(("rule0", shape, "s-index-known"))
        for shape in ("reading-73", "reading", "reading-500", "reading-2.6k", "reading-21k", "reading-66k", "layers", "stations"):
            cells.append(("pass", shape, "d"))
            cells.append(("pass", shape, "d-known"))
        for shape in ("reading", "layers", "events", "all-levels", "stations", "reading-66k"):
            cells.append(("few", shape, "d"))
            cells.append(("few", shape, "d-known"))
            cells.append(("few", shape, "p"))
        for shape in ("reading-73", "reading", "reading-500", "reading-66k", "stations"):
            cells.append(("all-texts", shape, "d"))
            cells.append(("all-texts", shape, "d-known"))
        for shape in ("request", "tape-vars-2k", "tape-list-100k"):
            cells.append(("tape", shape, "d"))
            cells.append(("tape", shape, "d-known"))
        for name, entry in hmanifest.items():
            if entry["size_tag"] == "16k":
                row = f"hostile-{entry['way']}"
                cells.append((row, name, "d"))
                cells.append((row, name, "d-known"))

    else:
        raise ValueError(f"unknown mode: {mode}")

    # Deduplicate preserving order
    seen = []
    seen_set = set()
    for item in cells:
        if item not in seen_set:
            seen_set.add(item)
            seen.append(item)
    return seen


def main():
    ap = argparse.ArgumentParser(description="Collect callgrind instruction counts for Part 1 or Part 2.")
    ap.add_argument("--part", type=int, default=1, choices=[1, 2], help="Benchmark part (1 or 2)")
    ap.add_argument("--mode", default="full", choices=["full", "sse2", "known"], help="Part 2 cell set")
    ap.add_argument("--bin", required=False, default="", help="Path to jsonspan-bench binary (with debuginfo)")
    ap.add_argument("--data", required=False, default="", help="Path to generated messages dir")
    ap.add_argument("--hostile", default="", help="Path to generated hostile fixtures dir (Part 2)")
    ap.add_argument("--tier", default="", help="Optional tier override passed to binary (e.g. sse2)")
    ap.add_argument("--out", required=False, default="", help="Output JSON path")
    ap.add_argument("--build", default="default", help="Build label (default, default-sse2, or x86-64-v3)")
    ap.add_argument("--only-check-plan", action="store_true", help="Print plan summary and exit")
    args = ap.parse_args()

    if args.part == 1:
        groups = build_groups()
        seen = []
        seen_set = set()
        for _, shape, contenders in groups:
            for row, who in contenders:
                key = (row, shape, who)
                if key not in seen_set:
                    seen_set.add(key)
                    seen.append(key)
    else:
        if not args.hostile:
            ap.error("--hostile is required for --part 2")
        seen = build_part2_callgrind_cells(args.hostile, args.mode)

    if args.only_check_plan:
        print(f"part={args.part} mode={args.mode} tier={args.tier or 'current'} cells={len(seen)}")
        return

    if not args.bin or not args.data or not args.out:
        ap.error("--bin, --data, and --out are required")

    t0 = time.monotonic()
    info = collect_machine_info(args.build, "callgrind", args.bin, args.tier)
    try:
        info["valgrind"] = subprocess.check_output(
            ["valgrind", "--version"], text=True
        ).strip()
    except Exception:
        info["valgrind"] = "unknown"

    # Also record the exact memspan tier seen INSIDE Valgrind (cpuid masks AVX-512 there).
    try:
        probe_cmd = ["valgrind", "--tool=none", "-q", args.bin, "--print-tier"]
        if args.tier:
            probe_cmd.extend(["--tier", args.tier])
        info["valgrind_memspan_tier"] = subprocess.check_output(
            probe_cmd, text=True, stderr=subprocess.DEVNULL
        ).strip()
    except Exception:
        info["valgrind_memspan_tier"] = ""

    print(
        f"[callgrind/part{args.part}/{args.build}] mode={args.mode} cells={len(seen)} "
        f"tier_under_valgrind={info['valgrind_memspan_tier']}",
        flush=True,
    )

    cells = {}
    with tempfile.TemporaryDirectory(prefix="callgrind-") as tmpdir:
        for idx, (row, shape, who) in enumerate(seen, 1):
            cg_out = os.path.join(tmpdir, f"cg_{idx}.out")
            src_dir = args.hostile if row.startswith("hostile-") else args.data
            cmd = [
                "valgrind",
                "--tool=callgrind",
                "--collect-atstart=no",
                "--toggle-collect=*measured_read_*",
                f"--callgrind-out-file={cg_out}",
                args.bin,
                "--once",
                "--row", row,
                "--shape", shape,
                "--who", who,
                "--data", src_dir,
            ]
            if args.tier:
                cmd.extend(["--tier", args.tier])
            proc = subprocess.run(cmd, capture_output=True, text=True, check=True)
            total_bytes, msgs, fold_sum = parse_once_stdout(proc.stdout)
            total_ir = parse_callgrind_summary(cg_out)
            if total_ir == 0:
                syms = ""
                try:
                    nm = subprocess.check_output(["nm", "-C", args.bin], text=True, stderr=subprocess.DEVNULL)
                    syms = "\n".join([ln for ln in nm.splitlines() if "measured_read_" in ln][:10])
                except Exception:
                    pass
                raise RuntimeError(
                    f"callgrind collected 0 Ir for {row}|{shape}|{who}! "
                    f"toggle-collect did not match.\nmatched nm symbols:\n{syms}\nstderr:\n{proc.stderr}"
                )
            top_self = parse_annotate(cg_out, inclusive=False, limit=10)
            top_incl = parse_annotate(cg_out, inclusive=True, limit=10)
            try:
                os.remove(cg_out)
            except OSError:
                pass

            ir_per_byte = total_ir / total_bytes
            key = f"{row}|{shape}|{who}"
            cells[key] = {
                "row": row,
                "shape": shape,
                "who": who,
                "msgs": msgs,
                "total_bytes": total_bytes,
                "total_ir": total_ir,
                "ir_per_byte": round(ir_per_byte, 4),
                "ir_per_msg": round(total_ir / msgs, 2),
                "sum": fold_sum,
                "top_self": top_self,
                "top_incl": top_incl,
            }

            if idx % 40 == 0 or idx == len(seen):
                elapsed = time.monotonic() - t0
                print(
                    f"[callgrind/part{args.part}/{args.build}] {idx}/{len(seen)} cells ({elapsed:.1f}s) "
                    f"last={key} {ir_per_byte:.2f} Ir/B",
                    flush=True,
                )

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    payload = {
        "part": args.part,
        "mode": args.mode,
        "tier_override": args.tier,
        "kind": "callgrind",
        "elapsed_s": round(time.monotonic() - t0, 2),
        "machine": info,
        "cells": cells,
    }
    with open(args.out, "w", encoding="utf-8") as f:
        json.dump(payload, f, indent=2)
        f.write("\n")
    print(f"Wrote {len(cells)} callgrind cells to {args.out} in {payload['elapsed_s']}s", flush=True)


if __name__ == "__main__":
    main()
