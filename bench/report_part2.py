#!/usr/bin/env python3
"""Generate Part 2 Markdown report strictly from downloaded CI raw artifacts.

Produces one table per rule from Rule 0 to Rule 6 (plus R18 dispatch cost and
SSE2/AVX2/AVX-512/NEON disassembly of one 64-byte look) with NOTHING decided.
Same-CPU jobs are shown beside each other and never averaged; comparisons never
cross jobs.
"""

import argparse
import glob
import json
import math
import os
import re
from collections import defaultdict


def load_all(raw_dir: str):
    timings = []
    callgrinds = []
    disasms = {}
    check_logs = {}

    for path in sorted(glob.glob(os.path.join(raw_dir, "**", "*.json"), recursive=True)):
        try:
            with open(path, "r", encoding="utf-8") as f:
                data = json.load(f)
        except Exception:
            continue
        if not isinstance(data, dict):
            continue
        kind = data.get("kind")
        if kind == "timing" and data.get("part") == 2:
            data["_path"] = path
            timings.append(data)
        elif kind == "callgrind" and data.get("part") == 2:
            data["_path"] = path
            callgrinds.append(data)
        elif "tier" in data and "functions" in data:
            disasms[data["tier"]] = data

    for path in sorted(glob.glob(os.path.join(raw_dir, "**", "check-*.txt"), recursive=True)):
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            check_logs[os.path.basename(path)] = f.read().strip()

    return timings, callgrinds, disasms, check_logs


def fmt_num(v, prec=1):
    if v is None:
        return "—"
    return f"{v:.{prec}f}"


def fmt_ratio(a, b):
    if a is None or b is None or b <= 0:
        return "—"
    return f"{a / b:.2f}x"


def cpu_key(machine: dict) -> str:
    model = machine.get("cpu_model", "unknown")
    feats = set(machine.get("vector_features", []))
    if "avx512f" in feats:
        tag = "AVX-512"
    elif "avx2" in feats:
        tag = "AVX2"
    elif "asimd" in feats or "neon" in feats or machine.get("arch") == "aarch64":
        tag = "NEON"
    else:
        tag = "SSE2"
    return f"{model} [{tag}]"


def slot_sort_key(d: dict):
    s = str(d["machine"].get("slot", "0"))
    m = re.search(r"(\d+)", s)
    return (cpu_key(d["machine"]), d["machine"].get("build", ""), int(m.group(1)) if m else 0, s)


def get_cell(run: dict, row: str, shape: str, who: str):
    return run["cells"].get(f"{row}|{shape}|{who}")


def get_cg(cg: dict | None, row: str, shape: str, who: str):
    if cg is None:
        return None
    return cg["cells"].get(f"{row}|{shape}|{who}")


def find_callgrinds(callgrinds: list[dict]):
    by_tag = {}
    for cg in callgrinds:
        arch = cg["machine"].get("arch", "")
        build = cg["machine"].get("build", "")
        mode = cg.get("mode", "")
        if arch == "aarch64":
            by_tag["neon"] = cg
        elif mode == "sse2" or "sse2" in build:
            by_tag["sse2"] = cg
        elif mode == "known" or "v3" in build:
            by_tag["avx2-known"] = cg
        else:
            by_tag["avx2"] = cg
    return by_tag


def render_report(raw_dir: str, notes_path: str = "") -> str:
    timings, callgrinds, disasms, check_logs = load_all(raw_dir)
    timings.sort(key=slot_sort_key)
    cgs = find_callgrinds(callgrinds)

    # Group timing runs by (cpu_key, build) preserving individual slots (NEVER averaging!)
    by_cpu_build = defaultdict(list)
    for t in timings:
        by_cpu_build[(cpu_key(t["machine"]), t["machine"]["build"])].append(t)

    out = []
    w = out.append

    w("# Prototype Part 2: SIMD Masks (`D`, `P`, `S`, `D-known`) vs `W`")
    w("")
    w("Generated strictly by `bench/report_part2.py` from raw CI artifacts. Same-CPU jobs are shown beside each other and never averaged; ratios are computed strictly within the same job and interleaved process round. Differences within ±3% count as equal. **No Section 12 decision rules are applied here.**")
    w("")

    # ── Inventory
    w("## 0. Hardware, Build, and Verification Inventory")
    w("")
    w("| Slot | Build | CPU model | Arch | MHz | L2 (per-core) | `memspan` tier | Cells | Elapsed (s) |")
    w("|---|---|---|---|---:|---|---|---:|---:|")
    for t in timings:
        m = t["machine"]
        l2 = m.get("l2_per_core") or m.get("l2_cache") or "—"
        mhz = f"{m.get('cpu_mhz', 0):.0f}" if m.get("cpu_mhz", 0) > 0 else "—"
        w(
            f"| {m.get('slot')} | `{m.get('build')}` | {cpu_key(m)} | {m.get('arch')} | {mhz} | {l2} | "
            f"`{m.get('memspan_tier', '')}` | {len(t['cells'])} | {t.get('elapsed_s', 0):.1f} |"
        )
    w("")

    if callgrinds:
        w("### Callgrind jobs")
        w("")
        w("| Tag | Build | Mode | CPU model | Arch | Valgrind | Tier under Valgrind | Cells | Elapsed (s) |")
        w("|---|---|---|---|---|---|---|---:|---:|")
        for tag in ("avx2", "sse2", "avx2-known", "neon"):
            cg = cgs.get(tag)
            if not cg:
                continue
            m = cg["machine"]
            w(
                f"| `{tag}` | `{m.get('build')}` | `{cg.get('mode')}` | {m.get('cpu_model')} | "
                f"{m.get('arch')} | `{m.get('valgrind', '')}` | `{m.get('valgrind_memspan_tier', '')}` | "
                f"{len(cg['cells'])} | {cg.get('elapsed_s', 0):.1f} |"
            )
        w("")

    # ── Rule 0
    w("## Rule 0: `S`'s Index Pass Alone (Per 64-Byte Block)")
    w("")
    w("`al8n/jsonspan` is public, so no private external scanner was imported into the public CI job. Per the brief (Section 2, item 6), `S`'s own index pass (`s-index` with runtime tier and `s-index-known` with `Tier::baseline()`) is reported here in `ns/block`, `GB/s`, Callgrind `Ir/block`, and estimated `cycles/block` (computed from reported nominal CPU MHz where available; on virtualized cloud CPUs without stable MHz reporting, `ns/block` and `GB/s` are primary).")
    w("")
    r0_shapes = ["reading-500", "reading-2.6k", "reading-21k", "reading-66k", "stations"]

    # Callgrind Rule 0 table
    w("### Rule 0 — Callgrind `Ir/block` (64 bytes per block)")
    w("")
    w("| Shape | Avg B | Blocks | AVX2 `s-index` Ir/blk | AVX2 `s-index-known` (v3) Ir/blk | SSE2 `s-index` Ir/blk | NEON `s-index` Ir/blk |")
    w("|---|---:|---:|---:|---:|---:|---:|")
    for sh in r0_shapes:
        c_avx = get_cg(cgs.get("avx2"), "rule0", sh, "s-index")
        c_v3 = get_cg(cgs.get("avx2-known"), "rule0", sh, "s-index-known")
        c_sse = get_cg(cgs.get("sse2"), "rule0", sh, "s-index")
        c_neo = get_cg(cgs.get("neon"), "rule0", sh, "s-index")
        ref = c_avx or c_neo or c_sse
        if not ref:
            continue
        avg_b = ref["total_bytes"] / ref["msgs"]
        blks = math.ceil(avg_b / 64.0)
        def ir_blk(c):
            if not c:
                return "—"
            tot_blks = c["msgs"] * math.ceil((c["total_bytes"] / c["msgs"]) / 64.0)
            return f"{c['total_ir'] / tot_blks:.1f}"
        w(f"| `{sh}` | {avg_b:.0f} | {blks} | {ir_blk(c_avx)} | {ir_blk(c_v3)} | {ir_blk(c_sse)} | {ir_blk(c_neo)} |")
    w("")

    # Wall time Rule 0 per CPU/build
    w("### Rule 0 — Wall Time (`ns/block`, `GB/s`, and Nominal-MHz `cycles/block`)")
    w("")
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"#### {ck} — `{build}`")
        w("")
        hdr = "| Shape | Avg B | Blks |"
        sep = "|---|---:|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `s-index` ns/blk (GB/s, ~cyc) | s{sl} `s-index-known` ns/blk (GB/s, ~cyc) |"
            sep += "---:|---:|"
        w(hdr)
        w(sep)
        for sh in r0_shapes:
            ref_c = get_cell(runs[0], "rule0", sh, "s-index")
            if not ref_c:
                continue
            avg_b = ref_c["bytes_per_msg"]
            blks = math.ceil(avg_b / 64.0)
            row_s = f"| `{sh}` | {avg_b:.0f} | {blks} |"
            for r in runs:
                mhz = r["machine"].get("cpu_mhz", 0.0)
                for who in ("s-index", "s-index-known"):
                    c = get_cell(r, "rule0", sh, who)
                    if not c:
                        row_s += " — |"
                    else:
                        ns_blk = c["median_ns"] / blks
                        gbs = c["gb_per_s"]
                        cyc = f"{ns_blk * mhz / 1000.0:.1f}" if mhz > 0 else "n/a"
                        row_s += f" {ns_blk:.2f} ({gbs:.2f}, {cyc}) |"
            w(row_s)
        w("")

    # ── Rule 1
    w("## Rule 1: Stored Index (`S-place`, `S-quotes`) vs `D`")
    w("")
    w("Ratios `< 1.00x` mean `S` took less time than `D` in the same job (`<= 0.90x` is >= 10% faster; `<= 0.95x` is >= 5% faster). Same-CPU jobs are shown side by side.")
    w("")

    # Quick descriptive summary of any cells where S <= 0.95x of D
    s_wins_10 = []
    s_wins_05 = []
    for t in timings:
        m = t["machine"]
        for key, cell in t["cells"].items():
            row, shape, who = cell["row"], cell["shape"], cell["who"]
            if who not in ("s-place", "s-quotes"):
                continue
            if row.startswith("hostile-"):
                continue
            d_cell = get_cell(t, row, shape, "d")
            if not d_cell or d_cell["median_ns"] <= 0:
                continue
            ratio = cell["median_ns"] / d_cell["median_ns"]
            rec = (cpu_key(m), m["build"], m["slot"], row, shape, who, cell["bytes_per_msg"], d_cell["median_ns"], cell["median_ns"], ratio)
            if ratio <= 0.90:
                s_wins_10.append(rec)
            elif ratio <= 0.95:
                s_wins_05.append(rec)

    w(f"Descriptive scan across all non-hostile cells: **{len(s_wins_10)}** job-cells with `S <= 0.90x D` (>=10% faster), **{len(s_wins_05)}** additional job-cells with `0.90x < S <= 0.95x D` (5–10% faster).")
    w("")
    if s_wins_10 or s_wins_05:
        w("| CPU | Build | Slot | Row | Shape | Bytes | Variant | `D` ns | `S` ns | `S/D` |")
        w("|---|---|---|---|---|---:|---|---:|---:|---:|")
        for rec in sorted(s_wins_10 + s_wins_05, key=lambda x: (x[9], x[0], x[3], x[4]))[:60]:
            ck, bld, sl, row, sh, who, b, dns, sns, rat = rec
            w(f"| {ck} | `{bld}` | {sl} | `{row}` | `{sh}` | {b:.0f} | `{who}` | {dns:.1f} | {sns:.1f} | **{rat:.2f}x** |")
        w("")

    r1_rows = [
        ("all-texts", ["answer", "reading-73", "reading", "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k", "update", "layers", "forty-fields", "events", "request", "all-levels", "stations"]),
        ("all-by-table", ["reading-73", "reading", "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k", "stations"]),
        ("all-numbers", ["reading", "reading-2.6k", "reading-66k"]),
        ("few", ["answer", "reading", "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k", "update", "layers", "forty-fields", "events", "request", "all-levels", "stations"]),
        ("few-100", ["all-levels"]),
        ("pass", ["answer", "reading-73", "reading-200", "reading", "reading-300-sp", "reading-500", "reading-1k", "reading-2.6k", "reading-21k", "reading-66k", "update", "layers", "forty-fields", "events", "request", "all-levels", "stations"]),
        ("tape", ["request", "tape-vars-2k", "tape-list-100k"]),
    ]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"### Rule 1 — {ck} (`{build}`)")
        w("")
        hdr = "| Row | Shape | Bytes |"
        sep = "|---|---|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `D` ns | s{sl} `S-pl/D` | s{sl} `S-qt/D` |"
            sep += "---:|---:|---:|"
        w(hdr)
        w(sep)
        for row, shapes in r1_rows:
            for sh in shapes:
                ref_d = get_cell(runs[0], row, sh, "d")
                if not ref_d:
                    continue
                b = ref_d["bytes_per_msg"]
                line = f"| `{row}` | `{sh}` | {b:.0f} |"
                for r in runs:
                    cd = get_cell(r, row, sh, "d")
                    csp = get_cell(r, row, sh, "s-place")
                    csq = get_cell(r, row, sh, "s-quotes")
                    dns = fmt_num(cd["median_ns"]) if cd else "—"
                    r_sp = fmt_ratio(csp["median_ns"], cd["median_ns"]) if (csp and cd) else "—"
                    r_sq = fmt_ratio(csq["median_ns"], cd["median_ns"]) if (csq and cd) else "—"
                    line += f" {dns} | {r_sp} | {r_sq} |"
                w(line)
        w("")

    # ── Rule 2
    w("## Rule 2: 73 to 500 Bytes (`D` and `D-known` vs `W`)")
    w("")
    w("In `default` builds on x86-64, `D-known` uses `Tier::baseline()` = **SSE2**; in `native` builds, `D-known` uses the machine's native tier without runtime dispatch. Ratios `> 1.03x` mean slower than `W`.")
    w("")
    r2_shapes = ["answer", "reading-73", "reading-110", "reading-150", "reading-200", "reading", "reading-300-sp", "reading-500"]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"### Rule 2 — {ck} (`{build}`)")
        w("")
        hdr = "| Row | Shape | Bytes |"
        sep = "|---|---|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `W` ns | s{sl} `D` ns (`D/W`) | s{sl} `D-kn` ns (`Dk/W`) |"
            sep += "---:|---:|---:|"
        w(hdr)
        w(sep)
        for row in ("all-texts", "few", "pass"):
            for sh in r2_shapes:
                ref_w = get_cell(runs[0], row, sh, "w")
                if not ref_w:
                    continue
                b = ref_w["bytes_per_msg"]
                line = f"| `{row}` | `{sh}` | {b:.0f} |"
                for r in runs:
                    cw = get_cell(r, row, sh, "w")
                    cd = get_cell(r, row, sh, "d")
                    cdk = get_cell(r, row, sh, "d-known")
                    ws = fmt_num(cw["median_ns"]) if cw else "—"
                    ds = f"{cd['median_ns']:.1f} ({fmt_ratio(cd['median_ns'], cw['median_ns'])})" if (cd and cw) else "—"
                    dks = f"{cdk['median_ns']:.1f} ({fmt_ratio(cdk['median_ns'], cw['median_ns'])})" if (cdk and cw) else "—"
                    line += f" {ws} | {ds} | {dks} |"
                w(line)
        w("")

    # ── Rule 3
    w("## Rule 3: `pass` Over >= 256 Bytes of Ordinary Messages (`D` and SSE2 vs `W`)")
    w("")
    w("Target threshold referenced in Section 12: `<= 0.75x` of `W` (byte walk). On x86-64 `default`, `D-known` is **SSE2**; `D` is runtime AVX2 or AVX-512.")
    w("")
    r3_shapes = [
        "reading", "reading-300-sp", "reading-500", "reading-1k", "reading-2.6k",
        "reading-21k", "reading-66k", "update", "layers", "forty-fields",
        "events", "request", "all-levels", "stations",
    ]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"### Rule 3 — {ck} (`{build}`)")
        w("")
        hdr = "| Shape | Bytes |"
        sep = "|---|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `W` ns (GB/s) | s{sl} `D` ns (`D/W`) | s{sl} `D-kn` ns (`Dk/W`) | s{sl} `S-pl` (`S/W`) |"
            sep += "---:|---:|---:|---:|"
        w(hdr)
        w(sep)
        for sh in r3_shapes:
            ref_w = get_cell(runs[0], "pass", sh, "w")
            if not ref_w:
                continue
            b = ref_w["bytes_per_msg"]
            line = f"| `{sh}` | {b:.0f} |"
            for r in runs:
                cw = get_cell(r, "pass", sh, "w")
                cd = get_cell(r, "pass", sh, "d")
                cdk = get_cell(r, "pass", sh, "d-known")
                csp = get_cell(r, "pass", sh, "s-place")
                ws = f"{cw['median_ns']:.1f} ({cw['gb_per_s']:.2f})" if cw else "—"
                ds = f"{cd['median_ns']:.1f} ({fmt_ratio(cd['median_ns'], cw['median_ns'])})" if (cd and cw) else "—"
                dks = f"{cdk['median_ns']:.1f} ({fmt_ratio(cdk['median_ns'], cw['median_ns'])})" if (cdk and cw) else "—"
                sps = f"{fmt_ratio(csp['median_ns'], cw['median_ns'])}" if (csp and cw) else "—"
                line += f" {ws} | {ds} | {dks} | {sps} |"
            w(line)
        w("")

    # Callgrind Rule 3 table
    w("### Rule 3 — Callgrind `Ir/B` on `pass` (>= 256 B)")
    w("")
    w("| Shape | `W` Ir/B | AVX2 `D` Ir/B (`D/W`) | SSE2 `D` Ir/B (`D/W`) | NEON `D` Ir/B (`D/W`) | AVX2 `S-pl` Ir/B |")
    w("|---|---:|---:|---:|---:|---:|")
    for sh in r3_shapes:
        cw = get_cg(cgs.get("avx2"), "pass", sh, "w")
        ca = get_cg(cgs.get("avx2"), "pass", sh, "d")
        cs = get_cg(cgs.get("sse2"), "pass", sh, "d")
        cn = get_cg(cgs.get("neon"), "pass", sh, "d")
        cwn = get_cg(cgs.get("neon"), "pass", sh, "w")
        csp = get_cg(cgs.get("avx2"), "pass", sh, "s-place")
        w_ir = fmt_num(cw["ir_per_byte"], 2) if cw else "—"
        a_s = f"{ca['ir_per_byte']:.2f} ({fmt_ratio(ca['ir_per_byte'], cw['ir_per_byte'])})" if (ca and cw) else "—"
        s_s = f"{cs['ir_per_byte']:.2f} ({fmt_ratio(cs['ir_per_byte'], cw['ir_per_byte'])})" if (cs and cw) else "—"
        n_s = f"{cn['ir_per_byte']:.2f} ({fmt_ratio(cn['ir_per_byte'], cwn['ir_per_byte'])})" if (cn and cwn) else "—"
        sp_s = fmt_num(csp["ir_per_byte"], 2) if csp else "—"
        w(f"| `{sh}` | {w_ir} | {a_s} | {s_s} | {n_s} | {sp_s} |")
    w("")

    # ── Rule 4
    w("## Rule 4: Kept Words (`D` vs `P`)")
    w("")
    w("Ratios `< 1.00x` mean `D` (kept words) took less time than `P` (no kept words). See also Rule 6 below for `D` vs `P` Callgrind counts on the hostile set.")
    w("")
    r4_pairs = [
        ("few", "stations"), ("few", "layers"), ("few", "events"), ("few", "all-levels"),
        ("few-100", "all-levels"), ("few", "reading"), ("few", "reading-2.6k"), ("few", "reading-66k"),
        ("all-texts", "stations"), ("all-texts", "layers"), ("all-texts", "reading"),
        ("tape", "request"), ("tape", "tape-vars-2k"), ("tape", "tape-list-100k"),
        ("hostile-list-pass", "list-pass-arr0-16k"),
        ("hostile-list-one-field", "list-field-arr0-16k"),
        ("hostile-list-early", "list-early-deep-16k"),
    ]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"### Rule 4 — {ck} (`{build}`)")
        w("")
        hdr = "| Row | Shape | Bytes |"
        sep = "|---|---|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `D` ns | s{sl} `P` ns | s{sl} `D/P` |"
            sep += "---:|---:|---:|"
        w(hdr)
        w(sep)
        for row, sh in r4_pairs:
            ref_d = get_cell(runs[0], row, sh, "d")
            if not ref_d:
                continue
            b = ref_d["bytes_per_msg"]
            line = f"| `{row}` | `{sh}` | {b:.0f} |"
            for r in runs:
                cd = get_cell(r, row, sh, "d")
                cp = get_cell(r, row, sh, "p")
                line += f" {fmt_num(cd['median_ns']) if cd else '—'} | {fmt_num(cp['median_ns']) if cp else '—'} | {fmt_ratio(cd['median_ns'], cp['median_ns']) if (cd and cp) else '—'} |"
            w(line)
        w("")

    # ── Rule 5
    w("## Rule 5: `tape` (`W`, `D`, `P`, `D-known`, `S-place`, `S-quotes`) vs `smear`")
    w("")
    w("Ratios `< 1.00x` mean the jsonspan variant took less time than `smear`'s `graphql_proto::json::read(text, 64)`.")
    w("")
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"### Rule 5 — {ck} (`{build}`)")
        w("")
        for sh in ("request", "tape-vars-2k", "tape-list-100k"):
            w(f"**`{sh}`**")
            w("")
            w("| Slot | `smear` ns (GB/s) | `W` ns (`W/sm`) | `D` ns (`D/sm`) | `P` ns (`P/sm`) | `D-kn` ns (`Dk/sm`) | `S-pl` ns (`Spl/sm`) | `S-qt` ns (`Sqt/sm`) |")
            w("|---|---:|---:|---:|---:|---:|---:|---:|")
            for r in runs:
                sl = r["machine"]["slot"]
                csm = get_cell(r, "tape", sh, "smear")
                if not csm:
                    continue
                sm_ns = csm["median_ns"]
                cols = [f"{sm_ns:.1f} ({csm['gb_per_s']:.2f})"]
                for who in ("w", "d", "p", "d-known", "s-place", "s-quotes"):
                    c = get_cell(r, "tape", sh, who)
                    cols.append(f"{c['median_ns']:.1f} ({fmt_ratio(c['median_ns'], sm_ns)})" if c else "—")
                w(f"| s{sl} | " + " | ".join(cols) + " |")
            w("")

    w("### Rule 5 — Callgrind `Ir/B` on `tape`")
    w("")
    w("| Tier | Shape | `smear` | `W` (`W/sm`) | `D` (`D/sm`) | `P` (`P/sm`) | `S-pl` (`Spl/sm`) | `S-qt` (`Sqt/sm`) |")
    w("|---|---|---:|---:|---:|---:|---:|---:|")
    for tag in ("avx2", "neon"):
        cg = cgs.get(tag)
        if not cg:
            continue
        for sh in ("request", "tape-vars-2k", "tape-list-100k"):
            csm = get_cg(cg, "tape", sh, "smear")
            if not csm:
                continue
            sm = csm["ir_per_byte"]
            cols = [f"{sm:.2f}"]
            for who in ("w", "d", "p", "s-place", "s-quotes"):
                c = get_cg(cg, "tape", sh, who)
                cols.append(f"{c['ir_per_byte']:.2f} ({fmt_ratio(c['ir_per_byte'], sm)})" if c else "—")
            w(f"| `{tag}` | `{sh}` | " + " | ".join(cols) + " |")
    w("")

    # ── Rule 6
    w("## Rule 6: Hostile Set (4 KB, 16 KB, 64 KB) — Instructions & Wall Times")
    w("")
    w("Primary Rule 6 metric is **instructions per byte** (`Ir/B`) from Callgrind, compared against:")
    w("1. `ord-{4k,16k,64k}` (`hostile-all-read` on an ordinary weather-readings message of the same length read in full; reference limit: `10x`).")
    w("2. `W` (byte-by-byte walk) on the exact same hostile message (reference limit: `2.0x`).")
    w("")

    # Collect all hostile fixture keys from AVX2/NEON callgrind
    hostile_rows = []
    ref_cg = cgs.get("avx2") or cgs.get("neon")
    if ref_cg:
        seen_hs = set()
        for cell in ref_cg["cells"].values():
            if cell["row"].startswith("hostile-"):
                pair = (cell["row"], cell["shape"])
                if pair not in seen_hs:
                    seen_hs.add(pair)
                    hostile_rows.append(pair)
        hostile_rows.sort(key=lambda x: (x[0], x[1].rsplit("-", 1)[0], {"4k": 0, "16k": 1, "64k": 2}.get(x[1].rsplit("-", 1)[-1], 9)))

    # 6a. Summary worst-case table per (tier, way of reading)
    w("### Rule 6a — Summary of Worst Hostile Ratios by Tier and Way of Reading")
    w("")
    w("| Tier | Way | Ordinary `all-read` Ir/B (4k/16k/64k) | Worst `D` Ir/B (`×ord`, `×W`) | Worst `D` fixture | Worst `P` Ir/B (`×ord`, `×W`) | Worst `P` fixture | Worst `S-pl` Ir/B (`×ord`, `×W`) |")
    w("|---|---|---|---:|---|---:|---|---:|")
    ways = [
        "hostile-all-read",
        "hostile-pass-once",
        "hostile-find-nothing",
        "hostile-list-pass",
        "hostile-list-one-field",
        "hostile-list-early",
    ]
    for tier_tag in ("avx2", "sse2", "neon"):
        cg = cgs.get(tier_tag)
        w_cg = cgs.get("neon") if tier_tag == "neon" else cgs.get("avx2")
        if not cg or not w_cg:
            continue
        ord_d = {}
        for sz in ("4k", "16k", "64k"):
            c_ord = get_cg(cg, "hostile-all-read", f"ord-{sz}", "d") or get_cg(w_cg, "hostile-all-read", f"ord-{sz}", "w")
            if c_ord:
                ord_d[sz] = c_ord["ir_per_byte"]
        ord_str = " / ".join(f"{ord_d.get(sz, 0):.2f}" for sz in ("4k", "16k", "64k"))

        for way in ways:
            best = {}
            for who in ("d", "p", "s-place"):
                top = None
                for row, sh in hostile_rows:
                    if row != way or sh.startswith("ord-"):
                        continue
                    sz = sh.rsplit("-", 1)[-1]
                    c = get_cg(cg, row, sh, who)
                    cw = get_cg(w_cg, row, sh, "w")
                    if not c or not cw or sz not in ord_d:
                        continue
                    x_ord = c["ir_per_byte"] / ord_d[sz]
                    x_w = c["ir_per_byte"] / cw["ir_per_byte"]
                    cand = (x_ord, c["ir_per_byte"], x_w, sh)
                    if top is None or cand[0] > top[0]:
                        top = cand
                best[who] = top

            def fmt_top(t):
                if t is None:
                    return "—", "—"
                return f"{t[1]:.2f} ({t[0]:.2f}x, {t[2]:.2f}x)", f"`{t[3]}`"

            ds, df = fmt_top(best["d"])
            ps, pf = fmt_top(best["p"])
            ss, _ = fmt_top(best["s-place"])
            w(f"| `{tier_tag}` | `{way}` | {ord_str} | {ds} | {df} | {ps} | {pf} | {ss} |")
    w("")

    # 6b. Full hostile Callgrind table (every piece × 4k/16k/64k × AVX2/SSE2/NEON)
    for tier_tag in ("avx2", "sse2", "neon"):
        cg = cgs.get(tier_tag)
        w_cg = cgs.get("neon") if tier_tag == "neon" else cgs.get("avx2")
        if not cg or not w_cg:
            continue
        ord_base = {}
        for sz in ("4k", "16k", "64k"):
            c_ord = get_cg(cg, "hostile-all-read", f"ord-{sz}", "d") or get_cg(w_cg, "hostile-all-read", f"ord-{sz}", "w")
            if c_ord:
                ord_base[sz] = c_ord["ir_per_byte"]

        w(f"### Rule 6b — Full Hostile Callgrind Table (`{tier_tag}`)")
        w("")
        w("| Way | Fixture | Bytes | `W` Ir/B | `D` Ir/B (`×ord`, `D/W`) | `P` Ir/B (`×ord`, `P/W`) | `S-pl` Ir/B (`×ord`, `S/W`) | `S-qt` Ir/B (`×ord`) |")
        w("|---|---|---:|---:|---:|---:|---:|---:|")
        for row, sh in hostile_rows:
            sz = sh.rsplit("-", 1)[-1]
            ob = ord_base.get(sz)
            cw = get_cg(w_cg, row, sh, "w")
            cd = get_cg(cg, row, sh, "d")
            cp = get_cg(cg, row, sh, "p")
            csp = get_cg(cg, row, sh, "s-place")
            csq = get_cg(cg, row, sh, "s-quotes")
            if not cw:
                continue
            avg_b = cw["total_bytes"] / cw["msgs"]
            wir = cw["ir_per_byte"]

            def fmt_h(c, show_w=True):
                if not c:
                    return "—"
                ir = c["ir_per_byte"]
                xo = f"{ir / ob:.2f}x" if ob else "—"
                if show_w:
                    return f"{ir:.2f} ({xo}, {ir / wir:.2f}x)"
                return f"{ir:.2f} ({xo})"

            w(f"| `{row}` | `{sh}` | {avg_b:.0f} | {wir:.2f} | {fmt_h(cd)} | {fmt_h(cp)} | {fmt_h(csp)} | {fmt_h(csq, False)} |")
        w("")

    # 6c. Hostile wall times (16 KB & 64 KB)
    w("### Rule 6c — Hostile Wall Times (16 KB & 64 KB, Including `all-mixed-16k`)")
    w("")
    h_time_rows = [
        ("hostile-all-read", "ord-16k"),
        ("hostile-all-read", "all-zero-16k"),
        ("hostile-all-read", "all-mixed-16k"),
        ("hostile-pass-once", "pass-brackets-16k"),
        ("hostile-find-nothing", "find-esc-colon-16k"),
        ("hostile-list-pass", "list-pass-arr0-16k"),
        ("hostile-list-one-field", "list-field-arr0-16k"),
        ("hostile-list-early", "list-early-deep-16k"),
        ("hostile-all-read", "ord-64k"),
        ("hostile-pass-once", "pass-brackets-64k"),
        ("hostile-find-nothing", "find-esc-colon-64k"),
        ("hostile-list-pass", "list-pass-arr0-64k"),
    ]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        w(f"#### {ck} — `{build}`")
        w("")
        hdr = "| Way | Fixture | Bytes |"
        sep = "|---|---|---:|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `W` ns | s{sl} `D` ns (`×ord`, `D/W`) | s{sl} `P` ns (`P/D`) | s{sl} `D-kn` ns |"
            sep += "---:|---:|---:|---:|"
        w(hdr)
        w(sep)
        for row, sh in h_time_rows:
            sz = sh.rsplit("-", 1)[-1]
            ref_w = get_cell(runs[0], row, sh, "w")
            if not ref_w:
                continue
            b = ref_w["bytes_per_msg"]
            line = f"| `{row}` | `{sh}` | {b:.0f} |"
            for r in runs:
                ord_c = get_cell(r, "hostile-all-read", f"ord-{sz}", "d")
                cw = get_cell(r, row, sh, "w")
                cd = get_cell(r, row, sh, "d")
                cp = get_cell(r, row, sh, "p")
                cdk = get_cell(r, row, sh, "d-known")
                ws = fmt_num(cw["median_ns"]) if cw else "—"
                if cd and cw:
                    xo = fmt_ratio(cd["median_ns"], ord_c["median_ns"]) if ord_c else "—"
                    ds = f"{cd['median_ns']:.1f} ({xo}, {fmt_ratio(cd['median_ns'], cw['median_ns'])})"
                else:
                    ds = "—"
                ps = f"{cp['median_ns']:.1f} ({fmt_ratio(cp['median_ns'], cd['median_ns'])})" if (cp and cd) else "—"
                dks = fmt_num(cdk["median_ns"]) if cdk else "—"
                line += f" {ws} | {ds} | {ps} | {dks} |"
            w(line)
        w("")

    # ── R18 dispatch cost (`D` vs `D-known` in `native` builds)
    w("## R18 Dispatch Cost: `D` (`Tier::current()`) vs `D-known` (`Tier::baseline()`) in `native` Builds")
    w("")
    w("In `native` builds, `D` and `D-known` compile for the exact same SIMD tier; the sole difference is runtime tier check (`Tier::current()`) vs compile-time constant (`Tier::baseline()`).")
    w("")
    r18_rows = [
        ("pass", "reading-73"), ("pass", "reading"), ("pass", "reading-500"), ("pass", "reading-2.6k"), ("pass", "reading-66k"), ("pass", "stations"),
        ("few", "reading"), ("few", "layers"), ("few", "events"), ("few", "all-levels"), ("few", "stations"),
        ("all-texts", "reading-73"), ("all-texts", "reading"), ("all-texts", "reading-500"), ("all-texts", "stations"),
        ("tape", "request"), ("tape", "tape-vars-2k"), ("tape", "tape-list-100k"),
        ("hostile-list-pass", "list-pass-arr0-16k"),
    ]
    for (ck, build), runs in sorted(by_cpu_build.items()):
        if build != "native":
            continue
        w(f"### R18 — {ck} (`native`)")
        w("")
        hdr = "| Row | Shape |"
        sep = "|---|---|"
        for r in runs:
            sl = r["machine"]["slot"]
            hdr += f" s{sl} `D` ns | s{sl} `D-kn` ns | s{sl} `D/Dk` |"
            sep += "---:|---:|---:|"
        w(hdr)
        w(sep)
        for row, sh in r18_rows:
            if not get_cell(runs[0], row, sh, "d"):
                continue
            line = f"| `{row}` | `{sh}` |"
            for r in runs:
                cd = get_cell(r, row, sh, "d")
                cdk = get_cell(r, row, sh, "d-known")
                line += f" {fmt_num(cd['median_ns']) if cd else '—'} | {fmt_num(cdk['median_ns']) if cdk else '—'} | {fmt_ratio(cd['median_ns'], cdk['median_ns']) if (cd and cdk) else '—'} |"
            w(line)
        w("")

    # ── Disassembly of one 64-byte look on SSE2, AVX2, AVX-512, and NEON
    w("## Disassembly of One 64-Byte Look (`disasm_look_64_baseline`) on SSE2, AVX2, AVX-512, and NEON")
    w("")
    w("| Tier | Compile flags | `look_64` insns | SIMD insns | Block-pointer loads | Load sharing | Calls | `fill_blocks` insns |")
    w("|---|---|---:|---:|---:|---|---:|---:|")
    for tier in ("sse2", "avx2", "avx512", "neon"):
        d = disasms.get(tier)
        if not d:
            w(f"| `{tier}` | *(missing)* | — | — | — | — | — | — |")
            continue
        la = d["functions"]["disasm_look_64_baseline"]["analysis"]
        fa = d["functions"]["disasm_fill_blocks_baseline"]["analysis"]
        w(
            f"| `{tier}` | `{d.get('flags', '')}` | {la['insn_count']} | {la['simd_insn_count']} | "
            f"{la['block_load_count']} ({la.get('block_ptr_reg', '')}) | {la['load_sharing']} | "
            f"{len(la['calls'])} | {fa['insn_count']} |"
        )
    w("")

    for tier in ("sse2", "avx2", "avx512", "neon"):
        d = disasms.get(tier)
        if not d:
            continue
        fn = d["functions"]["disasm_look_64_baseline"]
        a = fn["analysis"]
        w(f"### `{tier.upper()}` — `disasm_look_64_baseline` ({a['insn_count']} instructions)")
        w("")
        w(f"- Flags: `{d.get('flags', '')}`")
        w(f"- Symbol: `{fn['symbol']}`")
        w(f"- Load sharing: {a['load_sharing']}")
        if a["block_loads"]:
            w("- Block-pointer memory accesses: `" + "`, `".join(a["block_loads"]) + "`")
        w("")
        w("```asm")
        for ln in fn["listing"]:
            w(ln)
        w("```")
        w("")

    if notes_path and os.path.exists(notes_path):
        with open(notes_path, "r", encoding="utf-8") as f:
            w(f.read().rstrip())
            w("")

    return "\n".join(out)


def main():
    ap = argparse.ArgumentParser(description="Generate Part 2 Markdown report from raw CI artifacts.")
    ap.add_argument("--raw", required=True, help="Directory containing downloaded Part 2 artifacts")
    ap.add_argument("--out", required=True, help="Output Markdown path")
    ap.add_argument("--notes", default="", help="Optional Markdown file appended at end (surprises / least-sure)")
    args = ap.parse_args()

    md = render_report(args.raw, args.notes)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    with open(args.out, "w", encoding="utf-8") as f:
        f.write(md)
    print(f"Wrote {len(md.splitlines())} lines to {args.out}")


if __name__ == "__main__":
    main()
