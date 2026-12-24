# /// script
# requires-python = ">=3.12,<3.14"
# dependencies = ["fonttools==4.69.1", "numpy==2.3.5", "onnxruntime==1.23.2", "uharfbuzz==0.57.0"]
# ///
"""Record what the real Slop Sans font and models do, as expected results for the Rust tests.

Usage: uv run scripts/font_oracle.py PATH_TO_SLOPSANS_CLONE

This needs Bun, which runs the original MiniLM tokenizer.
"""

import base64
import importlib
import json
import os
import random
import re
import subprocess
import sys
from pathlib import Path
from types import ModuleType

import numpy as np
import onnxruntime
import uharfbuzz as hb
from fontTools.ttLib import TTFont

ROOT: Path = Path(__file__).resolve().parents[1]
OUT: Path = ROOT / 'crates/proseguard-core/tests/data'
EVALUATION_SETS: tuple[str, ...] = (
    'blind',
    'validation',
    'final',
    'release',
    'unseen',
    'extra',
)
# HarfBuzz ignores a rule with more glyphs than this.
MAX_CONTEXT: int = 64
# Joins that put pressure on word boundaries and on the skip rules.
GLUE: tuple[str, ...] = (
    ' ', ' ', ' ', ', ', '. ', ' — ', '? ', ': ', '-', '', 's ', 'x', ' a ', '1 ', "'", '’s ', '.', '!',
)  # fmt: skip
WORDS: tuple[str, ...] = (
    'the', 'way', 'of', 'it', 'is', 'not', 'just', 'stop', 'start', 'need', 'you', 'that', 'where', 'into', 'about',
    'coffee', 'Tuesday', 'valve', '42', 'naïve', 'end-to-end',
)  # fmt: skip
FRAMES: tuple[tuple[str, str], ...] = (
    ("it's not just ", ", it's"),
    ('it is not just ', '. it is'),
    ('is not just ', " — it's"),
    ("you don't need more ", ', you need'),
    ("that's where ", ' comes into play'),
    ('this is where ', ' comes into play'),
    ('where ', ' comes into play'),
    ('stop ', ', start'),
    ('stop ', ' and start'),
    ("it's not about ", ", it's about"),
    ("this isn't ", ", it's"),
    ("it's not ", ". it's"),
)


def upstream_phrases(upstream: Path) -> list[str]:
    """Expand the phrase data with the code that builds the font."""
    os.chdir(upstream)
    sys.path.insert(0, str(upstream))
    build: ModuleType = importlib.import_module('build')
    return sorted({*build.phrases(), *build.learned_pairs()})


def combined_score(source: str, features: list[int]) -> float:
    """Walk the trees in dist/combined.js like the upstream editor."""
    bias, trees = re.fullmatch(
        r'const bias = (.*)\nconst trees = (.*)\n', source
    ).groups()
    score: float = float(bias)
    for node in json.loads(trees):
        while isinstance(node, list):
            node = node[2 if features[node[0]] <= node[1] else 3]
        score += node
    return min(1.0, max(0.0, score))


def minilm_scores(bundle: str, passages: list[str]) -> list[float]:
    """Run the tokenizer code and the network from dist/neural.js."""
    vocabulary: str = re.search(r'^const vocabulary=.*;$', bundle, re.MULTILINE).group()
    tokenizer: str = re.search(
        r'^const vocab = .*?(?=^const bytes = )', bundle, re.MULTILINE | re.DOTALL
    ).group()
    network: str = re.search(r'^const network="(.*?)"', bundle, re.MULTILINE).group(1)
    script: str = (
        f'{vocabulary}\n{tokenizer}\n'
        'console.log(JSON.stringify((await Bun.stdin.json()).map(tokenize)))'
    )
    result = subprocess.run(
        ['bun', 'run', '-'],
        input=script.replace('await Bun.stdin.json()', json.dumps(passages)),
        capture_output=True,
        text=True,
        check=True,
    )
    session = onnxruntime.InferenceSession(base64.b64decode(network))
    return [
        float(session.run(None, {'ids': np.array(ids, dtype=np.int64)})[0][0][0])
        for ids in json.loads(result.stdout)
    ]


def main() -> None:
    if len(sys.argv) != 2 or not (Path(sys.argv[1]) / 'dist/SlopSans.ttf').is_file():
        sys.exit(
            f'font_oracle.py got {sys.argv[1:]}. It needs one path to a clone of '
            'context-dot-dev/slopsans that contains dist/SlopSans.ttf. '
            'Run scripts/slopsans-upstream.sh sync, which makes the clone for you.'
        )
    upstream: Path = Path(sys.argv[1]).resolve()
    font_path: Path = upstream / 'dist/SlopSans.ttf'
    glyph_names: list[str] = TTFont(font_path).getGlyphOrder()
    font = hb.Font(hb.Face(font_path.read_bytes()))

    def shape(text: str, features: dict[str, bool]) -> hb.Buffer:
        buffer = hb.Buffer()
        buffer.add_str(text)
        buffer.guess_segment_properties()
        hb.shape(font, buffer, features)
        return buffer

    def underline(text: str) -> str:
        shaped = shape(text, {'calt': True, 'kern': False, 'liga': False})
        flagged: set[int] = {
            g.cluster
            for g in shaped.glyph_infos
            if glyph_names[g.codepoint].endswith('.flag')
        }
        return ''.join(
            ('[' if i in flagged and i - 1 not in flagged else '')
            + char
            + (']' if i in flagged and i + 1 not in flagged else '')
            for i, char in enumerate(text)
        )

    def score(text: str, feature: str) -> int:
        def width(active: bool) -> int:
            shaped = shape(text, {'calt': False, 'kern': False, feature: active})
            return sum(p.x_advance for p in shaped.glyph_positions)

        return width(True) - width(False)

    # The first 160 words, cleaned as in upstream eval/score.py.
    def clean(text: str) -> str:
        words: str = ' '.join(text.replace('’', "'").split()[:160])
        words = re.sub('[0-9]+', '0', words.replace('\\n', ' '))
        words = re.sub("[^a-zA-Z0 ,.'?!:;-]+", ' ', words)
        return f' {re.sub(" +", " ", words).strip()} '

    all_phrases: list[str] = upstream_phrases(upstream)
    known: list[str] = [p for p in all_phrases if len(p) <= MAX_CONTEXT]
    sentences: list[str] = [
        line.replace('[', '').replace(']', '')
        for name in ('contract', 'context')
        for line in (upstream / f'eval/{name}.txt').read_text().splitlines()
    ]
    for name in EVALUATION_SETS:
        rows = json.loads((upstream / f'eval/{name}.json').read_text())
        sentences.extend(row['text'] for row in rows)

    rng = random.Random(20261223)
    joined: list[str] = []
    for _ in range(4000):
        pieces: list[str] = []
        for _ in range(rng.randint(2, 5)):
            kind: float = rng.random()
            if kind < 0.45:
                piece: str = rng.choice(known)
            elif kind < 0.6:
                prefix, ending = rng.choice(FRAMES)
                gap: str = ' '.join(rng.choices(WORDS, k=rng.randint(1, 6)))
                piece = prefix + gap + ending
            elif kind < 0.7:
                piece = rng.choice(known)
                piece = piece[: rng.randint(1, len(piece))]
            else:
                piece = rng.choice(WORDS)
            pieces += [
                rng.choice((piece, piece, piece.capitalize(), piece.upper())),
                rng.choice(GLUE),
            ]
        joined.append(''.join(pieces))

    # The Rust engine is different from the font on purpose in two cases. It
    # reads "a—b" as "a — b", and it matches phrases over the HarfBuzz limit.
    too_long: list[str] = [p for p in all_phrases if len(p) > MAX_CONTEXT]
    cases: list[str] = [
        re.sub(r' *— *', ' — ', text).strip()
        for text in sentences + known + joined
        if not any(p in text.lower() for p in too_long)
    ]
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / 'font_spans.txt').write_text(
        ''.join(underline(case) + '\n' for case in dict.fromkeys(cases))
    )

    passages: list[str] = []
    for _ in range(300):
        passage: list[str] = []
        while sum(len(s.split()) for s in passage) < rng.randint(50, 220):
            passage.append(rng.choice(sentences))
        extra: str = rng.choice(
            ('', ' 1,204 ms', ' café 9é9', ' a_b*c', ' …', ' x\\ny', ' “so” (yes)')
        )
        passages.append(' '.join(passage).replace('\t', ' ') + extra)
    # The MiniLM tokenizer has rules for these. The other models remove them.
    for extra in (
        'Ünïcödé Straße İstanbul ΣΑΣ e\u0301te\u0301',
        '日本語 한국어 ไทย हिन्दी',
        '🙂 👩‍👩‍👧 $5 <b> x=y^2 ~`|',
        'antidisestablishmentarianism ' + 'ab' * 50 + ' ' + 'ab' * 51,
        'pneumonoultramicroscopicsilicovolcanoconiosis ' * 90,
    ):
        passages.append(f'{extra.strip()} {" ".join(rng.sample(sentences, 9))}')

    trees: str = (upstream / 'dist/combined.js').read_text()
    minilm: list[float] = minilm_scores(
        (upstream / 'dist/neural.js').read_text(),
        [' '.join(passage.split()[:160]) for passage in passages],
    )
    rows: list[str] = []
    for passage, probability in zip(passages, minilm):
        cleaned: str = clean(passage)
        rank, first, second = (score(cleaned, f'ss0{i}') for i in (3, 1, 2))
        inner: str = cleaned.strip()
        combined: float = combined_score(
            trees, [second, first, len(inner), len(inner.split(' '))]
        )
        rows.append(
            f'{rank}\t{first}\t{second}\t{combined}\t{probability}\t{passage}\n'
        )
    (OUT / 'passages.tsv').write_text(''.join(rows))
    print(
        f'{len(all_phrases)} phrases, {len(set(cases))} sentences, {len(passages)} passages'
    )


if __name__ == '__main__':
    main()
