use std::fmt;

use proseguard_core::Kind;

/// One kind of finding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    StockPhrase,
    DramaticCue,
    ContrastFrame,
    HypePair,
    PassageStyle,
}

/// The texts of one rule.
struct Texts {
    code: &'static str,
    name: &'static str,
    /// What the rule finds.
    summary: &'static str,
    /// The end of the sentence that starts with the finding.
    problem: &'static str,
    /// What the writer can do about a finding.
    advice: &'static str,
}

impl Rule {
    pub const ALL: [Self; 5] = [
        Self::StockPhrase,
        Self::DramaticCue,
        Self::ContrastFrame,
        Self::HypePair,
        Self::PassageStyle,
    ];

    fn texts(self) -> Texts {
        match self {
            Self::StockPhrase => Texts {
                code: "SLOP001",
                name: "stock-phrase",
                summary: "A stock phrase, such as \"a rich tapestry of\"",
                problem: "is a stock phrase",
                advice: "Say the specific thing, or cut it.",
            },
            Self::DramaticCue => Texts {
                code: "SLOP002",
                name: "dramatic-cue",
                summary: "A cue that tells the reader how to feel, such as \"let that sink in\"",
                problem: "is a dramatic cue",
                advice: "Cut it and let the fact stand.",
            },
            Self::ContrastFrame => Texts {
                code: "SLOP003",
                name: "contrast-frame",
                summary: "A denial before the claim, such as \"it's not just a tool, it's\"",
                problem: "denies one thing to claim another",
                advice: "Drop the denial and state the claim.",
            },
            Self::HypePair => Texts {
                code: "SLOP004",
                name: "hype-pair",
                summary: "A pair of hype words, such as \"seamlessly integrate\"",
                problem: "is a pair of hype words",
                advice: "Say what it does, with a plain verb or a number.",
            },
            Self::PassageStyle => Texts {
                code: "SLOP005",
                name: "passage-style",
                summary: "A passage of 45 words or more with a strong AI style",
                problem: "has a strong AI style",
                advice: "Use your own words and concrete details.",
            },
        }
    }

    pub fn code(self) -> &'static str {
        self.texts().code
    }

    pub fn name(self) -> &'static str {
        self.texts().name
    }

    /// What the rule finds.
    pub fn summary(self) -> &'static str {
        self.texts().summary
    }

    /// Whether the rule is on without configuration. `PassageStyle` is not,
    /// because it also flags some human text.
    pub fn is_default(self) -> bool {
        self != Self::PassageStyle
    }

    /// Say what is wrong with `subject` and what to do. `details` can follow the
    /// problem.
    pub(crate) fn message(self, subject: &str, details: &str) -> String {
        let Texts {
            problem, advice, ..
        } = self.texts();
        format!("{subject} {problem}{details}. {advice}")
    }

    /// Read rule codes, rule names, or `all`.
    pub fn parse<S: AsRef<str>>(texts: &[S]) -> Result<Vec<Self>, UnknownRule> {
        let mut rules = Vec::new();
        for text in texts.iter().map(AsRef::as_ref) {
            let known = rules.len();
            rules.extend(Self::ALL.into_iter().filter(|rule| {
                text == "all" || text == rule.name() || text.eq_ignore_ascii_case(rule.code())
            }));
            if rules.len() == known {
                return Err(UnknownRule(text.to_owned()));
            }
        }
        Ok(rules)
    }
}

impl From<Kind> for Rule {
    fn from(kind: Kind) -> Self {
        match kind {
            Kind::StockPhrase => Self::StockPhrase,
            Kind::DramaticCue => Self::DramaticCue,
            Kind::ContrastFrame => Self::ContrastFrame,
            Kind::HypePair => Self::HypePair,
        }
    }
}

/// A text that is not a rule.
#[derive(Debug)]
pub struct UnknownRule(String);

impl std::error::Error for UnknownRule {}

impl fmt::Display for UnknownRule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [first, .., last] = Rule::ALL.map(Rule::code);
        let names = Rule::ALL.map(Rule::name).join(", ");
        write!(
            f,
            "Unknown rule {:?}. Use \"all\", a code from {first} to {last}, or a name: {names}.",
            self.0
        )
    }
}
