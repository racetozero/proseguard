//! Compare the engine with the real Slop Sans font and models.
//! `scripts/font_oracle.py` wrote the expected results.

use proseguard_core::{Engine, Kind, PassageModel, Scorer};

fn underline(engine: &Engine, text: &str) -> String {
    let mut used = vec![false; text.len()];
    for found in engine.find(text) {
        used[found.range].fill(true);
    }
    let mut result = String::new();
    let mut open = false;
    for (offset, c) in text.char_indices() {
        if used[offset] != open {
            result.push(if open { ']' } else { '[' });
            open = !open;
        }
        result.push(c);
    }
    if open {
        result.push(']');
    }
    result
}

#[test]
fn spans_match_the_font() {
    let engine = Engine::new();
    let expected = include_str!("data/font_spans.txt");
    let differences: Vec<_> = expected
        .lines()
        .map(|line| (line, underline(&engine, &line.replace(['[', ']'], ""))))
        .filter(|(line, actual)| line != actual)
        .collect();
    assert!(expected.lines().count() > 10_000);
    assert!(
        differences.is_empty(),
        "{} differences. The first ones (font, engine): {:#?}",
        differences.len(),
        &differences[..differences.len().min(8)]
    );
}

/// The byte ranges and phrases must depend only on the words.
#[test]
fn case_and_line_breaks_do_not_change_the_spans() {
    let engine = Engine::new();
    for line in include_str!("data/font_spans.txt").lines() {
        let text = line.replace(['[', ']'], "");
        let expected = engine.find(&text);
        assert_eq!(engine.find(&text.replace(' ', "\n")), expected, "{text}");
        assert_eq!(engine.find(&text.to_ascii_uppercase()), expected, "{text}");
    }
}

/// The largest difference between a model and its original on all passages. The
/// columns of the file have the order of `PassageModel::ALL`.
fn largest_difference(scorer: &Scorer) -> f64 {
    let column = PassageModel::ALL
        .iter()
        .position(|model| *model == scorer.model())
        .unwrap();
    let passages = include_str!("data/passages.tsv").lines();
    passages
        .map(|line| {
            let fields: Vec<&str> = line.splitn(6, '\t').collect();
            let expected: f64 = fields[column].parse().unwrap();
            (scorer.score(fields[5]).unwrap() - expected).abs()
        })
        .fold(0.0, f64::max)
}

#[test]
fn scores_match_the_font() {
    for (model, limit) in [
        (PassageModel::Rank, 0.0),
        (PassageModel::Probability, 0.0),
        (PassageModel::Conservative, 0.0),
        (PassageModel::Combined, 1e-9),
    ] {
        let difference = largest_difference(&Scorer::new(model, None).unwrap());
        assert!(difference <= limit, "{}: {difference}", model.name());
    }
}

#[test]
#[ignore = "needs the 46 MB file neural.js: run `just minilm-test PATH`"]
fn minilm_matches_the_original() {
    let path = std::env::var("PROSEGUARD_MINILM").expect("set PROSEGUARD_MINILM to neural.js");
    let bundle = std::fs::read_to_string(path).unwrap();
    let start = std::time::Instant::now();
    let scorer = Scorer::new(PassageModel::Minilm, Some(&bundle)).unwrap();
    println!("load\t{:?}", start.elapsed());
    let start = std::time::Instant::now();
    let difference = largest_difference(&scorer);
    println!(
        "all passages\t{:?}\tdifference={difference}",
        start.elapsed()
    );
    assert!(difference < 1e-3, "{difference}");
}

#[test]
fn reads_what_the_font_cannot() {
    let engine = Engine::new();
    let phrases = |text: &str| -> Vec<(String, Kind)> {
        engine
            .find(text)
            .into_iter()
            .map(|found| (text[found.range].to_owned(), found.kind))
            .collect()
    };
    let one = |text: &str, kind| vec![(text.to_owned(), kind)];

    // Line breaks inside a paragraph, but not blank lines.
    assert_eq!(
        phrases("Let that\r\n  sink in."),
        one("Let that\r\n  sink in", Kind::DramaticCue)
    );
    assert!(phrases("Let that\n\nsink in.").is_empty());
    assert!(phrases("Let that\n \t\nsink in.").is_empty());
    // An em dash without spaces.
    assert_eq!(
        phrases("It’s not just a tool—it’s a movement."),
        one("It’s not just a tool—it’s", Kind::ContrastFrame)
    );
    // A phrase inside a frame is not a second match.
    let nested = "It's not just a game changer, it's";
    assert_eq!(phrases(nested), one(nested, Kind::ContrastFrame));
    // Two other hyphens.
    assert_eq!(
        phrases("a game\u{2011}changer"),
        one("game\u{2011}changer", Kind::StockPhrase)
    );
    // Zero-width characters and non-breaking spaces.
    assert_eq!(
        phrases("rich\u{A0}tapes\u{200B}try of ideas"),
        one("rich\u{A0}tapes\u{200B}try of ideas", Kind::StockPhrase)
    );
    // More than 64 characters.
    let long = "By the end of this article, you'll have a comprehensive understanding";
    assert_eq!(phrases(long), one(long, Kind::StockPhrase));
}

#[test]
fn reports_the_kind_and_the_normal_form() {
    let phrases = [
        "{circle|loop} back",
        "10x your",
        "fast — and",
        "the good news",
    ];
    let engine = Engine::with_phrases(&phrases).unwrap();
    let found = engine.find(
        "We seamlessly\nintegrate. LOOP  BACK later. 10x your 210x your. \
         Fast—and good. The good news is out.",
    );
    let summary: Vec<_> = found.iter().map(|m| (m.phrase.as_str(), m.kind)).collect();
    assert_eq!(
        summary,
        [
            ("seamlessly integrate", Kind::HypePair),
            ("loop back", Kind::StockPhrase),
            ("10x your", Kind::StockPhrase),
            ("fast — and", Kind::StockPhrase),
            ("the good news", Kind::StockPhrase),
        ]
    );
}

#[test]
#[ignore = "benchmark: run with --release --run-ignored only --no-capture"]
fn benchmark_performance_engine() {
    let text: String = include_str!("data/font_spans.txt").replace(['[', ']'], "");
    let time = |name: &str, bytes: usize, work: &dyn Fn()| {
        let mut samples: Vec<_> = (0..15)
            .map(|_| {
                let start = std::time::Instant::now();
                work();
                start.elapsed()
            })
            .collect();
        samples.sort();
        println!("{name}\tmedian={:?}\tbytes={bytes}", samples[7]);
    };
    time("load", 0, &|| drop(std::hint::black_box(Engine::new())));
    let engine = Engine::new();
    time("find", text.len(), &|| {
        std::hint::black_box(engine.find(&text));
    });
    for model in &PassageModel::ALL[..4] {
        let scorer = Scorer::new(*model, None).unwrap();
        time(model.name(), 0, &|| {
            std::hint::black_box(scorer.score(&text));
        });
    }
}
