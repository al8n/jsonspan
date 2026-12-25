#!/usr/bin/env python3
"""Collect Valgrind Callgrind instruction counts for every Part 1 cell.

Counting is enabled strictly for the measured function (`--instr-atstart=no`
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
        # Match lines like:  1,234,567 (12.34%)  file:function_name [/path/to/bin]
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


def main():
    ap = argparse.ArgumentParser(description="Collect callgrind instruction counts for Part 1.")
    ap.add_argument("--bin", required=True, help="Path to jsonspan-bench binary (with debuginfo)")
    ap.add_argument("--data", required=True, help="Path to generated messages dir")
    ap.add_argument("--out", required=True, help="Output JSON path")
    ap.add_argument("--build", default="default", help="Build label (default or x86-64-v3)")
    args = ap.parse_args()

    t0 = time.monotonic()
    info = collect_machine_info(args.build, "callgrind")
    try:
        info["valgrind"] = subprocess.check_output(
            ["valgrind", "--version"], text=True
        ).strip()
    except Exception:
        info["valgrind"] = "unknown"

    groups = build_groups()
    seen = []
    seen_set = set()
    for _, shape, contenders in groups:
        for row, who in contenders:
            key = (row, shape, who)
            if key not in seen_set:
                seen_set.add(key)
                seen.append(key)

    cells = {}
    with tempfile.TemporaryDirectory(prefix="callgrind-") as tmpdir:
        for idx, (row, shape, who) in enumerate(seen, 1):
            cg_out = os.path.join(tmpdir, f"cg_{idx}.out")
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
                "--data", args.data,
            ]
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

            if idx % 30 == 0 or idx == len(seen):
                elapsed = time.monotonic() - t0
                print(
                    f"[callgrind/{args.build}] {idx}/{len(seen)} cells ({elapsed:.1f}s) "
                    f"last={key} {ir_per_byte:.2f} Ir/B",
                    flush=True,
                )

    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    payload = {
        "part": 1,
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
