#!/usr/bin/env python3
"""Disassemble `disasm-probe` and inspect one 64-byte look (`disasm_look_64_baseline`)
and `S`'s index pass (`disasm_fill_blocks_baseline`) on SSE2, AVX2, AVX-512, and NEON.

Reports instruction counts, unexpected out-of-line calls, and whether LLVM shares the
64-byte block loads across the three `Scanner::class_mask` calls.
"""

import argparse
import json
import os
import re
import subprocess
import sys

TARGET_FUNCS = [
    "disasm_look_64_baseline",
    "disasm_fill_blocks_baseline",
]

FUNC_HDR_RE = re.compile(r"^([0-9a-fA-F]+)\s+<(.+)>:$")
INSN_LINE_RE = re.compile(r"^\s*([0-9a-fA-F]+):\s+((?:[0-9a-fA-F]{2}\s+)+|[0-9a-fA-F]{8}\s+)\s*(.+)$")


def extract_functions(objdump_text: str) -> dict[str, dict]:
    found = {}
    cur_name = None
    cur_raw_sym = None
    cur_lines = []

    def finish():
        if cur_name is None:
            return
        # Trim trailing alignment padding (`nop`, `nopw`, `nopl`, `int3`, `cs nopw`).
        insns = []
        for raw in cur_lines:
            m = INSN_LINE_RE.match(raw)
            if not m:
                continue
            addr, hexbytes, asm = m.group(1), m.group(2).strip(), m.group(3).strip()
            # Split trailing `# comment` for mnemonic parsing while keeping full text.
            code_part = asm.split("#", 1)[0].split("//", 1)[0].strip()
            parts = code_part.split(None, 1)
            mnem = parts[0] if parts else ""
            ops = parts[1].strip() if len(parts) > 1 else ""
            insns.append({
                "addr": addr,
                "bytes": hexbytes,
                "asm": asm,
                "mnem": mnem,
                "ops": ops,
            })
        while insns and insns[-1]["mnem"] in ("nop", "nopw", "nopl", "int3", "ud2", "data16"):
            insns.pop()
        found[cur_name] = {
            "symbol": cur_raw_sym,
            "instructions": insns,
        }

    for line in objdump_text.splitlines():
        m = FUNC_HDR_RE.match(line)
        if m:
            finish()
            sym = m.group(2)
            cur_name = None
            cur_raw_sym = None
            cur_lines = []
            for target in TARGET_FUNCS:
                # Match demangled (`...::disasm_look_64_baseline[::h<hex>]`) or legacy-mangled
                # (`...<len>disasm_look_64_baseline17h<hex>E`), excluding nested helpers (`::One`).
                demangled_pat = rf"(?:^|::){re.escape(target)}(?:::h[0-9a-f]+)?$"
                mangled_pat = rf"{len(target)}{re.escape(target)}17h[0-9a-f]+E$"
                if re.search(demangled_pat, sym) or re.search(mangled_pat, sym):
                    if target not in found:
                        cur_name = target
                        cur_raw_sym = sym
                    break
        elif cur_name is not None:
            if not line.strip():
                finish()
                cur_name = None
                cur_raw_sym = None
                cur_lines = []
            else:
                cur_lines.append(line)
    finish()
    return found


def analyze_x86(insns: list[dict], tier: str) -> dict:
    # In System V AMD64 ABI, `disasm_look_64_baseline(block: &[u8; 64]) -> [u64; 3]`:
    # Return value [u64; 3] (24 bytes > 16 bytes) uses hidden sret pointer in `%rdi`,
    # so `block: &[u8; 64]` is passed in `%rsi`!
    # Check both `%rsi` and `%rdi` non-rip memory reads just in case of calling convention tweaks,
    # and report which register holds the block pointer!
    mem_reads_by_reg: dict[str, list[str]] = {}
    rip_loads = 0
    stack_ops = 0
    calls = []
    simd_insns = 0
    movemask_or_kmov = 0

    mem_re = re.compile(r"(-?(?:0x)?[0-9a-fA-F]*)?\(%([a-z0-9]+)(?:,[^)]*)?\)")
    for ins in insns:
        mnem = ins["mnem"]
        ops = ins["ops"]
        if mnem.startswith("call"):
            calls.append(ins["asm"])
        if any(k in mnem for k in ("pmovmskb", "vpmovmskb", "kmov", "vpcmp", "pcmpeq", "pcmpgt", "pmin", "vpmin", "pshuf", "vpshuf", "movdqu", "vmovdqu", "movdqa", "vmovdqa", "movaps", "vmovaps", "movups", "vmovups", "por", "vpor", "pand", "vpand", "pxor", "vpxor", "psub", "vpsub", "padd", "vpadd", "pternlog", "vpternlog")):
            simd_insns += 1
        if any(k in mnem for k in ("pmovmskb", "kmov", "vpcmp")):
            movemask_or_kmov += 1

        # In AT&T syntax (objdump default), source operand is BEFORE the last comma.
        src_part = ops.rsplit(",", 1)[0] if "," in ops else ops
        for m in mem_re.finditer(src_part):
            reg = m.group(2)
            if reg == "rip":
                rip_loads += 1
            elif reg in ("rsp", "rbp"):
                stack_ops += 1
            else:
                # Ignore `lea` (address calc, not a load).
                if not mnem.startswith("lea"):
                    mem_reads_by_reg.setdefault(reg, []).append(ins["asm"])

    # Pick the register with the most non-rip/non-stack memory reads as the block pointer.
    block_reg = ""
    block_loads: list[str] = []
    if mem_reads_by_reg:
        block_reg, block_loads = max(mem_reads_by_reg.items(), key=lambda kv: len(kv[1]))

    expected_shared = {"sse2": 4, "avx2": 2, "avx512": 1}.get(tier, 0)
    load_count = len(block_loads)
    if expected_shared and load_count == expected_shared:
        sharing = f"shared ({load_count} block loads for 64 B; expected {expected_shared} if loaded once)"
    elif expected_shared and load_count > expected_shared:
        sharing = f"NOT fully shared ({load_count} block loads for 64 B vs {expected_shared} if loaded once)"
    else:
        sharing = f"{load_count} memory reads via %{block_reg or '?'}"

    return {
        "insn_count": len(insns),
        "simd_insn_count": simd_insns,
        "rip_const_loads": rip_loads,
        "stack_reads": stack_ops,
        "block_ptr_reg": f"%{block_reg}" if block_reg else "",
        "block_load_count": load_count,
        "block_loads": block_loads,
        "load_sharing": sharing,
        "calls": calls,
    }


def analyze_arm64(insns: list[dict]) -> dict:
    # In AAPCS64, `[u64; 3]` return uses indirect result pointer in `x8`,
    # and `block: &[u8; 64]` is in `x0`!
    block_loads = []
    chunk_loads_16b = 0
    const_loads = 0
    calls = []
    simd_insns = 0

    for ins in insns:
        mnem = ins["mnem"]
        ops = ins["ops"]
        if mnem in ("bl", "blr"):
            calls.append(ins["asm"])
        if any(tok in ops for tok in (".16b", ".8b", ".2d", ".4s", "q0", "q1", "q2", "q3", "v0", "v1", "v2", "v3")):
            simd_insns += 1
        if mnem in ("ldr", "ldp", "ldur", "ld1"):
            if "[x0" in ops:
                block_loads.append(ins["asm"])
                if mnem == "ldp" and ("q" in ops.split(",")[0]):
                    chunk_loads_16b += 2
                elif mnem == "ld1":
                    # Count vector registers in `{v0.16b, ...}`
                    brace = re.search(r"\{([^}]+)\}", ops)
                    chunk_loads_16b += len(brace.group(1).split(",")) if brace else 1
                else:
                    chunk_loads_16b += 1
            elif "[sp" not in ops:
                const_loads += 1

    if chunk_loads_16b == 4:
        sharing = f"shared ({len(block_loads)} load insns / {chunk_loads_16b}x16B = 64B loaded once)"
    else:
        sharing = f"{len(block_loads)} load insns ({chunk_loads_16b}x16B via x0; 4x16B if loaded once)"

    return {
        "insn_count": len(insns),
        "simd_insn_count": simd_insns,
        "const_loads": const_loads,
        "block_ptr_reg": "x0",
        "block_load_count": len(block_loads),
        "block_load_16b_chunks": chunk_loads_16b,
        "block_loads": block_loads,
        "load_sharing": sharing,
        "calls": calls,
    }


def main():
    ap = argparse.ArgumentParser(description="Disassemble disasm-probe for a target tier.")
    ap.add_argument("--bin", required=True, help="Path to disasm-probe binary")
    ap.add_argument("--tier", required=True, choices=["sse2", "avx2", "avx512", "neon"])
    ap.add_argument("--flags", default="", help="RUSTFLAGS used to compile this binary")
    ap.add_argument("--out-json", required=True, help="Output JSON summary path")
    ap.add_argument("--out-asm", required=True, help="Output readable .asm listing path")
    args = ap.parse_args()

    objdump_cmd = ["objdump", "-d", "--demangle", args.bin]
    raw = subprocess.check_output(objdump_cmd, text=True, stderr=subprocess.PIPE)
    funcs = extract_functions(raw)

    missing = [f for f in TARGET_FUNCS if f not in funcs]
    if missing:
        raise RuntimeError(f"missing symbols in {args.bin}: {missing} (found: {list(funcs.keys())})")

    analyses = {}
    for fname in TARGET_FUNCS:
        insns = funcs[fname]["instructions"]
        if args.tier == "neon":
            analyses[fname] = analyze_arm64(insns)
        else:
            analyses[fname] = analyze_x86(insns, args.tier)

    payload = {
        "tier": args.tier,
        "flags": args.flags,
        "functions": {
            fname: {
                "symbol": funcs[fname]["symbol"],
                "analysis": analyses[fname],
                "listing": [f"{i['addr']}:  {i['asm']}" for i in funcs[fname]["instructions"]],
            }
            for fname in TARGET_FUNCS
        },
    }

    os.makedirs(os.path.dirname(os.path.abspath(args.out_json)), exist_ok=True)
    with open(args.out_json, "w", encoding="utf-8") as f:
        json.dump(payload, f, indent=2)
        f.write("\n")

    os.makedirs(os.path.dirname(os.path.abspath(args.out_asm)), exist_ok=True)
    with open(args.out_asm, "w", encoding="utf-8") as f:
        f.write(f"# tier={args.tier} flags={args.flags}\n\n")
        for fname in TARGET_FUNCS:
            a = analyses[fname]
            f.write(f"## {fname} ({funcs[fname]['symbol']})\n")
            f.write(f"# insns={a['insn_count']} simd={a['simd_insn_count']} loads={a['load_sharing']} calls={len(a['calls'])}\n")
            for ln in payload["functions"][fname]["listing"]:
                f.write(ln + "\n")
            f.write("\n")

    look_a = analyses["disasm_look_64_baseline"]
    fill_a = analyses["disasm_fill_blocks_baseline"]
    print(
        f"[disasm/{args.tier}] look_64: {look_a['insn_count']} insns ({look_a['load_sharing']}, calls={len(look_a['calls'])}) | "
        f"fill_blocks: {fill_a['insn_count']} insns (calls={len(fill_a['calls'])})",
        flush=True,
    )


if __name__ == "__main__":
    main()
