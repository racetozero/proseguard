//! The optional MiniLM scorer: a BERT network with six layers.
//!
//! Slop Sans ships it as `dist/neural.js`, a JavaScript file that contains the
//! vocabulary as JSON and the network as an ONNX file in base64. The network has
//! one fixed shape (upstream `training/export_neural.py`), so this module reads
//! its weights in order and does not interpret the ONNX graph.

use std::collections::HashMap;

use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use regex::Regex;
use unicode_normalization::UnicodeNormalization;

const WIDTH: usize = 384;
const INNER_WIDTH: usize = 4 * WIDTH;
const HEADS: usize = 12;
const HEAD_WIDTH: usize = WIDTH / HEADS;
const LAYERS: usize = 6;
/// The network has 512 positions, but upstream stops at 320 tokens.
const POSITIONS: usize = 512;
const MAX_TOKENS: usize = 320;

const UNKNOWN: usize = 100;
const START: usize = 101;
const END: usize = 102;

/// A MiniLM file that is missing or cannot be used.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error(
    "The passage model \"minilm\" {0}. Use the Slop Sans file neural.js, 46 MB. Download it with: \
     curl -LO https://raw.githubusercontent.com/context-dot-dev/slopsans/{commit}/dist/neural.js",
    commit = include_str!("../data/UPSTREAM").trim()
)]
pub struct BundleError(pub(crate) &'static str);

const DAMAGED: BundleError = BundleError("got a file with a damaged or different network");

pub(crate) struct MiniLm {
    tokenizer: Tokenizer,
    /// Each word vector is stored as bytes and one scale.
    words: Vec<i8>,
    word_scales: Vec<f32>,
    positions: Vec<f32>,
    segment: Vec<f32>,
    norm: Norm,
    layers: Vec<Layer>,
    pooler: Linear,
    classifier: Linear,
}

struct Layer {
    query: Linear,
    key: Linear,
    value: Linear,
    attention: Linear,
    attention_norm: Norm,
    inner: Linear,
    output: Linear,
    output_norm: Norm,
}

impl MiniLm {
    pub(crate) fn new(bundle: &str) -> Result<Self, BundleError> {
        let between = |start: &str, end: &str| {
            let rest = &bundle[bundle.find(start)? + start.len()..];
            Some(&rest[..rest.find(end)?])
        };
        let (vocabulary, network) = between("\nconst vocabulary=", ";\n")
            .zip(between("\nconst network=\"", "\""))
            .ok_or(BundleError("got a file that is not neural.js"))?;
        let vocabulary: Vec<String> = serde_json::from_str(vocabulary).map_err(|_| DAMAGED)?;
        let network = BASE64_STANDARD.decode(network).map_err(|_| DAMAGED)?;

        let mut weights = Weights::new(&network);
        let vocabulary_size = vocabulary.len();
        let model = Self {
            tokenizer: Tokenizer::new(vocabulary),
            words: weights.bytes(&[vocabulary_size, WIDTH])?,
            word_scales: weights.floats(&[vocabulary_size])?,
            positions: weights.floats(&[POSITIONS, WIDTH])?,
            segment: weights.floats(&[WIDTH])?,
            norm: weights.norm()?,
            layers: (0..LAYERS)
                .map(|_| {
                    Ok(Layer {
                        query: weights.linear(WIDTH, WIDTH)?,
                        key: weights.linear(WIDTH, WIDTH)?,
                        value: weights.linear(WIDTH, WIDTH)?,
                        attention: weights.linear(WIDTH, WIDTH)?,
                        attention_norm: weights.norm()?,
                        inner: weights.linear(WIDTH, INNER_WIDTH)?,
                        output: weights.linear(INNER_WIDTH, WIDTH)?,
                        output_norm: weights.norm()?,
                    })
                })
                .collect::<Result<_, _>>()?,
            pooler: weights.linear(WIDTH, WIDTH)?,
            classifier: Linear {
                weights: weights.floats(&[1, WIDTH])?,
                bias: weights.floats(&[1])?,
            },
        };
        // The special tokens have fixed numbers.
        if vocabulary_size <= END || !weights.tensors.is_empty() {
            return Err(DAMAGED);
        }
        Ok(model)
    }

    /// The probability of an AI style.
    pub(crate) fn score(&self, passage: &str) -> f32 {
        let mut x = Vec::new();
        for (position, token) in self.tokenizer.tokens(passage).into_iter().enumerate() {
            let word = &self.words[token * WIDTH..][..WIDTH];
            let place = &self.positions[position * WIDTH..][..WIDTH];
            x.extend(
                word.iter()
                    .zip(place)
                    .zip(&self.segment)
                    .map(|((&w, p), s)| f32::from(w) * self.word_scales[token] + p + s),
            );
        }
        self.norm.apply(&mut x);
        for layer in &self.layers {
            layer.apply(&mut x);
        }
        let mut pooled = self.pooler.apply(&x[..WIDTH]);
        pooled.iter_mut().for_each(|value| *value = value.tanh());
        1.0 / (1.0 + (-self.classifier.apply(&pooled)[0]).exp())
    }
}

impl Layer {
    fn apply(&self, x: &mut [f32]) {
        let attended = self.attention.apply(&self.attend(x));
        x.iter_mut().zip(attended).for_each(|(x, a)| *x += a);
        self.attention_norm.apply(x);

        let mut inner = self.inner.apply(x);
        for value in &mut inner {
            let half_root = std::f32::consts::FRAC_1_SQRT_2;
            *value *= 0.5 * (1.0 + libm::erff(*value * half_root));
        }
        let output = self.output.apply(&inner);
        x.iter_mut().zip(output).for_each(|(x, o)| *x += o);
        self.output_norm.apply(x);
    }

    /// Each token collects the values of all tokens, weighted by the match
    /// between its query and their keys. Each head does this for its own part.
    fn attend(&self, x: &[f32]) -> Vec<f32> {
        let (queries, keys, values) = (self.query.apply(x), self.key.apply(x), self.value.apply(x));
        let scale = (HEAD_WIDTH as f32).sqrt().recip();
        let mut result = vec![0.0; x.len()];
        let mut shares = vec![0.0; x.len() / WIDTH];
        for (at, part) in result
            .as_chunks_mut::<HEAD_WIDTH>()
            .0
            .iter_mut()
            .enumerate()
        {
            let head = at % HEADS * HEAD_WIDTH;
            let query = &queries[at * HEAD_WIDTH..][..HEAD_WIDTH];
            for (share, key) in shares.iter_mut().zip(keys.as_chunks::<WIDTH>().0) {
                *share = dot(query, &key[head..][..HEAD_WIDTH]) * scale;
            }
            let largest = shares.iter().copied().fold(f32::MIN, f32::max);
            shares.iter_mut().for_each(|s| *s = (*s - largest).exp());
            let total: f32 = shares.iter().sum();
            for (share, value) in shares.iter().zip(values.as_chunks::<WIDTH>().0) {
                for (part, value) in part.iter_mut().zip(&value[head..]) {
                    *part += share / total * value;
                }
            }
        }
        result
    }
}

/// A matrix with one row for each output, and a bias.
struct Linear {
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl Linear {
    fn apply(&self, x: &[f32]) -> Vec<f32> {
        let width = self.weights.len() / self.bias.len();
        let mut result = Vec::with_capacity(x.len() / width * self.bias.len());
        for x in x.chunks_exact(width) {
            let rows = self.weights.chunks_exact(width);
            result.extend(rows.zip(&self.bias).map(|(row, bias)| dot(row, x) + bias));
        }
        result
    }
}

/// Layer normalization.
struct Norm {
    scale: Vec<f32>,
    bias: Vec<f32>,
}

impl Norm {
    fn apply(&self, x: &mut [f32]) {
        for x in x.as_chunks_mut::<WIDTH>().0 {
            let mean = x.iter().sum::<f32>() / WIDTH as f32;
            let variance = x.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / WIDTH as f32;
            let factor = (variance + 1e-12).sqrt().recip();
            for ((x, scale), bias) in x.iter_mut().zip(&self.scale).zip(&self.bias) {
                *x = (*x - mean) * factor * scale + bias;
            }
        }
    }
}

/// The sum of products. All lengths here are multiples of 16, and the separate
/// sums let the compiler use vector instructions.
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sums = [0.0; 16];
    for (a, b) in a.as_chunks::<16>().0.iter().zip(b.as_chunks::<16>().0) {
        for lane in 0..16 {
            sums[lane] += a[lane] * b[lane];
        }
    }
    sums.iter().sum()
}

/// BERT WordPiece without case or accents, like upstream
/// `training/neural-browser.js`.
struct Tokenizer {
    vocabulary: HashMap<String, usize>,
    removed: Regex,
    piece: Regex,
}

impl Tokenizer {
    fn new(vocabulary: Vec<String>) -> Self {
        let regex = |pattern| Regex::new(pattern).expect("the pattern is valid");
        Self {
            vocabulary: vocabulary.into_iter().zip(0..).collect(),
            removed: regex(r"[\p{Mn}\x00-\x08\x0b\x0c\x0e-\x1f\x7f\u{FFFD}]"),
            // One punctuation mark or Chinese character, or a run of others.
            piece: regex(r"[!-/:-@\[-`{-~\p{P}\p{Han}]|[^\s\u{FEFF}!-/:-@\[-`{-~\p{P}\p{Han}]+"),
        }
    }

    fn tokens(&self, text: &str) -> Vec<usize> {
        let text: String = text.to_lowercase().nfd().collect();
        let text = self.removed.replace_all(&text, "");
        let mut tokens = vec![START];
        for piece in self.piece.find_iter(&text) {
            match self.word_parts(piece.as_str()) {
                Some(parts) => tokens.extend(parts),
                None => tokens.push(UNKNOWN),
            }
            if tokens.len() >= MAX_TOKENS - 1 {
                break;
            }
        }
        tokens.truncate(MAX_TOKENS - 1);
        tokens.push(END);
        tokens
    }

    /// Take the longest known part again and again. The result is `None` if a
    /// part is unknown, or if the word has more than 100 UTF-16 units.
    fn word_parts(&self, word: &str) -> Option<Vec<usize>> {
        if word.encode_utf16().count() > 100 {
            return None;
        }
        let mut parts = Vec::new();
        let mut rest = word;
        while !rest.is_empty() {
            let prefix = if parts.is_empty() { "" } else { "##" };
            let ends = rest.char_indices().rev().map(|(at, c)| at + c.len_utf8());
            let (end, part) = ends.into_iter().find_map(|end| {
                let part = self.vocabulary.get(&format!("{prefix}{}", &rest[..end]))?;
                Some((end, *part))
            })?;
            parts.push(part);
            rest = &rest[end..];
        }
        Some(parts)
    }
}

/// The weights of an ONNX file, in order. This skips the integers and single
/// numbers, which are constants of the calculation.
struct Weights<'a> {
    tensors: std::collections::VecDeque<Tensor<'a>>,
}

#[derive(Default)]
struct Tensor<'a> {
    shape: Vec<usize>,
    kind: u64,
    data: &'a [u8],
}

const FLOAT: u64 = 1;
const INT8: u64 = 3;

impl<'a> Weights<'a> {
    fn new(network: &'a [u8]) -> Self {
        // The field numbers are from onnx.proto: ModelProto.graph,
        // GraphProto.initializer, then the fields of TensorProto.
        let graphs = Fields(network).filter(|field| field.number == 7);
        let initializers = graphs
            .flat_map(|graph| Fields(graph.bytes))
            .filter(|field| field.number == 5);
        let tensors = initializers.map(|initializer| {
            let mut tensor = Tensor::default();
            for field in Fields(initializer.bytes) {
                match field.number {
                    1 => tensor.shape.push(field.integer as usize),
                    2 => tensor.kind = field.integer,
                    9 => tensor.data = field.bytes,
                    _ => {}
                }
            }
            tensor
        });
        Self {
            tensors: tensors
                .filter(|t| matches!(t.kind, FLOAT | INT8) && !t.shape.is_empty())
                .collect(),
        }
    }

    fn next(&mut self, kind: u64, size: usize, shape: &[usize]) -> Result<&'a [u8], BundleError> {
        self.tensors
            .pop_front()
            .filter(|t| t.kind == kind && t.shape == shape)
            .filter(|t| t.data.len() == size * shape.iter().product::<usize>())
            .map(|tensor| tensor.data)
            .ok_or(DAMAGED)
    }

    fn bytes(&mut self, shape: &[usize]) -> Result<Vec<i8>, BundleError> {
        let data = self.next(INT8, 1, shape)?;
        Ok(data.iter().map(|byte| byte.cast_signed()).collect())
    }

    fn floats(&mut self, shape: &[usize]) -> Result<Vec<f32>, BundleError> {
        let data = self.next(FLOAT, 4, shape)?;
        let (numbers, _) = data.as_chunks::<4>();
        Ok(numbers
            .iter()
            .map(|bytes| f32::from_le_bytes(*bytes))
            .collect())
    }

    /// Each row is stored as bytes and one scale.
    fn linear(&mut self, input: usize, output: usize) -> Result<Linear, BundleError> {
        let bytes = self.bytes(&[output, input])?;
        let scales = self.floats(&[output])?;
        let rows = bytes.chunks_exact(input).zip(scales);
        Ok(Linear {
            weights: rows
                .flat_map(|(row, scale)| row.iter().map(move |&byte| f32::from(byte) * scale))
                .collect(),
            bias: self.floats(&[output])?,
        })
    }

    fn norm(&mut self) -> Result<Norm, BundleError> {
        Ok(Norm {
            scale: self.floats(&[WIDTH])?,
            bias: self.floats(&[WIDTH])?,
        })
    }
}

/// The fields of one protobuf message. Damaged data ends the list.
struct Fields<'a>(&'a [u8]);

#[derive(Default)]
struct Field<'a> {
    number: u64,
    integer: u64,
    bytes: &'a [u8],
}

impl<'a> Iterator for Fields<'a> {
    type Item = Field<'a>;

    fn next(&mut self) -> Option<Field<'a>> {
        let tag = self.varint()?;
        let mut field = Field {
            number: tag >> 3,
            ..Field::default()
        };
        let length = match tag & 7 {
            0 => {
                field.integer = self.varint()?;
                return Some(field);
            }
            2 => usize::try_from(self.varint()?).ok()?,
            _ => return None,
        };
        (field.bytes, self.0) = self.0.split_at_checked(length)?;
        Some(field)
    }
}

impl Fields<'_> {
    fn varint(&mut self) -> Option<u64> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let (&byte, rest) = self.0.split_first()?;
            self.0 = rest;
            value |= u64::from(byte & 0x7F) << shift;
            if byte < 0x80 {
                return Some(value);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Write one protobuf field with bytes.
    fn field(number: u8, bytes: &[u8]) -> Vec<u8> {
        let mut result = vec![number << 3 | 2];
        let mut length = bytes.len();
        while length >= 0x80 {
            result.push(length as u8 | 0x80);
            length >>= 7;
        }
        result.push(length as u8);
        result.extend(bytes);
        result
    }

    /// A bundle with the shape of the real one, in which all weights are 0
    /// except the last bias.
    fn bundle(bias: f32) -> String {
        let vocabulary: Vec<String> = (0..=END).map(|n| format!("word{n}")).collect();
        let mut graph = Vec::new();
        let mut tensor = |kind: u64, shape: &[usize], last: &[u8]| {
            let size = if kind == FLOAT { 4 } else { 1 };
            let mut data = vec![0; size * shape.iter().product::<usize>()];
            let start = data.len() - last.len();
            data[start..].copy_from_slice(last);
            let mut bytes = Vec::new();
            for &length in shape {
                bytes.push(1 << 3);
                let mut length = length;
                while length >= 0x80 {
                    bytes.push(length as u8 | 0x80);
                    length >>= 7;
                }
                bytes.push(length as u8);
            }
            bytes.extend([2 << 3, kind as u8]);
            bytes.extend(field(9, &data));
            graph.extend(field(5, &bytes));
        };
        // The real file has single numbers between the weights.
        tensor(FLOAT, &[], &[]);
        tensor(INT8, &[vocabulary.len(), WIDTH], &[]);
        tensor(FLOAT, &[vocabulary.len()], &[]);
        tensor(FLOAT, &[POSITIONS, WIDTH], &[]);
        tensor(FLOAT, &[WIDTH], &[]);
        let mut parts = vec![None];
        for _ in 0..LAYERS {
            parts.extend([Some((WIDTH, WIDTH)); 4]);
            parts.push(None);
            parts.extend([Some((WIDTH, INNER_WIDTH)), Some((INNER_WIDTH, WIDTH)), None]);
        }
        parts.push(Some((WIDTH, WIDTH)));
        for part in parts {
            if let Some((input, output)) = part {
                tensor(INT8, &[output, input], &[]);
                tensor(FLOAT, &[output], &[]);
                tensor(FLOAT, &[output], &[]);
            } else {
                tensor(FLOAT, &[WIDTH], &[]);
                tensor(FLOAT, &[WIDTH], &[]);
            }
        }
        tensor(FLOAT, &[1, WIDTH], &[]);
        tensor(FLOAT, &[1], &bias.to_le_bytes());
        format!(
            "\nconst vocabulary={};\nconst network=\"{}\"\n",
            serde_json::to_string(&vocabulary).unwrap(),
            BASE64_STANDARD.encode(field(7, &graph))
        )
    }

    #[test]
    fn reads_the_weights_in_order() {
        let model = MiniLm::new(&bundle(1.5)).ok().unwrap();
        // Without other weights, only the last bias remains.
        let expected = 1.0 / (1.0 + (-1.5_f32).exp());
        assert!((model.score("word1 word2 unknown") - expected).abs() < 1e-6);
        assert!((model.score("") - expected).abs() < 1e-6);
    }

    #[test]
    fn a_damaged_file_is_an_error() {
        let good = bundle(0.0);
        let network = good.find("const network=").unwrap() + 15;
        let cut = |from: usize, to: usize| format!("{}{}", &good[..from], &good[to..]);
        for (name, bad) in [
            ("a part is missing", cut(network + 4_000, good.len() - 2)),
            ("the network is empty", cut(network, good.len() - 2)),
            ("not base64", good.replace("network=\"", "network=\"!")),
            ("a missing word", good.replace("\"word1\",", "")),
            ("not JSON", good.replace("[\"word0\"", "[word0")),
        ] {
            assert_eq!(MiniLm::new(&bad).err(), Some(DAMAGED), "{name}");
        }
    }

    #[test]
    fn splits_words_like_bert() {
        let vocabulary = ["un", "##stop", "##pable", "cafe", "!", "日"];
        let tokenizer = Tokenizer::new(vocabulary.map(str::to_owned).to_vec());
        let tokens = tokenizer.tokens("UNstoppable café!日 unknown");
        assert_eq!(tokens, [START, 0, 1, 2, 3, 4, 5, UNKNOWN, END]);
        assert_eq!(tokenizer.tokens(&"!".repeat(900)).len(), MAX_TOKENS);
        assert_eq!(
            tokenizer.tokens(&"un".repeat(51)),
            [START, UNKNOWN, END],
            "a word over 100 characters is unknown"
        );
    }
}
