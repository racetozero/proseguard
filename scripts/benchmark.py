# /// script
# requires-python = ">=3.12"
# ///
"""Measure the command as a user runs it: wall time and peak memory.

Usage: uv run scripts/benchmark.py PATH_TO_PROSEGUARD [DIRECTORY_WITH_DOCUMENTS]

Without a directory, this makes 1,000 Markdown files from the test passages.
"""

import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT: Path = Path(__file__).resolve().parents[1]
PASSAGES: Path = ROOT / 'crates/proseguard-core/tests/data/passages.tsv'
RUNS: int = 20
# macOS reports the peak memory in bytes, and Linux in KiB.
PEAK_UNITS_PER_MIB: int = 1024 * 1024 if sys.platform == 'darwin' else 1024


def measure(name: str, command: list[str], directory: Path) -> None:
    times: list[float] = []
    peaks: list[float] = []
    # The first run fills the file cache and does not count.
    for _ in range(RUNS + 1):
        start: float = time.perf_counter()
        process = subprocess.Popen(command, cwd=directory, stdout=subprocess.DEVNULL)
        _, status, usage = os.wait4(process.pid, 0)
        times.append((time.perf_counter() - start) * 1000)
        peaks.append(usage.ru_maxrss / PEAK_UNITS_PER_MIB)
        process.returncode = os.waitstatus_to_exitcode(status)
        if process.returncode not in (0, 1):
            sys.exit(f'{command} failed with exit code {process.returncode}.')
    times, peaks = times[1:], peaks[1:]
    print(
        f'| {name} | {statistics.median(times):.1f} [{min(times):.1f}–{max(times):.1f}] '
        f'| {statistics.median(peaks):.1f} |'
    )


def main() -> None:
    if len(sys.argv) not in (2, 3) or not Path(sys.argv[1]).is_file():
        sys.exit(
            f'benchmark.py got {sys.argv[1:]}. It needs the path of a proseguard binary, '
            'and it accepts a directory with documents. Run: '
            'cargo build --release && uv run scripts/benchmark.py target/release/proseguard'
        )
    binary: str = str(Path(sys.argv[1]).resolve())
    with tempfile.TemporaryDirectory() as temporary:
        directory: Path = Path(temporary)
        if len(sys.argv) == 3:
            directory = Path(sys.argv[2]).resolve()
        else:
            texts: list[str] = [
                line.split('\t', 5)[5] for line in PASSAGES.read_text().splitlines()
            ]
            for number in range(1000):
                parts: list[str] = [
                    texts[(number * 7 + i) % len(texts)] for i in range(4)
                ]
                (directory / f'{number}.md').write_text('\n\n'.join(parts))
        files: list[Path] = sorted(directory.rglob('*.md'))
        words: int = sum(len(file.read_text().split()) for file in files)
        size: float = sum(file.stat().st_size for file in files) / 1024 / 1024
        print(f'{len(files):,} files, {words:,} words, {size:.1f} MiB, {RUNS} runs\n')
        print('| Command | Median ms [range] | Peak RSS, MiB |\n| --- | ---: | ---: |')
        measure('`--version`', [binary, '--version'], directory)
        measure('`check`, one file', [binary, 'check', str(files[0])], directory)
        measure('`check`, all files', [binary, 'check'], directory)
        measure(
            '`check --select all`, all files',
            [binary, 'check', '--select', 'all'],
            directory,
        )


if __name__ == '__main__':
    main()
