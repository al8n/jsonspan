#!/usr/bin/env python3
"""Plant one defect at a time in the sources, and require that the tests find it.

A test that has never failed says little. Each row below changes one line: the text that is there now,
the text that takes its place, and what is wrong then. The tests have to fail with it, or the compiler
has to refuse a constant that they compute.

The workflow `planted.yml` runs it. `--check` compiles nothing: it only looks whether the text of every
row stands in its file exactly once. When a line changes, its row changes with it.
"""

from __future__ import annotations

import argparse
import concurrent.futures
import os
import pathlib
import queue
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORKERS = 4

ROWS = [
    # ── what each operation answers
    ("exact.rs", "if limit != ANY && length as u64 > u64::from(limit) {",
     "if limit != ANY && length as u64 >= u64::from(limit) {", "a limit is one too low"),
    ("exact.rs", "if matches!(lead, 0xDC..=0xDF) {", "if false {",
     "the low half of a surrogate pair stands alone"),
    ("exact.rs", "if byte(bytes, low)? != b'\\\\' || byte(bytes, low + 1)? != b'u' {", "if false {",
     "anything may follow the high half of a pair"),
    ("exact.rs", "0x1_0000 + ((unit & 0x3FF) << 10)", "((unit & 0x3FF) << 10)",
     "a surrogate pair is the wrong character"),
    ("exact.rs", "_ => return Err(Error::new(ErrorKind::ControlCharacter, at)),", "_ => at += 1,",
     "a control byte may stand in a text"),
    ("exact.rs", "if whole > first + 1 && bytes.get(first) == Some(&b'0') {", "if false {",
     "a number begins with a zero too many"),
    ("exact.rs", "if byte(bytes, number.end)? != b'\"' {", "if false {",
     "anything may follow a number between quotes"),
    ("exact.rs", "  if object && found != b'\"' {\n    return Err(unexpected(first));\n  }\n", "",
     "an object begins with something that is no name"),
    ("exact.rs", "        b'}' | b']' => false,\n", "", "a comma stands in front of a closing bracket"),
    ("exact.rs", "  if depth > 0 {\n    if found == closing(object) {",
     "  if true {\n    if found == closing(object) {", "a bracket closes what is not open"),
    # ── passing over
    ("exact.rs", "        escaped = true;\n        at += 2;", "        escaped = true;\n        at += 1;",
     "a backslash does not take the next byte with it"),
    ("exact.rs", "        escaped = true;\n        at += 2;", "        at += 2;",
     "a name that was passed over is not known to be escaped"),
    ("exact.rs", "      b'\"' => at = passed(bytes, at + 1)?.end,\n      b'{' | b'[' => {\n        if left >= most {",
     "      b'\"' => at = passed(bytes, at + 1)?.end,\n      b'{' | b'[' => {\n        if left > most {",
     "one level more than the limit is passed over"),
    ("exact.rs", "close(bytes, at + 1, 1, limits.depth() - depth)", "close(bytes, at + 1, 1, limits.depth())",
     "`pass` forgets how deep it stands"),
    ("cursor.rs", "let most = self.limits.depth() - self.depth + 1;", "let most = self.limits.depth();",
     "`leave` forgets how deep it stands"),
    # ── `find`
    ("exact.rs", "let most = limits.depth() - depth + 1;", "let most = limits.depth();",
     "`find` forgets how deep it stands"),
    ("exact.rs", "        if left == 1\n          && let Some((number, value))",
     "        if let Some((number, value))", "the names of inner objects count"),
    ("exact.rs", "if bytes.get(colon) != Some(&b':') {", "if false {", "a text that is no name counts"),
    ("cursor.rs", "        bytes,\n        value,\n", "        bytes,\n        self.at,\n",
     "the first name is asked for twice"),
    # ── the strict walk
    ("exact.rs", "if depth + open.levels >= limits.depth() {", "if open.levels >= limits.depth() {",
     "`check` forgets how deep it stands"),
    ("exact.rs", "*word = if object { *word | bit } else { *word & !bit };", "*word |= bit;",
     "every level is an object"),
    ("exact.rs", "Kind::Text => Ok(text(bytes, at, limits.text())?.end + 1),",
     "Kind::Text => Ok(text(bytes, at, ANY)?.end + 1),", "`check` has no limit for a text"),
    ("exact.rs", "Kind::Number => Ok(number(bytes, at, limits.number())?.end),",
     "Kind::Number => Ok(number(bytes, at, ANY)?.end),", "`check` has no limit for a number"),
    ("exact.rs", "let (_, value) = key(bytes, at, limits.text())?;", "let (_, value) = key(bytes, at, ANY)?;",
     "`check` has no limit for a name"),
    ("limits.rs", "depth: if levels < Self::MAX_DEPTH {", "depth: if true {",
     "a limit of depth above the largest one"),
    ("checked.rs", "    cursor.end()?;\n", "", "something follows a value that was checked"),
    # ── the cursor
    ("cursor.rs", "self.depth += u32::from(inside);", "self.depth += 1;", "an empty array stays open"),
    ("cursor.rs", "    let int = self.to_int(number)?;\n    self.settle(number.end);\n",
     "    self.settle(number.end);\n    let int = self.to_int(number)?;\n", "an operation that fails has moved"),
    ("cursor.rs", "    self.settle(number.end + 1);\n    Ok(int)", "    self.settle(number.end);\n    Ok(int)",
     "the closing quote of a number is left"),
    ("cursor.rs", "    if self.at < self.text.len() {", "    if false {", "something may follow the last value"),
    ("cursor.rs", "error.valid_up_to()", "0", "the wrong place of a byte that is no UTF-8"),
    # ── the inline halves
    ("inline.rs", "  } else if !object || found == b'\"' {", "  } else if true {",
     "the short way: an object begins with something that is no name"),
    ("inline.rs", "      !matches!(found, b'}' | b']')", "      true",
     "the short way: a comma stands in front of a closing bracket"),
    ("inline.rs", "      found == b'\"'\n", "      true\n",
     "the short way: a member begins with something that is no name"),
    ("inline.rs", "window.get(length) == Some(&b'\"') && ", "",
     "the short way: a text ends at a control byte"),
    ("inline.rs", " && length as u32 <= limit", "", "the short way: a text has no limit"),
    ("inline.rs", "  if *bytes.get(end + 1)? != b':' {", "  if false {", "the short way: a name has no colon"),
    ("inline.rs", "      byte if byte > b' ' => Some((byte, at + 1)),", "      byte => Some((byte, at + 1)),",
     "the short way: two blanks are one"),
    ("cursor.rs", "    if self.depth < self.limits.depth()\n      && let Some((inside, at))",
     "    if let Some((inside, at))", "the short way: a bracket has no limit"),
    ("cursor.rs", "    if self.depth > 0\n      && let Some((more, at))", "    if let Some((more, at))",
     "the short way: a bracket closes what is not open"),
    ("cursor.rs", "    } else if self.depth < self.limits.depth()\n      && let Some(behind)",
     "    } else if let Some(behind)", "the short way: `pass` has no limit for an empty array"),
    ("cursor.rs", "      Some((end, value)) if self.depth > 0 =>", "      Some((end, value)) =>",
     "the short way: `find` in no object"),
    ("cursor.rs", "exact::close(self.bytes(), at, left, self.limits.depth())?",
     "exact::close(self.bytes(), self.at, left, self.limits.depth())?",
     "the short way: `finish` begins again behind the first brackets"),
    # ── numbers
    ("number.rs", "if magnitude > <$int>::MAX as u128 + u128::from(negative) {",
     "if magnitude > <$int>::MAX as u128 + 1 {", "one more than the largest integer"),
    ("number.rs", "        if negative {\n          return None;\n        }\n", "",
     "an unsigned integer with a minus"),
    ("number.rs", ".take(19)", ".take(20)", "twenty digits in 64 bits"),
    ("number.rs", "    scale.checked_neg()?;\n", "", "a scale that has no negative"),
    ("number.rs", "Some(if negative { -power } else { power })", "Some(power)", "a power loses its sign"),
    ("number.rs", "self.whole == self.end", "self.part == self.end", "`1.0` is an integer"),
    # ── texts
    ("text.rs", "Piece::Char(character) => rest.strip_prefix(character),", "Piece::Char(_) => rest.get(1..),",
     "an escape means any character"),
    ("escape.rs", '"\\\\u001f",', '"\\\\u001e",', "a control byte has the wrong escape"),
    # ── the table of names
    ("names.rs", "(self.names.get(number)?.as_bytes() == name).then_some(number)",
     "self.names.get(number).map(|_| number)", "a name is not compared"),
    ("names.rs", "        if self.slots[slot / SLOTS][slot % SLOTS].name != NOBODY {\n          break;\n        }\n"
     "        self.slots[slot / SLOTS]", "        self.slots[slot / SLOTS]", "two names have one slot"),
    ("names.rs", "    mix(hash, self.word(length.saturating_sub(8)))", "    mix(hash, self.word(0))",
     "the compiler computes another hash"),
    ("names.rs", "const START: u64 = 1;", "const START: u64 = 0;", "the empty name has one slot for every seed"),
    ("names.rs", "Some(b'/' | b'u')", "Some(b'u')", "a name with an escaped slash is not known"),
    # ── templates
    ("template.rs", "      May::Inside { name } => May::Inside { name },\n      May::Value",
     "      May::Inside { .. } => May::Behind,\n      May::Value", "a hole inside a text ends it"),
    ("template.rs", "    self.depth == 0\n      && matches!(", "    matches!(", "a template stays open"),
    ("template.rs", "b',' if object => May::Name,", "b',' if object => May::FirstName,",
     "a comma stands in front of the brace of a template"),
    ("template.rs", "if self.depth == u64::BITS {", "if false {", "a template that is too deep"),
    # ── the scanner
    ("scan.rs", "(quote | backslash | control) & !word & TOPS", "(quote | backslash | control) & TOPS",
     "a letter that is no ASCII ends a text"),
    ("scan.rs", "each(0x7F - 9)", "each(0x7F - 10)", "a colon is a digit"),
    ("scan.rs", "!(((word & LOWS) + LOWS) | word) & TOPS", "word.wrapping_sub(ONES) & !word & TOPS",
     "an exclamation mark behind a blank is a blank"),
]


def faults_of_rows() -> list[str]:
    """What is wrong with the rows themselves."""
    faults = []
    for file, old, new, what in ROWS:
        count = (ROOT / "src" / file).read_text().count(old)
        if count != 1:
            faults.append(f"{file}: {what}: its text stands there {count} times")
        if old == new:
            faults.append(f"{file}: {what}: it changes nothing")
    return faults


def cargo(where: pathlib.Path, *more: str, limit: float | None = None) -> tuple[int | None, str]:
    """`cargo test` in a copy of the crate. No exit code: it did not end within the limit."""
    environment = dict(os.environ, RUSTFLAGS="", RUST_BACKTRACE="0", CARGO_TERM_COLOR="never")
    command = ["cargo", "test", "--quiet", "--lib", "--tests", *more]
    process = subprocess.Popen(command, cwd=where, env=environment, text=True, errors="replace",
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True)
    try:
        output, _ = process.communicate(timeout=limit)
        return process.returncode, output
    except subprocess.TimeoutExpired:
        # The tests are children of cargo, in a group of their own.
        os.killpg(process.pid, signal.SIGKILL)
        output, _ = process.communicate()
        return None, output


def plant(where: pathlib.Path, row: tuple[str, str, str, str], limit: float) -> tuple[bool, str]:
    """Whether the defect is found, and how."""
    file, old, new, _ = row
    path = where / "src" / file
    source = path.read_text()
    path.write_text(source.replace(old, new))
    try:
        code, output = cargo(where, "--no-run")
        if code:
            if "error[E0080]" in output:
                return True, "found by the compiler"
            return False, "DOES NOT COMPILE\n" + output
        code, output = cargo(where, limit=limit)
        if code is None:
            return True, "found, it does not end"
        if code == 0:
            return False, "MISSED"
        # The names stand in the last list of failures, each on a line of its own.
        test = re.search(r"^    (\S+)$", output.rpartition("\nfailures:\n")[2], re.MULTILINE)
        return True, f"found by {test[1]}" if test else "found"
    finally:
        path.write_text(source)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--check", action="store_true", help="look at the rows only")
    arguments = parser.parse_args()

    faults = faults_of_rows()
    for fault in faults:
        print(f"::error::{fault}")
    if faults:
        sys.exit(1)
    print(f"{len(ROWS)} rows, each with its text")
    if arguments.check:
        return

    with tempfile.TemporaryDirectory() as directory:
        copies: queue.Queue[pathlib.Path] = queue.Queue()
        for number in range(WORKERS):
            copy = pathlib.Path(directory, str(number))
            shutil.copytree(ROOT, copy, ignore=shutil.ignore_patterns("target", ".git"))
            copies.put(copy)

        # Without a defect the tests pass. The time that this takes is the measure for all others.
        copy = copies.get()
        code, output = cargo(copy, "--no-run")
        begin = time.monotonic()
        if code == 0:
            code, output = cargo(copy)
        clean = time.monotonic() - begin
        copies.put(copy)
        if code != 0:
            print(output)
            sys.exit("::error::the tests fail without any defect")
        limit = 60 + 8 * clean
        print(f"the tests take {clean:.0f} s, and with a defect at most {limit:.0f} s")

        def work(row: tuple[str, str, str, str]) -> tuple[bool, str, float]:
            copy = copies.get()
            begin = time.monotonic()
            try:
                found, how = plant(copy, row, limit)
            finally:
                copies.put(copy)
            return found, how, time.monotonic() - begin

        missed = 0
        with concurrent.futures.ThreadPoolExecutor(WORKERS) as pool:
            for row, (found, how, seconds) in zip(ROWS, pool.map(work, ROWS)):
                file, _, _, what = row
                missed += not found
                print(f"{'' if found else '::error::'}{seconds:4.0f} s  {file:12} {what}: {how}", flush=True)
    print(f"{len(ROWS) - missed} of {len(ROWS)} found")
    if missed:
        sys.exit(1)


if __name__ == "__main__":
    main()
