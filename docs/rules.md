# Rules

## Phrase rules

`stock-phrase`, `dramatic-cue`, `contrast-frame`, and `hype-pair` report what the
Slop Sans font underlines. A test compares the engine with the real font on
14,094 sentences, and the results are equal. The sentences include every phrase
of at most 64 characters, the upstream evaluation sentences, and random joins.

The linter also finds four things that the font cannot:

- a phrase across a line break in a paragraph
- a contrast frame with an em dash that has no spaces
- a phrase that contains invisible characters
- the few phrases with more than 64 characters

It does not report phrases in code, URLs, comments, and front matter. The passage
scorers do read URLs in the text, because Slop Sans does.

Words match only as full words, and case has no effect. A dramatic cue is not
reported when the sentence continues: `let that sink in slowly` is permitted.
A rule that is off does not hide the finding of another rule.

### How much it finds

On the 1,080 upstream evaluation sentences, the font underlines a part of 496 of
the 540 slop sentences and 4 of the 540 clean sentences. Upstream used most of
these sentences to develop the rules. On the separate `extra` set, it finds 63 of
100 and flags 2 of 100 clean sentences.

On the README files of 1,039 Rust crates (436,354 words), the phrase rules report
200 findings, or 4.6 for each 10,000 words. The most frequent one is
`additionally,` with 38. If a phrase is normal in your documents, add it to
`allow`.

## Passage rule

`passage-style` joins paragraphs into passages of 45 to about 160 words and gives
each one a score. A passage at or above the cutoff has a strong AI style. The
scorers know only English and read the first 160 words of a passage.

You can choose any scorer from the Slop Sans offline editor with `passage-model`
in `proseguard.toml`, or with `proseguard score --model`.

| `passage-model` | Name in Slop Sans       | Cutoff | Human passages flagged, of 1,850 |
| --------------- | ----------------------- | ------ | -------------------------------- |
| `rank`          | Font (default)          | 1292   | 47 (2.5%)                        |
| `conservative`  | Font · conservative     | 2389   | 62 (3.4%)                        |
| `combined`      | Font + local classifier | 0.5    | 831 (44.9%)                      |
| `probability`   | Font · probability      | -180   | 846 (45.7%)                      |
| `minilm`        | MiniLM · separate model | 0.5    | 993 (53.7%)                      |

The last column is the result that Slop Sans reports for its fixed cutoffs. Do
not use the last three to stop commits without a higher `passage-cutoff`.

A test compares each scorer with the original on 305 passages. The three sums of
weights (`rank`, `conservative`, `probability`) are equal to the real font. The
largest difference for `combined` is less than 0.000000001, and for `minilm` it
is 0.000002.

In the README files of 1,039 Rust crates, `rank` flags 71 of 2,344 passages. We do
not know who wrote them.

### MiniLM

`minilm` needs one Slop Sans file of 46 MB, which is not part of this program.
This command prints the download command:

```sh
proseguard score --model minilm essay.md
```

Download the file once, do not commit it, and give its path:

```toml
select = ["all"]
passage-model = "minilm"
passage-model-file = "neural.js" # relative to proseguard.toml
```

It runs on your computer and takes about 0.1 seconds for each passage.

## Update the rules

`just upstream-check` compares the data and the rule code with the newest
upstream commit. `just upstream-sync` copies the data, records the results of the
new font and models, and runs the tests. If upstream changed rule code, change the
Rust code by hand until the tests pass.
