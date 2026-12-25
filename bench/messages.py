#!/usr/bin/env python3
"""Generate deterministic JSON message sets and checksums for the jsonspan benchmark.

Every message uses made-up weather-station names and values from a fixed seed.
For each shape, writes `<shape>.jsonl` (one message per line) and `<shape>.chk`
(tab-separated 64-bit FNV-1a checksums per message: all_texts, all_numbers, few, tape).
"""

import argparse
import json
import os
import random
import re
import sys

FNV_OFFSET = 0xCBF29CE484222325
FNV_PRIME = 0x100000001B3
MASK64 = 0xFFFFFFFFFFFFFFFF

# Exact 40 field names from seed 7 (kept constant across all messages in forty-fields).
FORTY_NAMES = [
    "f00Rate", "f01", "f02Rate", "f03", "f04", "f05Average24", "f06Mm", "f07",
    "f08", "f09Mm", "f10", "f11Mm", "f12", "f13", "f14Mm", "f15Average24",
    "f16Average24", "f17Mm", "f18Mm", "f19Rate", "f20Rate", "f21", "f22Mm", "f23Average24",
    "f24", "f25Rate", "f26Average24", "f27", "f28", "f29Average24", "f30Rate", "f31Rate",
    "f32Average24", "f33Rate", "f34Average24", "f35Mm", "f36Rate", "f37Average24", "f38Average24", "f39Average24",
]
FORTY_WANT = ["f05Average24", "f15Average24", "f25Rate", "f35Mm"]

# Generate the exact 1,100 level keys once from a dedicated RNG matching shapes.py.
def _make_level_keys():
    # Reconstruct exact sequence from shapes.py seed 7 or deterministic fixed seed.
    # To keep LEVEL_KEYS identical to shapes.py's 4 wanted keys (BY100, LCZ325, DFRF550, TU775),
    # we generate 1,100 unique weather-station keys deterministically and pin indices 100, 325, 550, 775.
    rng = random.Random(7001)
    keys = []
    for i in range(1100):
        prefix = "".join(rng.choice("ABCDEFGHKLMNPQRSTUVXYZ") for _ in range(rng.choice((2, 3, 3, 4, 5))))
        keys.append(prefix + str(i))
    keys[100] = "BY100"
    keys[325] = "LCZ325"
    keys[550] = "DFRF550"
    keys[775] = "TU775"
    return keys


LEVEL_KEYS = _make_level_keys()
LEVEL_WANT = [LEVEL_KEYS[100], LEVEL_KEYS[325], LEVEL_KEYS[550], LEVEL_KEYS[775]]
# 100 keys for the 100-name `find` benchmark (`few-100`), guaranteed to include LEVEL_WANT.
LEVEL_100_INDICES = sorted(set(range(0, 1100, 11)) | {100, 325, 550, 775})[:100]
for _idx in (100, 325, 550, 775):
    if _idx not in LEVEL_100_INDICES:
        LEVEL_100_INDICES[-1] = _idx
LEVEL_100_INDICES.sort()
LEVEL_100_KEYS = [LEVEL_KEYS[i] for i in LEVEL_100_INDICES]


class CheckHasher:
    """64-bit FNV-1a hasher identical to bench/src/common.rs::CheckHasher."""

    __slots__ = ("h",)

    def __init__(self):
        self.h = FNV_OFFSET

    def feed_bytes(self, data: bytes):
        h = self.h
        for b in data:
            h = ((h ^ b) * FNV_PRIME) & MASK64
        self.h = h

    def feed_tag(self, b: int):
        self.h = ((self.h ^ b) * FNV_PRIME) & MASK64

    def feed_u64(self, v: int):
        self.feed_tag(ord("U"))
        self.feed_bytes(v.to_bytes(8, "little", signed=False))

    def feed_str(self, s: str):
        raw = s.encode("utf-8")
        self.feed_tag(ord("S"))
        self.feed_u64(len(raw))
        self.feed_bytes(raw)

    def feed_field(self, name: str):
        self.feed_tag(ord("K"))
        self.feed_str(name)

    def feed_dec_str(self, s: str):
        neg = s.startswith("-")
        body = s[1:] if neg else s
        if "." in body:
            whole, frac = body.split(".", 1)
            scale = len(frac)
            digits = int(whole + frac)
        else:
            scale = 0
            digits = int(body)
        self.feed_tag(ord("D"))
        self.feed_tag(1 if neg else 0)
        self.feed_u64(digits)
        self.feed_bytes(scale.to_bytes(4, "little", signed=True))

    def feed_bool(self, b: bool):
        self.feed_tag(ord("T") if b else ord("F"))

    def feed_null(self):
        self.feed_tag(ord("N"))

    def feed_num_raw(self, s: str):
        self.feed_tag(ord("M"))
        self.feed_str(s)

    def feed_seq_len(self, n: int):
        self.feed_tag(ord("A"))
        self.feed_u64(n)

    def feed_obj_len(self, n: int):
        self.feed_tag(ord("O"))
        self.feed_u64(n)

    def hex(self) -> str:
        return f"{self.h:016x}"


def dec(r: random.Random, a: int, b: int) -> str:
    return str(r.randint(10 ** (a - 1), 10 ** a - 1)) + "." + str(r.randint(1, 10 ** b - 1)).zfill(b)


def sym(r: random.Random) -> str:
    return "".join(r.choice("ABCDEFGHKLMNPQRSTUVXYZ") for _ in range(r.choice((2, 3, 3, 4, 5))))


def ctx(r: random.Random) -> dict:
    return {
        "dewfall": "0.0000" + str(r.randint(100, 999)),
        "soilMoisture": dec(r, r.randint(3, 7), 2),
        "prevDayMm": dec(r, r.randint(1, 5), 3),
        "dayRunoff": dec(r, r.randint(5, 9), 5),
        "seepage": "0.000" + str(r.randint(10000, 99999)),
        "gaugeSum": dec(r, r.randint(1, 5), 3),
        "meanMm": dec(r, r.randint(1, 5), 3),
        "midMm": dec(r, r.randint(1, 5), 3),
        "extremes_": [dec(r, r.randint(1, 5), 3), dec(r, r.randint(1, 5), 3)],
        "dayLitres_": dec(r, r.randint(4, 7), 2),
    }


def ctx_now1(r: random.Random) -> dict:
    return {"meanMm": dec(r, r.randint(1, 5), 3)}


def ctx_now3(r: random.Random) -> dict:
    return {
        "dewfall": "0.0000" + str(r.randint(100, 999)),
        "meanMm": dec(r, r.randint(1, 5), 3),
        "midMm": dec(r, r.randint(1, 5), 3),
    }


def ctx_now5(r: random.Random) -> dict:
    return {
        "dewfall": "0.0000" + str(r.randint(100, 999)),
        "prevDayMm": dec(r, r.randint(1, 5), 3),
        "gaugeSum": dec(r, r.randint(1, 5), 3),
        "meanMm": dec(r, r.randint(1, 5), 3),
        "midMm": dec(r, r.randint(1, 5), 3),
    }


def ctx_now7(r: random.Random) -> dict:
    return {
        "dewfall": "0.0000" + str(r.randint(100, 999)),
        "soilMoisture": dec(r, r.randint(3, 7), 2),
        "prevDayMm": dec(r, r.randint(1, 5), 3),
        "seepage": "0.000" + str(r.randint(10000, 99999)),
        "gaugeSum": dec(r, r.randint(1, 5), 3),
        "meanMm": dec(r, r.randint(1, 5), 3),
        "midMm": dec(r, r.randint(1, 5), 3),
    }


def ctx_now21(r: random.Random) -> dict:
    d = ctx(r)
    sign = "-" if r.random() < 0.35 else ""
    d.update({
        "windKph": dec(r, r.randint(1, 3), 2),
        "gustKph": dec(r, r.randint(1, 3), 2),
        "humidity": dec(r, r.randint(1, 2), 2),
        "pressure": dec(r, 4, 2),
        "solarWm2": dec(r, r.randint(2, 4), 2),
        "uvIndex": dec(r, 1, 2),
        "rainRate": dec(r, r.randint(1, 3), 3),
        "tempMinC": sign + dec(r, r.randint(1, 2), 2),
        "tempMaxC": dec(r, r.randint(1, 2), 2),
        "dewPointC": dec(r, r.randint(1, 2), 2),
        "cloudPct": dec(r, r.randint(1, 2), 2),
    })
    return d


def dump_compact(x) -> str:
    return json.dumps(x, separators=(",", ":"), ensure_ascii=False)


def dump_spaced(x) -> str:
    return json.dumps(x, separators=(", ", ": "), ensure_ascii=False)


# ── Exact raw JSON tokenizer for tape checksums (preserves exact number spellings)

_JSON_TOKEN_RE = re.compile(
    r"""
    [ \t\r\n]+ |
    (?P<str>"(?:[^"\\]|\\.)*") |
    (?P<num>-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?) |
    (?P<lit>true|false|null) |
    (?P<punct>[{}\[\]:,])
    """,
    re.VERBOSE,
)


def hash_tape_raw(text: str) -> str:
    """Hash a JSON document identically to bench/src/tape.rs::check_hash_tape."""
    tokens = []
    pos = 0
    n = len(text)
    while pos < n:
        m = _JSON_TOKEN_RE.match(text, pos)
        assert m is not None, f"tokenize failed at {pos}: {text[pos:pos+20]!r}"
        pos = m.end()
        if m.lastgroup is not None:
            tokens.append((m.lastgroup, m.group()))

    idx = 0
    h = CheckHasher()

    def parse_value():
        nonlocal idx
        kind, tok = tokens[idx]
        idx += 1
        if kind == "lit":
            if tok == "null":
                h.feed_null()
            elif tok == "true":
                h.feed_bool(True)
            else:
                h.feed_bool(False)
        elif kind == "num":
            h.feed_num_raw(tok)
        elif kind == "str":
            h.feed_str(json.loads(tok))
        elif kind == "punct" and tok == "[":
            # Measure element count first by scanning nested items using a sub-parse?
            # Even simpler: build tree first, then hash!
            raise AssertionError("unreachable")

    # Build AST preserving exact raw number strings, then hash identically to Tape::root() walk.
    idx = 0

    def parse_ast():
        nonlocal idx
        kind, tok = tokens[idx]
        idx += 1
        if kind == "lit":
            return ("lit", tok)
        if kind == "num":
            return ("num", tok)
        if kind == "str":
            return ("str", json.loads(tok))
        if kind == "punct" and tok == "[":
            items = []
            if tokens[idx] == ("punct", "]"):
                idx += 1
                return ("arr", items)
            while True:
                items.append(parse_ast())
                k2, t2 = tokens[idx]
                idx += 1
                if t2 == "]":
                    return ("arr", items)
                assert t2 == ","
        if kind == "punct" and tok == "{":
            members = []
            if tokens[idx] == ("punct", "}"):
                idx += 1
                return ("obj", members)
            while True:
                k_kind, k_tok = tokens[idx]
                assert k_kind == "str"
                idx += 1
                c_kind, c_tok = tokens[idx]
                assert c_tok == ":"
                idx += 1
                val = parse_ast()
                members.append((json.loads(k_tok), val))
                k2, t2 = tokens[idx]
                idx += 1
                if t2 == "}":
                    return ("obj", members)
                assert t2 == ","
        raise AssertionError(f"unexpected token {(kind, tok)}")

    ast = parse_ast()
    assert idx == len(tokens)

    def feed_ast(node):
        tag = node[0]
        if tag == "lit":
            if node[1] == "null":
                h.feed_null()
            elif node[1] == "true":
                h.feed_bool(True)
            else:
                h.feed_bool(False)
        elif tag == "num":
            h.feed_num_raw(node[1])
        elif tag == "str":
            h.feed_str(node[1])
        elif tag == "arr":
            items = node[1]
            h.feed_seq_len(len(items))
            for item in items:
                feed_ast(item)
        elif tag == "obj":
            members = node[1]
            h.feed_obj_len(len(members))
            for k, v in members:
                h.feed_field(k)
                feed_ast(v)

    feed_ast(ast)
    return h.hex()


# ── Per-shape canonical struct checksums (must match bench/src/shapes.rs exactly)

def _feed_now_fields(h: CheckHasher, now: dict, keys: list[str], as_num: bool):
    for k in keys:
        h.feed_field(k)
        v = now[k]
        if k == "extremes_":
            h.feed_seq_len(2)
            for elem in v:
                if as_num:
                    h.feed_dec_str(elem)
                else:
                    h.feed_str(elem)
        else:
            if as_num:
                h.feed_dec_str(v)
            else:
                h.feed_str(v)


NOW10_KEYS = [
    "dewfall", "soilMoisture", "prevDayMm", "dayRunoff", "seepage",
    "gaugeSum", "meanMm", "midMm", "extremes_", "dayLitres_",
]
NOW1_KEYS = ["meanMm"]
NOW3_KEYS = ["dewfall", "meanMm", "midMm"]
NOW5_KEYS = ["dewfall", "prevDayMm", "gaugeSum", "meanMm", "midMm"]
NOW7_KEYS = ["dewfall", "soilMoisture", "prevDayMm", "seepage", "gaugeSum", "meanMm", "midMm"]
NOW21_KEYS = NOW10_KEYS + [
    "windKph", "gustKph", "humidity", "pressure", "solarWm2",
    "uvIndex", "rainRate", "tempMinC", "tempMaxC", "dewPointC", "cloudPct",
]


def _hash_reading_obj(obj: dict, keys: list[str], as_num: bool) -> str:
    h = CheckHasher()
    h.feed_field("station")
    h.feed_str(obj["station"])
    h.feed_field("body")
    h.feed_field("sensor")
    h.feed_str(obj["body"]["sensor"])
    h.feed_field("now")
    _feed_now_fields(h, obj["body"]["now"], keys, as_num)
    return h.hex()


def _hash_reading_few(obj: dict) -> str:
    h = CheckHasher()
    h.feed_field("dewfall")
    h.feed_str(obj["body"]["now"]["dewfall"])
    h.feed_field("meanMm")
    h.feed_str(obj["body"]["now"]["meanMm"])
    return h.hex()


def _hash_reading_list(items: list, as_num: bool) -> str:
    h = CheckHasher()
    h.feed_seq_len(len(items))
    for item in items:
        h.feed_field("sensor")
        h.feed_str(item["sensor"])
        h.feed_field("now")
        _feed_now_fields(h, item["now"], NOW10_KEYS, as_num)
    return h.hex()


def _hash_reading_list_few(items: list) -> str:
    h = CheckHasher()
    h.feed_seq_len(len(items))
    for item in items:
        h.feed_field("dewfall")
        h.feed_str(item["now"]["dewfall"])
        h.feed_field("meanMm")
        h.feed_str(item["now"]["meanMm"])
    return h.hex()


def checksums_for(shape: str, obj, raw: str) -> tuple[str, str, str, str]:
    """Return (all_texts, all_numbers, few, tape) hex checksums or '-'."""
    if shape == "answer":
        h = CheckHasher()
        h.feed_field("station")
        h.feed_str(obj["station"])
        h.feed_field("body")
        h.feed_field("action")
        h.feed_str(obj["body"]["action"])
        h.feed_field("sensor")
        h.feed_str(obj["body"]["sensor"])
        hf = CheckHasher()
        hf.feed_field("sensor")
        hf.feed_str(obj["body"]["sensor"])
        return (h.hex(), "-", hf.hex(), "-")

    if shape in ("reading", "reading-300-sp"):
        return (
            _hash_reading_obj(obj, NOW10_KEYS, False),
            _hash_reading_obj(obj, NOW10_KEYS, True),
            _hash_reading_few(obj),
            "-",
        )

    if shape == "reading-73":
        return (
            _hash_reading_obj(obj, NOW1_KEYS, False),
            _hash_reading_obj(obj, NOW1_KEYS, True),
            "-",
            "-",
        )

    if shape == "reading-110":
        return (
            _hash_reading_obj(obj, NOW3_KEYS, False),
            _hash_reading_obj(obj, NOW3_KEYS, True),
            _hash_reading_few(obj),
            "-",
        )

    if shape == "reading-150":
        return (
            _hash_reading_obj(obj, NOW5_KEYS, False),
            _hash_reading_obj(obj, NOW5_KEYS, True),
            _hash_reading_few(obj),
            "-",
        )

    if shape == "reading-200":
        return (
            _hash_reading_obj(obj, NOW7_KEYS, False),
            _hash_reading_obj(obj, NOW7_KEYS, True),
            _hash_reading_few(obj),
            "-",
        )

    if shape == "reading-500":
        return (
            _hash_reading_obj(obj, NOW21_KEYS, False),
            _hash_reading_obj(obj, NOW21_KEYS, True),
            _hash_reading_few(obj),
            "-",
        )

    if shape in ("reading-1k", "reading-2.6k", "reading-21k", "reading-66k"):
        return (
            _hash_reading_list(obj, False),
            _hash_reading_list(obj, True),
            _hash_reading_list_few(obj),
            "-",
        )

    if shape == "update":
        def h_upd(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("k")
            h.feed_str(obj["k"])
            h.feed_field("K")
            h.feed_u64(obj["K"])
            h.feed_field("n")
            h.feed_str(obj["n"])
            h.feed_field("P")
            h.feed_u64(obj["P"])
            h.feed_field("p")
            h.feed_u64(obj["p"])
            for field in ("x", "y"):
                h.feed_field(field)
                h.feed_seq_len(len(obj[field]))
                for pair in obj[field]:
                    h.feed_seq_len(2)
                    for elem in pair:
                        if as_num:
                            h.feed_dec_str(elem)
                        else:
                            h.feed_str(elem)
            return h.hex()

        hf = CheckHasher()
        hf.feed_field("p")
        hf.feed_u64(obj["p"])
        return (h_upd(False), h_upd(True), hf.hex(), "-")

    if shape == "layers":
        def h_lay(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("station")
            h.feed_str(obj["station"])
            h.feed_field("body")
            h.feed_field("sensor")
            h.feed_str(obj["body"]["sensor"])
            h.feed_field("when")
            h.feed_u64(obj["body"]["when"])
            h.feed_field("layers")
            h.feed_seq_len(len(obj["body"]["layers"]))
            for grp in obj["body"]["layers"]:
                h.feed_seq_len(len(grp))
                for item in grp:
                    h.feed_field("cm")
                    h.feed_dec_str(item["cm"]) if as_num else h.feed_str(item["cm"])
                    h.feed_field("mm")
                    h.feed_dec_str(item["mm"]) if as_num else h.feed_str(item["mm"])
                    h.feed_field("n")
                    h.feed_u64(item["n"])
            return h.hex()

        hf = CheckHasher()
        hf.feed_seq_len(len(obj["body"]["layers"]))
        for grp in obj["body"]["layers"]:
            hf.feed_seq_len(len(grp))
            for item in grp:
                hf.feed_field("cm")
                hf.feed_str(item["cm"])
        return (h_lay(False), h_lay(True), hf.hex(), "-")

    if shape == "forty-fields":
        def h_forty(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("kind")
            h.feed_str(obj["kind"])
            h.feed_field("body")
            body = obj["body"]
            for i, name in enumerate(FORTY_NAMES):
                h.feed_field(name)
                if i % 2 == 0:
                    h.feed_u64(body[name])
                else:
                    h.feed_dec_str(body[name]) if as_num else h.feed_str(body[name])
            return h.hex()

        hf = CheckHasher()
        for name in FORTY_WANT:
            hf.feed_field(name)
            hf.feed_str(obj["body"][name])
        return (h_forty(False), h_forty(True), hf.hex(), "-")

    if shape == "events":
        def h_ev(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("station")
            h.feed_str(obj["station"])
            h.feed_field("body")
            h.feed_seq_len(len(obj["body"]))
            for ev in obj["body"]:
                h.feed_field("sensor")
                h.feed_str(ev["sensor"])
                h.feed_field("from")
                h.feed_str(ev["from"])
                h.feed_field("cm")
                h.feed_dec_str(ev["cm"]) if as_num else h.feed_str(ev["cm"])
                h.feed_field("mm")
                h.feed_dec_str(ev["mm"]) if as_num else h.feed_str(ev["mm"])
                h.feed_field("when")
                h.feed_u64(ev["when"])
                h.feed_field("seal")
                h.feed_str(ev["seal"])
                h.feed_field("num")
                h.feed_u64(ev["num"])
            return h.hex()

        hf = CheckHasher()
        hf.feed_seq_len(len(obj["body"]))
        for ev in obj["body"]:
            hf.feed_field("cm")
            hf.feed_str(ev["cm"])
            hf.feed_field("mm")
            hf.feed_str(ev["mm"])
        return (h_ev(False), h_ev(True), hf.hex(), "-")

    if shape == "request":
        def h_req(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("query")
            h.feed_str(obj["query"])
            h.feed_field("variables")
            h.feed_field("id")
            h.feed_dec_str(obj["variables"]["id"]) if as_num else h.feed_str(obj["variables"]["id"])
            h.feed_field("n")
            h.feed_u64(obj["variables"]["n"])
            h.feed_field("operationName")
            h.feed_str(obj["operationName"])
            return h.hex()

        hf = CheckHasher()
        hf.feed_field("operationName")
        hf.feed_str(obj["operationName"])
        return (h_req(False), h_req(True), hf.hex(), hash_tape_raw(raw))

    if shape == "all-levels":
        def h_lvl(as_num: bool) -> str:
            h = CheckHasher()
            h.feed_field("station")
            h.feed_str(obj["station"])
            h.feed_field("body")
            h.feed_field("levels")
            levels = obj["body"]["levels"]
            h.feed_seq_len(len(levels))
            for k, v in levels.items():
                h.feed_str(k)
                h.feed_dec_str(v) if as_num else h.feed_str(v)
            return h.hex()

        hf = CheckHasher()
        for k in LEVEL_WANT:
            hf.feed_field(k)
            hf.feed_str(obj["body"]["levels"][k])
        return (h_lvl(False), h_lvl(True), hf.hex(), "-")

    if shape == "stations":
        def h_sta(as_num: bool) -> str:
            h = CheckHasher()
            reg = obj[0]["register"]
            h.feed_field("register")
            h.feed_seq_len(len(reg))
            for item in reg:
                h.feed_field("name")
                h.feed_str(item["name"])
                h.feed_field("elevationM")
                h.feed_u64(item["elevationM"])
                h.feed_field("sensorCount")
                h.feed_u64(item["sensorCount"])
            nows = obj[1]
            h.feed_seq_len(len(nows))
            for now in nows:
                _feed_now_fields(h, now, NOW10_KEYS, as_num)
            return h.hex()

        hf = CheckHasher()
        nows = obj[1]
        hf.feed_seq_len(len(nows))
        for now in nows:
            hf.feed_field("dewfall")
            hf.feed_str(now["dewfall"])
            hf.feed_field("meanMm")
            hf.feed_str(now["meanMm"])
        return (h_sta(False), h_sta(True), hf.hex(), "-")

    if shape in ("tape-vars-2k", "tape-list-100k"):
        return ("-", "-", "-", hash_tape_raw(raw))

    raise ValueError(f"unknown shape: {shape}")


# ── Shape message generators (fixed keys per shape, varying value digits & lengths)

def gen_answer(r: random.Random):
    return {
        "station": r.choice(("registered", "online", "synced", "gauges", "weather", "accepted")),
        "body": {
            "action": r.choice(("subscribe", "confirm", "listen", "register", "observe")),
            "sensor": sym(r),
        },
    }


def gen_reading(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx(r)}}


def gen_reading_73(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx_now1(r)}}


def gen_reading_110(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx_now3(r)}}


def gen_reading_150(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx_now5(r)}}


def gen_reading_200(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx_now7(r)}}


def gen_reading_500(r: random.Random):
    return {"station": "gauges", "body": {"sensor": sym(r), "now": ctx_now21(r)}}


def gen_reading_list(n: int):
    def _gen(r: random.Random):
        return [{"sensor": sym(r), "now": ctx(r)} for _ in range(n)]
    return _gen


def gen_update(r: random.Random):
    p_base = r.randint(10, 99999)
    return {
        "k": r.choice(("layerUpdate", "soilUpdate", "gaugeUpdate", "rainUpdate")),
        "K": 1766500000000 + r.randint(0, 999999999),
        "n": "".join(r.choice("ABCDEFGHKLMNPQRSTUVXYZ") for _ in range(r.randint(4, 8))),
        "P": p_base,
        "p": p_base + r.randint(1, 50),
        "x": [[dec(r, r.randint(4, 6), r.randint(1, 3)), dec(r, r.randint(1, 3), r.randint(2, 4))] for _ in range(9)],
        "y": [[dec(r, r.randint(4, 6), r.randint(1, 3)), dec(r, r.randint(1, 3), r.randint(2, 4))] for _ in range(8)],
    }


def gen_layers(r: random.Random):
    return {
        "station": "soil",
        "body": {
            "sensor": sym(r),
            "when": 1766500000000 + r.randint(0, 999999999),
            "layers": [
                [
                    {
                        "cm": dec(r, r.randint(4, 6), r.randint(1, 2)),
                        "mm": dec(r, r.randint(1, 4), r.randint(2, 4)),
                        "n": r.randint(1, 200),
                    }
                    for _ in range(20)
                ]
                for _ in range(2)
            ],
        },
    }


def gen_forty(r: random.Random):
    body = {}
    for i, name in enumerate(FORTY_NAMES):
        if i % 2 == 1:
            body[name] = dec(r, r.randint(1, 6), 3)
        else:
            body[name] = r.randint(0, 10 ** r.randint(1, 13))
    return {"kind": r.choice(("summary", "report", "daily", "hourly")), "body": body}


def gen_events(r: random.Random):
    base_ts = 1766500000000 + r.randint(0, 99999999)
    return {
        "station": "events",
        "body": [
            {
                "sensor": sym(r),
                "from": r.choice("NS"),
                "cm": dec(r, r.randint(4, 6), r.randint(1, 2)),
                "mm": dec(r, r.randint(1, 3), r.randint(2, 4)),
                "when": base_ts + i,
                "seal": "0x" + "%064x" % r.getrandbits(256),
                "num": r.getrandbits(48),
            }
            for i in range(14)
        ],
    }


def gen_request(r: random.Random):
    op = r.choice(("Q", "GetUser", "Fetch", "Read"))
    tag = r.choice(("a", "rain", "wind", "frost", "snow"))
    default_n = r.randint(5, 50)
    query = (
        f"query {op}($id: ID!, $n: Int = {default_n}) {{\n"
        f"  user(id: $id) {{\n"
        f"    name\n"
        f'    posts(first: $n, where: {{tag: "{tag}"}}) {{\n'
        f"      edges {{\n"
        f"        node {{ id title body }}\n"
        f"      }}\n"
        f"    }}\n"
        f"  }}\n"
        f"}}\n"
    )
    return {
        "query": query,
        "variables": {"id": str(r.randint(10, 999999)), "n": r.randint(1, 500)},
        "operationName": op,
    }


def gen_all_levels(r: random.Random):
    return {
        "station": "levels",
        "body": {
            "levels": {k: dec(r, r.randint(1, 5), r.randint(1, 5)) for k in LEVEL_KEYS},
        },
    }


def gen_stations(r: random.Random):
    return [
        {
            "register": [
                {
                    "name": sym(r),
                    "elevationM": r.randint(0, 5000),
                    "sensorCount": r.randint(5, 120),
                }
                for _ in range(230)
            ]
        },
        [ctx(r) for _ in range(230)],
    ]


def gen_tape_vars_2k(r: random.Random):
    op = r.choice(("StationWindow", "BasinQuery", "FetchReadings"))
    query = (
        f"query {op}($filter: StationFilter!, $limit: Int = 50) {{\n"
        f"  stations(filter: $filter, limit: $limit) {{\n"
        f"    id name elevationM\n"
        f"  }}\n"
        f"}}\n"
    )
    regions = []
    for i in range(7):
        regions.append({
            "code": f"R{i}-{sym(r)}",
            "active": bool(r.getrandbits(1)),
            "alert": None if r.random() < 0.5 else f"warn:{r.randint(1, 9)}",
            "bounds": {
                "lat": [round(r.uniform(-60.0, 60.0), 4), round(r.uniform(-60.0, 60.0), 4)],
                "lon": [round(r.uniform(-170.0, 170.0), 4), round(r.uniform(-170.0, 170.0), 4)],
            },
            "note": f'basin "{sym(r)}"\nline {r.randint(1, 99)}',
            "gauges": [
                {"id": sym(r), "minMm": round(r.uniform(0.0, 50.0), 3), "maxMm": r.randint(60, 400)}
                for _ in range(2)
            ],
        })
    return {
        "query": query,
        "variables": {
            "filter": {
                "network": r.choice(("north", "south", "alpine", "coastal")),
                "includeArchived": bool(r.getrandbits(1)),
                "since": 1766500000000 + r.randint(0, 999999),
                "cursor": None,
                "regions": regions,
            },
            "options": {"units": "metric", "precision": 3, "strict": True},
            "limit": r.randint(10, 200),
        },
        "operationName": op,
    }


def gen_tape_list_100k(r: random.Random):
    # ~158 bytes per record -> 650 records ~= 102.4 KB (within 5% of 100 KB).
    records = []
    for i in range(650):
        note = (
            f'obs "{sym(r)}"\t{r.randint(1, 99)}'
            if (i % 13 == 0)
            else f"station-{sym(r)}-{r.randint(10, 999)}"
        )
        records.append({
            "id": i + r.randint(0, 10000),
            "station": sym(r),
            "active": bool(r.getrandbits(1)),
            "alert": None if (i % 4 != 0) else r.choice(("frost", "flood", "gale")),
            "note": note,
            "reading": {
                "mm": round(r.uniform(0.0, 250.0), 3),
                "tempC": round(r.uniform(-25.0, 45.0), 2),
                "wind": [r.randint(0, 90), r.randint(0, 359)],
            },
            "tags": [sym(r), sym(r)],
        })
    return records


# (name, generator, dumper, target_bytes_or_None)
SHAPE_SPECS = [
    # Nine shapes of SHAPES
    ("answer", gen_answer, dump_compact, None),
    ("reading", gen_reading, dump_compact, 300),
    ("update", gen_update, dump_compact, None),
    ("layers", gen_layers, dump_compact, None),
    ("forty-fields", gen_forty, dump_compact, None),
    ("events", gen_events, dump_compact, None),
    ("request", gen_request, dump_compact, None),
    ("all-levels", gen_all_levels, dump_compact, None),
    ("stations", gen_stations, dump_compact, None),
    # Growing reading (300 is `reading` above)
    ("reading-73", gen_reading_73, dump_compact, 73),
    ("reading-110", gen_reading_110, dump_compact, 110),
    ("reading-150", gen_reading_150, dump_compact, 150),
    ("reading-200", gen_reading_200, dump_compact, 200),
    ("reading-300-sp", gen_reading, dump_spaced, None),
    ("reading-500", gen_reading_500, dump_compact, 500),
    ("reading-1k", gen_reading_list(4), dump_compact, 1024),
    ("reading-2.6k", gen_reading_list(10), dump_compact, 2662),
    ("reading-21k", gen_reading_list(82), dump_compact, 21504),
    ("reading-66k", gen_reading_list(256), dump_compact, 67584),
    # Extra tape shapes
    ("tape-vars-2k", gen_tape_vars_2k, dump_compact, 2048),
    ("tape-list-100k", gen_tape_list_100k, dump_compact, 102400),
]


def count_for(avg_bytes: float) -> int:
    # As many messages as make 256 KB, clamped to [16, 1024].
    n = round(262144 / avg_bytes)
    return max(16, min(1024, n))


def generate_all(out_dir: str, seed: int = 7, self_test: bool = False):
    os.makedirs(out_dir, exist_ok=True)
    r = random.Random(seed)
    meta = {}

    for name, gen, dumper, target in SHAPE_SPECS:
        # Probe first message to decide count (then include it as message 0).
        first_obj = gen(r)
        first_line = dumper(first_obj)
        n = count_for(len(first_line.encode("utf-8")))

        lines = [first_line]
        objs = [first_obj]
        for _ in range(n - 1):
            obj = gen(r)
            objs.append(obj)
            lines.append(dumper(obj))

        byte_lens = [len(line.encode("utf-8")) for line in lines]
        avg_bytes = sum(byte_lens) / len(byte_lens)

        if target is not None:
            ratio = abs(avg_bytes - target) / target
            if ratio > 0.05:
                raise AssertionError(
                    f"shape {name}: avg {avg_bytes:.1f} B differs from target {target} B by {ratio*100:.2f}% (>5%)"
                )

        chks = [checksums_for(name, obj, line) for obj, line in zip(objs, lines)]

        jsonl_path = os.path.join(out_dir, f"{name}.jsonl")
        chk_path = os.path.join(out_dir, f"{name}.chk")
        with open(jsonl_path, "w", encoding="utf-8") as f:
            for line in lines:
                f.write(line)
                f.write("\n")
        with open(chk_path, "w", encoding="utf-8") as f:
            for c in chks:
                f.write("\t".join(c))
                f.write("\n")

        if self_test:
            with open(jsonl_path, "r", encoding="utf-8") as f:
                read_back = f.read().splitlines()
            assert len(read_back) == n, f"{name}: line count mismatch"
            for idx, line in enumerate(read_back):
                parsed = json.loads(line)
                assert parsed == objs[idx], f"{name}[{idx}]: round-trip mismatch"
                if isinstance(parsed, dict) and isinstance(objs[0], dict):
                    assert list(parsed.keys()) == list(objs[0].keys()), f"{name}[{idx}]: key order changed"

        meta[name] = {
            "count": n,
            "avg_bytes": round(avg_bytes, 2),
            "min_bytes": min(byte_lens),
            "max_bytes": max(byte_lens),
            "total_bytes": sum(byte_lens),
            "target_bytes": target,
        }

    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(meta, f, indent=2)
        f.write("\n")

    return meta


def _fill_piece(open_: str, piece: str, sep: str, close: str, target_size: int) -> str:
    n = max((target_size - len(open_) - len(close) + len(sep)) // (len(piece) + len(sep)), 1)
    return open_ + sep.join([piece] * n) + close


def _gen_mixed_small(r: random.Random, target_size: int) -> str:
    tokens = ["0", '""', "[]", "{}", '"a"', r'"\n"', "[0]", '{"a":0}']
    parts = []
    size = 2  # '[' and ']'
    while size < target_size:
        tok = r.choice(tokens)
        add = len(tok) + (1 if parts else 0)
        if parts and size + add > target_size + 8:
            break
        parts.append(tok)
        size += add
    return "[" + ",".join(parts) + "]"


def _gen_ordinary_list(r: random.Random, target_size: int) -> str:
    # Ordinary weather readings list grown to within 2% of target_size (4 KB, 16 KB, 64 KB).
    items = []
    size = 2
    while size < target_size:
        item = dump_compact({"sensor": sym(r), "now": ctx(r)})
        add = len(item) + (1 if items else 0)
        if items and abs((size + add) - target_size) > abs(size - target_size):
            break
        items.append(item)
        size += add
    return "[" + ",".join(items) + "]"


# (base_name, way, valid_json, kind, spec)
# way matches CLI --row `hostile-<way>`
HOSTILE_PIECES = [
    # Ordinary same-length full-read baseline (for Rule 6 denominator)
    ("ord", "all-read", True, "ordinary", None),
    # 1. all-read
    ("all-zero", "all-read", True, "repeat", ("[", "0", ",", "]")),
    ("all-mixed", "all-read", True, "mixed", None),
    # 2. pass-once (includes hostile.txt worst on all 4 tiers + valid JSON + backslash runs)
    ("pass-brackets", "pass-once", False, "repeat", ('{"b":0,', "[][]", "", "}")),
    ("pass-valid", "pass-once", True, "repeat", ("[", "[]", ",", "]")),
    ("pass-slashes", "pass-once", True, "repeat", ('["', r"\\" * 31, '","', '"]')),
    # 3. find-nothing (hostile.txt worst on AVX2/AVX-512, NEON, SSE2 + valid JSON)
    ("find-esc-colon", "find-nothing", False, "repeat", ('{"b":0,', r'"\/":', "", "}")),
    ("find-esc-empty", "find-nothing", False, "repeat", ('{"b":0,', r'"\/":"":[]', "", "}")),
    ("find-empty-arr", "find-nothing", False, "repeat", ('{"b":0,', '"":[]"":', "", "}")),
    ("find-valid", "find-nothing", True, "repeat", ("{", r'"\/":0', ",", "}")),
    # 4. list-pass (hostile.txt worst on AVX2/AVX-512, NEON, SSE2)
    ("list-pass-arr0", "list-pass", True, "repeat", ("[", "[0]", ",", "]")),
    ("list-pass-zero", "list-pass", True, "repeat", ("[", "0", ",", "]")),
    ("list-pass-nest", "list-pass", True, "repeat", ("[", "[[]],[0]", ",", "]")),
    # 5. list-one-field (hostile.txt worst on AVX2/AVX-512/SSE2, NEON)
    ("list-field-arr0", "list-one-field", True, "repeat", ("[", r'{"\/":0},[0]', ",", "]")),
    ("list-field-zero", "list-one-field", True, "repeat", ("[", r'{"\/":0},0', ",", "]")),
    # 6. list-early (hostile.txt worst on AVX2/AVX-512/SSE2, NEON)
    ("list-early-deep", "list-early", True, "repeat", ("[", "[[[0,0],0],0]", ",", "]")),
    ("list-early-zero", "list-early", True, "repeat", ("[", "0", ",", "]")),
]

HOSTILE_SIZES = [
    ("4k", 4096),
    ("16k", 16384),
    ("64k", 65536),
]


def generate_hostile(out_dir: str, seed: int = 19, self_test: bool = False):
    os.makedirs(out_dir, exist_ok=True)
    r = random.Random(seed)
    meta = {}

    for base_name, way, valid_json, kind, spec in HOSTILE_PIECES:
        for size_tag, target in HOSTILE_SIZES:
            name = f"{base_name}-{size_tag}"
            if kind == "ordinary":
                count = 16 if target <= 16384 else 4
                lines = [_gen_ordinary_list(r, target) for _ in range(count)]
            elif kind == "mixed":
                count = 16 if target <= 16384 else 4
                lines = [_gen_mixed_small(r, target) for _ in range(count)]
            else:
                open_, piece, sep, close = spec
                lines = [_fill_piece(open_, piece, sep, close, target)]

            byte_lens = [len(line.encode("utf-8")) for line in lines]
            avg_bytes = sum(byte_lens) / len(byte_lens)
            ratio = abs(avg_bytes - target) / target
            if ratio > 0.05:
                raise AssertionError(
                    f"hostile {name}: avg {avg_bytes:.1f} B differs from target {target} B by {ratio*100:.2f}%"
                )

            jsonl_path = os.path.join(out_dir, f"{name}.jsonl")
            with open(jsonl_path, "w", encoding="utf-8") as f:
                for line in lines:
                    assert "\n" not in line and "\r" not in line, f"newline in {name}"
                    f.write(line)
                    f.write("\n")

            if self_test:
                with open(jsonl_path, "r", encoding="utf-8") as f:
                    read_back = f.read().splitlines()
                assert len(read_back) == len(lines), f"hostile {name}: line count mismatch"
                if valid_json:
                    for idx, line in enumerate(read_back):
                        json.loads(line)

            meta[name] = {
                "base": base_name,
                "size_tag": size_tag,
                "target_bytes": target,
                "way": way,
                "valid_json": valid_json,
                "count": len(lines),
                "avg_bytes": round(avg_bytes, 2),
                "min_bytes": min(byte_lens),
                "max_bytes": max(byte_lens),
                "total_bytes": sum(byte_lens),
                "preview": lines[0][:40],
            }

    with open(os.path.join(out_dir, "manifest.json"), "w", encoding="utf-8") as f:
        json.dump(meta, f, indent=2)
        f.write("\n")

    return meta


def main():
    ap = argparse.ArgumentParser(description="Generate jsonspan benchmark message sets.")
    ap.add_argument("--out", required=True, help="Output directory for .jsonl and .chk files")
    ap.add_argument("--hostile-out", default="", help="Optional output directory for Part 2 hostile fixtures")
    ap.add_argument("--seed", type=int, default=7, help="PRNG seed (default: 7)")
    ap.add_argument("--self-test", action="store_true", help="Read every line back with json.loads")
    ap.add_argument("--print-level100", action="store_true", help="Print LEVEL_100_KEYS as Rust array")
    args = ap.parse_args()

    if args.print_level100:
        print("const LEVEL_100_KEYS: [&str; 100] = [")
        for i in range(0, 100, 8):
            chunk = ", ".join(f'"{k}"' for k in LEVEL_100_KEYS[i:i+8])
            print(f"  {chunk},")
        print("];")
        want_pos = [LEVEL_100_KEYS.index(k) for k in LEVEL_WANT]
        print(f"// LEVEL_WANT positions in LEVEL_100_KEYS: {want_pos}")
        return

    meta = generate_all(args.out, seed=args.seed, self_test=args.self_test)
    print(f"{'shape':16s} {'msgs':>5s} {'avg B':>9s} {'min B':>7s} {'max B':>7s} {'total KB':>9s} {'target':>8s}")
    for name, m in meta.items():
        tgt = str(m["target_bytes"]) if m["target_bytes"] is not None else "-"
        print(
            f"{name:16s} {m['count']:5d} {m['avg_bytes']:9.1f} {m['min_bytes']:7d} {m['max_bytes']:7d} "
            f"{m['total_bytes']/1024:9.1f} {tgt:>8s}"
        )

    if args.hostile_out:
        hmeta = generate_hostile(args.hostile_out, seed=args.seed + 12, self_test=args.self_test)
        print(f"\nHostile fixtures ({len(hmeta)} files -> {args.hostile_out}):")
        print(f"{'fixture':22s} {'way':15s} {'valid':>5s} {'msgs':>4s} {'avg B':>8s} {'target':>7s}")
        for name, m in hmeta.items():
            print(
                f"{name:22s} {m['way']:15s} {str(m['valid_json']):>5s} {m['count']:4d} "
                f"{m['avg_bytes']:8.1f} {m['target_bytes']:7d}"
            )


if __name__ == "__main__":
    main()
