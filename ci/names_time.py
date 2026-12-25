#!/usr/bin/env python3
"""How long the compiler takes to build a table of names. Prints it, and has no limit.

A small crate outside of the workspace has one `static` with a table of so many names. Each size is
checked a few times with nothing else to do, and the fastest one counts: the others only show what
else the machine was doing. The first row, a table of one name, is what the crate takes without it.
"""

import pathlib
import subprocess
import sys
import tempfile
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
WORDS = ["mean", "first", "rain", "level", "wind", "dew", "soil", "gauge", "sum", "sensor"]
SIZES = [1, 40, 255, 1000, 5000]
ROUNDS = 5


def names(count: int) -> str:
    return ",".join(
        f'"{WORDS[n % 10]}{WORDS[n // 10 % 10].capitalize()}{n}"' for n in range(count)
    )


def seconds(crate: pathlib.Path, count: int) -> float:
    main = crate / "src" / "main.rs"
    times = []
    for number in range(ROUNDS):
        main.write_text(
            f"static NAMES: jsonspan::Names<{count}> = "
            f"jsonspan::Names::new([{names(count)}]).unwrap();\n"
            f"fn main() {{ println!(\"{{}} {number}\", size_of_val(&NAMES)); }}\n"
        )
        start = time.monotonic()
        subprocess.run(["cargo", "check", "--quiet"], cwd=crate, check=True)
        times.append(time.monotonic() - start)
    return min(times)


def main() -> int:
    with tempfile.TemporaryDirectory() as directory:
        crate = pathlib.Path(directory)
        (crate / "src").mkdir()
        (crate / "Cargo.toml").write_text(
            '[package]\nname = "names-time"\nversion = "0.0.0"\nedition = "2024"\n\n'
            f'[dependencies]\njsonspan = {{ path = "{ROOT}" }}\n\n[workspace]\n'
        )
        seconds(crate, 1)  # builds what the crate stands on
        empty = seconds(crate, SIZES[0])
        print(f"a crate with one name: {empty:.2f} s")
        for size in SIZES[1:]:
            print(f"{size:5} names: {seconds(crate, size) - empty:+.2f} s")
    return 0


if __name__ == "__main__":
    sys.exit(main())
