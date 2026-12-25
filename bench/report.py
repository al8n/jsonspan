#!/usr/bin/env python3
"""Generate Part 1 Markdown report (`part-1.md`) and optional `questions.md` from raw CI JSON files.

Every number in the tables is computed strictly from the downloaded raw JSON files,
never averaged across jobs and never comparing across different jobs.
"""

import argparse
import glob
import json
import os
from collections import defaultdict

# Design estimates from hostile.txt (ordinary message instructions/byte ranges).
DESIGN_ESTIMATES = {
    "all-texts": "2.76-5.92 (x86/AVX2), 2.70-5.92 (NEON), median 3.35",
    "pass": "1.10-3.03 (AVX2), 0.75-2.39 (AVX-512), 1.63-3.96 (NEON), 2.38-5.75 (SSE2)",
    "few": "1.11-4.68 (AVX2 `find`), 1.65-5.81 (NEON `find`)",
}

SHAPE_ORDER = [
    "answer",
    "reading-73",
    "reading-110",
    "reading-150",
    "reading-200",
    "request",
    "reading",
    "reading-300-sp",
    "update",
    "reading-500",
    "forty-fields",
    "reading-1k",
    "layers",
    "tape-vars-2k",
    "events",
    "reading-2.6k",
    "all-levels",
    "reading-21k",
    "stations",
    "reading-66k",
    "tape-list-100k",
]


def load_raw(raw_dir: str):
    timings = []
    callgrinds = []
    for path in sorted(glob.glob(os.path.join(raw_dir, "**", "*.json"), recursive=True)):
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        kind = data.get("kind")
        data["_path"] = os.path.relpath(path, raw_dir)
        if kind == "timing":
            timings.append(data)
        elif kind == "callgrind":
            callgrinds.append(data)
    return timings, callgrinds


def lookup_cell(cells: dict, row: str, shape: str, who: str):
    """Look up a cell, falling back to shared IgnoredAny / all-texts baseline within the SAME job."""
    direct = cells.get(f"{row}|{shape}|{who}")
    if direct is not None:
        return direct
    if row == "pass" and who in ("serde_json", "sonic-rs"):
        return cells.get(f"check|{shape}|{who}")
    if row == "all-by-table" and who in ("serde_json", "sonic-rs"):
        return cells.get(f"all-texts|{shape}|{who}")
    if row == "few-100" and who in ("serde_json", "sonic-rs"):
        return cells.get(f"few|{shape}|{who}")
    return None


def fmt_ratio(a: float, b: float) -> str:
    if b <= 0:
        return "-"
    r = a / b
    mark = " (=)" if abs(r - 1.0) <= 0.03 else ""
    return f"{r:.2f}x{mark}"


def find_matching_callgrind(callgrinds: list[dict], arch: str, build: str):
    # Prefer matching arch and build; on x86_64 native, prefer x86-64-v3 callgrind.
    wanted_build = "x86-64-v3" if (arch == "x86_64" and build == "native") else "default"
    for cg in callgrinds:
        m = cg["machine"]
        if m["arch"] == arch and m["build"] == wanted_build:
            return cg
    for cg in callgrinds:
        if cg["machine"]["arch"] == arch:
            return cg
    return None


def classify_cpu(machine: dict) -> str:
    model = machine["cpu_model"]
    flags = set(machine.get("vector_features", []))
    arch = machine["arch"]
    if arch in ("aarch64", "arm64"):
        return f"{model} (ARM64/NEON)"
    has_512 = all(f in flags for f in ("avx512f", "avx512bw", "avx512vl", "avx512vbmi"))
    tier = "AVX-512" if has_512 else ("AVX2" if "avx2" in flags else "SSE2")
    return f"{model} [{tier}]"


def check_s12_cpu_coverage(timings: list[dict]) -> list[str]:
    seen_epyc_512 = False
    seen_epyc_no512 = False
    xeon_models = set()
    seen_neoverse = False

    for t in timings:
        m = t["machine"]
        model = m["cpu_model"]
        flags = set(m.get("vector_features", []))
        has_512 = all(f in flags for f in ("avx512f", "avx512bw", "avx512vl"))
        if "EPYC" in model:
            if has_512:
                seen_epyc_512 = True
            else:
                seen_epyc_no512 = True
        if "Xeon" in model:
            xeon_models.add(model)
        if "Neoverse" in model or m["arch"] in ("aarch64", "arm64"):
            if "N2" in model:
                seen_neoverse = True

    missing = []
    if not seen_epyc_512:
        missing.append("AMD EPYC with AVX-512")
    if not seen_epyc_no512:
        missing.append("AMD EPYC without AVX-512")
    if len(xeon_models) < 2:
        missing.append(f"two distinct Intel Xeons (saw {len(xeon_models)}: {sorted(xeon_models)})")
    if not seen_neoverse:
        missing.append("ARM Neoverse-N2")
    return missing


def generate_report(raw_dir: str, out_md: str, questions_out: str | None = None):
    timings, callgrinds = load_raw(raw_dir)
    if not timings:
        raise RuntimeError(f"no timing JSON files found under {raw_dir}")

    lines = []
    lines.append("# Part 1: jsonspan vs serde_json, sonic-rs and smear")
    lines.append("")
    lines.append(
        "_Generated automatically by `bench/report.py` from raw GitHub Actions artifacts. "
        "Below 3% difference, two medians count as equal (`(=)`). Every comparison stays within one job._"
    )
    lines.append("")

    # ── 1. FIRST IN FILE: every cell where jsonspan is slower than serde_json (> 3% median)
    slower_strict = []
    slower_tie = []
    rows_vs_serde = ["all-texts", "all-by-table", "all-numbers", "few", "few-100", "pass", "check"]

    for t in timings:
        m = t["machine"]
        cpu_tag = classify_cpu(m)
        cg = find_matching_callgrind(callgrinds, m["arch"], m["build"])
        cells = t["cells"]
        for row in rows_vs_serde:
            for shape in SHAPE_ORDER:
                js = lookup_cell(cells, row, shape, "jsonspan")
                sd = lookup_cell(cells, row, shape, "serde_json")
                if not js or not sd:
                    continue
                ratio = js["median_ns"] / sd["median_ns"]
                if ratio > 1.03:
                    top5 = []
                    if cg:
                        cgc = lookup_cell(cg["cells"], row, shape, "jsonspan")
                        if cgc:
                            top5 = cgc.get("top_self", [])[:5]
                    slower_strict.append((cpu_tag, m["build"], m["slot"], row, shape, js, sd, ratio, top5))
                elif ratio > 1.0:
                    slower_tie.append((cpu_tag, m["build"], m["slot"], row, shape, js, sd, ratio))

    lines.append("## 1. Rule 7 check: cells where `jsonspan` is slower than `serde_json`")
    lines.append("")
    if not slower_strict:
        lines.append("No cell has `jsonspan` slower than `serde_json` by more than 3% median.")
    else:
        by_pair = defaultdict(list)
        for item in slower_strict:
            by_pair[(item[3], item[4])].append(item)

        lines.append(
            f"**{len(by_pair)} `(row, shape)` pairs** ({len(slower_strict)} job-cells total) have `jsonspan` "
            "slower than `serde_json` (> 3% median). Summary by `(row, shape)` with worst ratio per CPU "
            "and top five self-cost Callgrind functions:"
        )
        lines.append("")
        lines.append("| Row | Shape | Bytes | Slower on (CPU / build / ratio range) | Top 5 Callgrind functions x86-64 (default) | Top 5 Callgrind functions ARM64 (default) |")
        lines.append("|---|---|---:|---|---|---|")
        cg_x86 = find_matching_callgrind(callgrinds, "x86_64", "default")
        cg_arm = find_matching_callgrind(callgrinds, "aarch64", "default")
        for (row, shape), items in sorted(by_pair.items(), key=lambda kv: (rows_vs_serde.index(kv[0][0]), SHAPE_ORDER.index(kv[0][1]))):
            b_msg = items[0][5]["bytes_per_msg"]
            by_cb = defaultdict(list)
            for cpu_tag, build, slot, _, _, _, _, ratio, _ in items:
                by_cb[(cpu_tag, build)].append(ratio)
            where = "; ".join(
                f"{c} `{b}`: {min(rs):.2f}x" if len(rs) == 1 else f"{c} `{b}`: {min(rs):.2f}–{max(rs):.2f}x ({len(rs)})"
                for (c, b), rs in sorted(by_cb.items())
            )
            def fmt_top5(cg):
                if not cg:
                    return "-"
                cgc = lookup_cell(cg["cells"], row, shape, "jsonspan")
                if not cgc:
                    return "-"
                return "; ".join(f"`{f['fn']}` ({f['pct']:.1f}%)" for f in cgc.get("top_self", [])[:5])
            lines.append(
                f"| `{row}` | `{shape}` | {b_msg:.0f} | {where} | {fmt_top5(cg_x86)} | {fmt_top5(cg_arm)} |"
            )
    if slower_tie:
        lines.append("")
        lines.append(
            f"_Note: {len(slower_tie)} additional job-cells had `1.00x < jsonspan/serde_json <= 1.03x` "
            "(counted as equal under the 3% rule)._"
        )
    lines.append("")

    # Also write questions.md if requested and rule 7 fired!
    if questions_out and slower_strict:
        q_lines = [
            "# Open questions (`spike/prototype`)",
            "",
            "## Q1. Rule 7 triggered in Part 1: cells where `jsonspan` is slower than `serde_json` (> 3%)",
            "",
            f"{len(slower_strict)} job-cells had `jsonspan` slower than `serde_json` by more than 3% median. "
            "See Section 1 of `part-1.md` for every cell and its top 5 Callgrind functions.",
            "",
            "**Summary of affected `(row, shape)` pairs:**",
            "",
        ]
        by_pair = defaultdict(list)
        for cpu_tag, build, slot, row, shape, js, sd, ratio, top5 in slower_strict:
            by_pair[(row, shape)].append((cpu_tag, build, slot, ratio, top5))
        for (row, shape), items in sorted(by_pair.items()):
            ratios = ", ".join(f"{c} {b}#{sl}: {r:.2f}x" for c, b, sl, r, _ in items)
            top5 = items[0][4]
            fns = "; ".join(f"`{f['fn']}` ({f['pct']:.1f}%)" for f in top5)
            q_lines.append(f"- **`{row}` / `{shape}`**: {ratios}")
            if fns:
                q_lines.append(f"  - Top 5 callgrind (self): {fns}")
        q_lines.extend([
            "",
            "**Options:**",
            "1. Investigate the hot functions on `feat/inline` before or alongside Part 2 mask evaluation.",
            "2. Proceed with Part 2 as planned while recording these baseline `W` hotspots for the coordinator's decision.",
            "",
            "**Implementer pick:** Option 2 (per brief: report immediately in `part-1.md` and `questions.md`, and proceed with Part 2 without waiting; do not edit `src/`).",
            "",
        ])
        with open(questions_out, "w", encoding="utf-8") as f:
            f.write("\n".join(q_lines))

    # ── 2. Machine inventory & Section 12 CPU coverage
    lines.append("## 2. Runners and hardware inventory")
    lines.append("")
    lines.append("| Role | Slot | Build | CPU Model | Arch | L2 Cache (per-core) | L3 Cache | Key Vector Features | Elapsed |")
    lines.append("|---|---|---|---|---|---|---|---|---:|")
    for t in timings:
        m = t["machine"]
        feats = " ".join(m.get("vector_features", []))
        lines.append(
            f"| timing | {m['slot']} | {m['build']} | {m['cpu_model']} | {m['arch']} | "
            f"{m.get('l2_cache', '')} ({m.get('l2_per_core', '')}) | {m.get('l3_cache', '')} | `{feats}` | {t['elapsed_s']:.0f}s |"
        )
    for cg in callgrinds:
        m = cg["machine"]
        feats = " ".join(m.get("vector_features", []))
        lines.append(
            f"| callgrind | {m['slot']} | {m['build']} | {m['cpu_model']} | {m['arch']} | "
            f"{m.get('l2_cache', '')} ({m.get('l2_per_core', '')}) | {m.get('l3_cache', '')} | `{feats}` | {cg['elapsed_s']:.0f}s |"
        )
    lines.append("")

    missing_cpus = check_s12_cpu_coverage(timings)
    if missing_cpus:
        lines.append("**Section 12 CPU coverage gaps:** " + "; ".join(missing_cpus) + ".")
    else:
        lines.append("**Section 12 CPU coverage:** All named CPU classes observed (EPYC with AVX-512, EPYC without AVX-512, >= 2 Xeon models, Neoverse-N2).")
    lines.append("")

    # ── Fairness & sonic-rs `check` notes
    lines.append("## 3. Fairness, allocations, and `sonic-rs` `check` probes")
    lines.append("")
    lines.append(
        "- **Allocations:** All contenders construct identical Rust structs (`Str<'a>(Cow<'a, str>)`, "
        "`Decimal`, `Vec` grown organically with `Vec::new()`). `--check` verified every unescaped string "
        "is `Cow::Borrowed` across all contenders. `request.query` contains `\\n`/`\\\"` escapes and allocates "
        "one `String` in `jsonspan` (`pieces()`) and an internal scratch `Vec<u8>` + `String` in `serde_json` "
        "and `sonic-rs`. In `tape`, both `jsonspan` and `smear` allocate the same `Vec<Entry>`, `String::with_capacity(len)`, "
        "`Vec<Frame>`, and `Vec<Name>`. In `check`, `jsonspan::Checked::new` uses a 128-byte stack bitset with zero "
        "heap allocation, whereas `sonic-rs` `IgnoredAny` allocates a `Vec<u8>` container stack on the heap."
    )
    probes = []
    for t in timings:
        if t.get("check_probes"):
            probes = t["check_probes"]
            break
    lines.append(
        "- **What `sonic-rs 0.5.12` leaves unchecked in `check` (`IgnoredAny` -> `skip_one(true)`):** "
        "`skip_escaped_chars` on `\\u` only checks `remain >= 6` and advances 5 bytes without validating "
        "hex digits, UTF-16 surrogate pairs, or embedded quotes/control bytes; `skip_container_checked` "
        "also enforces no nesting depth limit (heap `Vec`). Empirical `--check` probes:"
    )
    for p in probes:
        lines.append(f"  - `{p}`")
    lines.append("")

    # ── 4. Timing tables grouped by (CPU model, build), same-CPU jobs shown beside each other
    lines.append("## 4. Timing tables by CPU model and build")
    lines.append("")
    by_cpu_build = defaultdict(list)
    for t in timings:
        m = t["machine"]
        by_cpu_build[(classify_cpu(m), m["build"])].append(t)

    row_specs = [
        ("all-texts", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("all-by-table", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("all-numbers", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("few", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("few-100", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("pass", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("check", ["jsonspan", "serde_json", "sonic-rs"], "serde_json"),
        ("tape", ["jsonspan", "smear"], "smear"),
    ]

    for (cpu_tag, build), jobs in sorted(by_cpu_build.items()):
        jobs.sort(key=lambda j: j["machine"]["slot"])
        slot_list = ", ".join(f"slot {j['machine']['slot']}" for j in jobs)
        lines.append(f"### {cpu_tag} — `{build}` build ({len(jobs)} job(s): {slot_list})")
        lines.append("")

        for row, contenders, base_who in row_specs:
            # Determine shapes present for this row in job 0.
            shapes_here = [
                s for s in SHAPE_ORDER
                if lookup_cell(jobs[0]["cells"], row, s, contenders[0]) is not None
            ]
            if not shapes_here:
                continue
            lines.append(f"#### `{row}` ({cpu_tag}, `{build}`)")
            lines.append("")
            if row == "check":
                lines.append(
                    "_Note: `sonic-rs` `IgnoredAny` does not validate `\\uXXXX` hex/surrogates or depth limit (see Section 3)._"
                )
                lines.append("")

            # Show jobs with the same CPU model beside each other, never averaged.
            header = ["Shape", "Bytes"]
            align = ["---", "---:"]
            for j in jobs:
                sl = j["machine"]["slot"]
                prefix = f"S{sl} " if len(jobs) > 1 else ""
                for w in contenders:
                    header.append(f"{prefix}{w} ns (Q1-Q3)")
                    align.append("---:")
                    header.append(f"{prefix}{w} GB/s")
                    align.append("---:")
                    if w != base_who:
                        header.append(f"{prefix}{w}/{base_who}")
                        align.append("---:")
            lines.append("| " + " | ".join(header) + " |")
            lines.append("| " + " | ".join(align) + " |")

            for shape in shapes_here:
                c0 = lookup_cell(jobs[0]["cells"], row, shape, contenders[0])
                row_cells = [f"`{shape}`", f"{c0['bytes_per_msg']:.0f}"]
                for j in jobs:
                    base = lookup_cell(j["cells"], row, shape, base_who)
                    for w in contenders:
                        c = lookup_cell(j["cells"], row, shape, w)
                        if c is None:
                            row_cells.extend(["-", "-"])
                            if w != base_who:
                                row_cells.append("-")
                            continue
                        row_cells.append(f"{c['median_ns']:.1f} ({c['q1_ns']:.1f}-{c['q3_ns']:.1f})")
                        row_cells.append(f"{c['gb_per_s']:.2f}")
                        if w != base_who:
                            row_cells.append(fmt_ratio(c["median_ns"], base["median_ns"]) if base else "-")
                lines.append("| " + " | ".join(row_cells) + " |")
            lines.append("")

    # ── 5. Callgrind instructions per byte vs design estimates
    lines.append("## 5. Instruction counts (`callgrind`, Ir/byte) vs design estimates")
    lines.append("")
    lines.append(
        "Design estimates (`shapes.txt`, `hostile.txt`): full read **2.7–5.9 Ir/byte** (median 3.35); "
        "`pass` **1.10–3.03** (AVX2), **1.63–3.96** (NEON); `find` **1.11–4.68** (AVX2), **1.65–5.81** (NEON). "
        "Note: Part 1 measures `W` (existing `jsonspan` without Part 2 SIMD masks for passing over); "
        "Valgrind runs without AVX-512 (so x86-64 counts reflect AVX2/SSE2)."
    )
    lines.append("")
    for cg in callgrinds:
        m = cg["machine"]
        lines.append(f"### Callgrind: `{m['arch']}` — `{m['build']}` build ({m['cpu_model']}, {m.get('valgrind', '')})")
        lines.append("")
        for row, contenders, base_who in row_specs:
            shapes_here = [
                s for s in SHAPE_ORDER
                if lookup_cell(cg["cells"], row, s, contenders[0]) is not None
            ]
            if not shapes_here:
                continue
            lines.append(f"#### `{row}` Ir/byte (`{m['arch']}`, `{m['build']}`)")
            lines.append("")
            hdr = ["Shape", "Bytes/msg"] + [f"{w} Ir/B" for w in contenders] + [
                f"{w}/{base_who} Ir" for w in contenders if w != base_who
            ]
            aln = ["---", "---:"] + ["---:"] * (len(hdr) - 2)
            lines.append("| " + " | ".join(hdr) + " |")
            lines.append("| " + " | ".join(aln) + " |")
            for shape in shapes_here:
                c0 = lookup_cell(cg["cells"], row, shape, contenders[0])
                b_msg = c0["total_bytes"] / c0["msgs"]
                base = lookup_cell(cg["cells"], row, shape, base_who)
                vals = [f"`{shape}`", f"{b_msg:.0f}"]
                for w in contenders:
                    c = lookup_cell(cg["cells"], row, shape, w)
                    vals.append(f"{c['ir_per_byte']:.2f}" if c else "-")
                for w in contenders:
                    if w == base_who:
                        continue
                    c = lookup_cell(cg["cells"], row, shape, w)
                    vals.append(fmt_ratio(c["ir_per_byte"], base["ir_per_byte"]) if (c and base) else "-")
                lines.append("| " + " | ".join(vals) + " |")
            lines.append("")

    # ── 6. Clock vs instruction-count disagreements
    lines.append("## 6. Disagreements between instruction counts and wall clock")
    lines.append("")
    lines.append(
        "Every cell where one contender has **fewer instructions** (> 3% lower Ir/byte on matching arch/build) "
        "yet **more time** (> 3% higher median ns/msg) than its paired opponent in the same job:"
    )
    lines.append("")
    disagreements = []
    pairs_to_check = [
        ("all-texts", "jsonspan", "serde_json"),
        ("all-texts", "jsonspan", "sonic-rs"),
        ("all-by-table", "jsonspan", "serde_json"),
        ("all-by-table", "jsonspan", "sonic-rs"),
        ("all-numbers", "jsonspan", "serde_json"),
        ("all-numbers", "jsonspan", "sonic-rs"),
        ("few", "jsonspan", "serde_json"),
        ("few", "jsonspan", "sonic-rs"),
        ("pass", "jsonspan", "serde_json"),
        ("pass", "jsonspan", "sonic-rs"),
        ("check", "jsonspan", "serde_json"),
        ("check", "jsonspan", "sonic-rs"),
        ("tape", "jsonspan", "smear"),
    ]
    for t in timings:
        m = t["machine"]
        cg = find_matching_callgrind(callgrinds, m["arch"], m["build"])
        if not cg:
            continue
        cpu_tag = classify_cpu(m)
        for row, a, b in pairs_to_check:
            for shape in SHAPE_ORDER:
                ta = lookup_cell(t["cells"], row, shape, a)
                tb = lookup_cell(t["cells"], row, shape, b)
                ca = lookup_cell(cg["cells"], row, shape, a)
                cb = lookup_cell(cg["cells"], row, shape, b)
                if not (ta and tb and ca and cb):
                    continue
                t_ratio = ta["median_ns"] / tb["median_ns"]
                i_ratio = ca["ir_per_byte"] / cb["ir_per_byte"]
                if (i_ratio < 0.97 and t_ratio > 1.03) or (i_ratio > 1.03 and t_ratio < 0.97):
                    disagreements.append((cpu_tag, m["build"], m["slot"], row, shape, a, b, i_ratio, t_ratio, ca["ir_per_byte"], cb["ir_per_byte"], ta["median_ns"], tb["median_ns"]))

    if not disagreements:
        lines.append("None observed (> 3% opposite direction between Ir/byte and wall-clock median).")
    else:
        lines.append("| CPU | Build | Slot | Row | Shape | Pair (A vs B) | A Ir/B | B Ir/B | Ir ratio | A ns | B ns | Time ratio |")
        lines.append("|---|---|---|---|---|---|---:|---:|---:|---:|---:|---:|")
        for cpu_tag, build, slot, row, shape, a, b, ir, tr, a_ir, b_ir, a_ns, b_ns in disagreements:
            lines.append(
                f"| {cpu_tag} | {build} | {slot} | `{row}` | `{shape}` | `{a}` vs `{b}` | "
                f"{a_ir:.2f} | {b_ir:.2f} | {ir:.2f}x | {a_ns:.1f} | {b_ns:.1f} | {tr:.2f}x |"
            )
    lines.append("")

    os.makedirs(os.path.dirname(os.path.abspath(out_md)), exist_ok=True)
    with open(out_md, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"Wrote report to {out_md} ({len(timings)} timing files, {len(callgrinds)} callgrind files, {len(slower_strict)} rule-7 hits, {len(disagreements)} clock-vs-count disagreements)")


def main():
    ap = argparse.ArgumentParser(description="Generate Part 1 Markdown report from raw CI artifacts.")
    ap.add_argument("--raw", required=True, help="Directory containing downloaded raw JSON artifacts")
    ap.add_argument("--out", required=True, help="Output Markdown path (e.g. part-1.md)")
    ap.add_argument("--questions-out", default=None, help="Optional questions.md path when Rule 7 fires")
    args = ap.parse_args()
    generate_report(args.raw, args.out, args.questions_out)


if __name__ == "__main__":
    main()
