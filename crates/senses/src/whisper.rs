//! Speech to words, each with the moment it is said. The model is OpenAI's whisper (MIT) as two
//! ONNX files and their word list in one folder; the program runs it itself, on this machine.
//!
//! The sound is given in windows of up to 30 s that begin and end in a pause, so no word is cut in
//! two and silence, which makes whisper invent sentences, is never listened to. Every window stands
//! alone: a mistake in one is not carried into the next.

use crate::mel::{COLUMNS, HOP, log_mel};
use crate::open::{LATER, elastic, even, laid_open};
use crate::voice;
use editing::breaks;
pub use editing::facts::Word;
use editing::pace;
use rten::{Model, NodeId, RunOptions, ThreadPool, Value, ValueOrView};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use serde_json::Value as Json;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex, mpsc};

mod follow;
pub use follow::Sung;

/// The files a model's folder holds.
pub const FILES: [&str; 5] = [
    "encoder_model_quantized.onnx",
    "decoder_model_merged_quantized.onnx",
    "vocab.json",
    "config.json",
    "generation_config.json",
];
const RATE: f64 = 16000.0;
/// The longest window, a little under what the model takes.
const WINDOW: f64 = 29.0;
/// A silence longer than this ends a window even when there is room left in it.
const LONG_SILENCE: f64 = 4.0;
/// Heard before and after a window's speech.
const MARGIN: f64 = 0.2;
/// Seconds of silence the encoder is given after a window's sound: it was taught with sounds that end in one.
const SPARE: f64 = 4.0;
/// Tokens one window can hold (whisper's own limit is 224).
const MOST_TOKENS: usize = 220;
/// Windows that are heard at the same time, at most: each needs about 300 MB while it is.
const AT_ONCE: usize = 4;

#[derive(Clone, Debug, Default)]
pub struct Heard {
    pub language: String,
    pub words: Vec<Word>,
}

/// What is listened to.
#[derive(Clone, Copy)]
pub struct Track<'a> {
    /// 16 kHz, one channel.
    pub pcm: &'a [f32],
    /// Where somebody speaks in it: [`voice::chances`].
    pub chances: &'a [f32],
    /// Only the windows in these stretches are listened to, all of them when there is none. What is heard
    /// in a window is what is heard in it when all of the track is listened to, and the times stay those
    /// of the track.
    pub within: &'a [(f64, f64)],
}

impl Track<'_> {
    /// The windows it is listened to in, the silence between them left out.
    pub fn windows(&self) -> Vec<(f64, f64)> {
        windows(self.chances, self.pcm.len() as f64 / RATE)
    }
}

/// How to listen, beyond the language.
#[derive(Clone, Debug, Default)]
pub struct Manner {
    /// Text taken for said just before: whisper goes on in its manner.
    pub before: String,
    /// What somebody says who hesitates, which whisper leaves out of what it writes: the words as they stand
    /// in a text, and by how much each is preferred in doubt (added to its logit). They come back with their
    /// sound's own beginning and end.
    pub rather: Vec<String>,
    pub by: f32,
}

/// [`Manner`] in tokens.
#[derive(Default)]
struct Leaning {
    before: Vec<i32>,
    rather: Vec<usize>,
    by: f32,
}

pub struct Listener {
    encoder: Model,
    decoder: Model,
    /// Where the decoder is laid open: which of the values it remembers never change from word to word, and
    /// the input each is handed over at, in the shape it is used in.
    shaped: Vec<(usize, NodeId)>,
    /// Where the encoder takes as much sound as there is: the input its table of positions goes in at, and
    /// that table, a row for each 20 ms.
    positions: Option<(NodeId, NdTensor<f32, 2>)>,
    bands: usize,
    layers: usize,
    heads: usize,
    head_width: usize,
    /// (layer, head) pairs that follow the sound word by word
    align: Vec<(usize, usize)>,
    /// the bytes of each token
    pieces: Vec<Vec<u8>>,
    languages: Vec<(String, i32)>,
    never: Vec<usize>,
    never_first: Vec<usize>,
    start: i32,
    end: i32,
    transcribe: i32,
    no_times: i32,
    /// begins what is said before a window
    previous: i32,
}

/// A window's tokens: which, how sure, and when each begins and ends.
struct Tokens {
    ids: Vec<i32>,
    sure: Vec<f32>,
    spans: Vec<(f64, f64)>,
}

/// GPT-2's way of writing any byte as a printable character, backwards.
fn byte_of_char() -> HashMap<char, u8> {
    let printable = |b: u32| matches!(b, 33..=126 | 161..=172 | 174..=255);
    let mut spare = 256;
    (0..256u32)
        .map(|b| {
            let c = if printable(b) {
                b
            } else {
                spare += 1;
                spare - 1
            };
            (char::from_u32(c).unwrap_or(' '), b as u8)
        })
        .collect()
}

/// The row `at` and the last row of a turn's logits.
fn end_rows(v: Value, at: usize) -> Result<(Vec<f32>, Vec<f32>), String> {
    let t: NdTensor<f32, 3> = v.try_into().map_err(|e| format!("logits: {e}"))?;
    let [_, rows, width] = t.shape();
    let all = t.to_vec();
    let row = |i: usize| all[i * width..(i + 1) * width].to_vec();
    Ok((row(at.min(rows - 1)), row(rows - 1)))
}

/// `text` in the pieces of a word list, the longest that fits each time.
fn in_pieces(text: &str, pieces: &[Vec<u8>]) -> Vec<i32> {
    let known: HashMap<&[u8], i32> = pieces
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(i, p)| (p.as_slice(), i as i32))
        .collect();
    let longest = pieces.iter().map(Vec::len).max().unwrap_or(0);
    let (mut out, mut rest) = (vec![], text.as_bytes());
    while !rest.is_empty() {
        let fits = (1..=longest.min(rest.len())).rev();
        let found = fits.filter_map(|n| Some((n, *known.get(&rest[..n])?)));
        let (n, id) = found
            .into_iter()
            .next()
            .map_or((1, None), |(n, i)| (n, Some(i)));
        out.extend(id);
        rest = &rest[n..];
    }
    out
}

fn best(row: &[f32]) -> usize {
    (0..row.len())
        .max_by(|a, b| row[*a].total_cmp(&row[*b]))
        .unwrap_or(0)
}

/// The share of the whole a row's `i` stands for, after softmax.
fn chance(row: &[f32], i: usize) -> f32 {
    let top = row.iter().copied().fold(f32::MIN, f32::max);
    let sum: f32 = row.iter().map(|v| (v - top).exp()).sum();
    (row[i] - top).exp() / sum
}

/// Whether what was heard is what whisper says when nobody speaks ("you", "Thank you."): it takes the
/// window for silent, or a few words come without any certainty. `average`: the mean log chance of
/// the tokens.
fn invented(silent: f32, average: f32, tokens: usize) -> bool {
    (silent > 0.6 && average < -0.7)
        || (silent > 0.85 && tokens < 6)
        || (tokens < 6 && average < -1.6)
}

/// Whether the end of `ids` says the same thing over and over, and how much of it to keep.
fn loops(ids: &[i32]) -> Option<usize> {
    (1..=16).find_map(|period| {
        let times = if period < 3 { 8 } else { 4 };
        let n = period * times;
        let tail = &ids[ids.len().checked_sub(n)?..];
        tail.iter()
            .zip(&tail[period..])
            .all(|(a, b)| a == b)
            .then_some(ids.len() - n + period)
    })
}

/// When each row of `m` (rows x columns, higher where they belong together) begins: the cheapest
/// way through that only goes forward.
fn walk(m: &[f32], rows: usize, columns: usize) -> Vec<usize> {
    let wide = columns + 1;
    let mut cost = vec![f32::INFINITY; (rows + 1) * wide];
    let mut from = vec![0u8; (rows + 1) * wide];
    cost[0] = 0.0;
    for r in 1..=rows {
        for c in 1..=columns {
            let (both, up, left) = (
                cost[(r - 1) * wide + c - 1],
                cost[(r - 1) * wide + c],
                cost[r * wide + c - 1],
            );
            let (way, least) = if both < up && both < left {
                (0, both)
            } else if up < both && up < left {
                (1, up)
            } else {
                (2, left)
            };
            cost[r * wide + c] = least - m[(r - 1) * columns + c - 1];
            from[r * wide + c] = way;
        }
    }
    let (mut r, mut c) = (rows, columns);
    let mut begins = vec![0; rows];
    while r > 0 && c > 0 {
        begins[r - 1] = c - 1;
        match from[r * wide + c] {
            0 => (r, c) = (r - 1, c - 1),
            1 => r -= 1,
            _ => c -= 1,
        }
    }
    begins
}

/// Whole stretches of speech put together up to [`WINDOW`] seconds, with a silence between two of them. A
/// stretch longer than that is divided where the voice is weakest, and then there is none.
pub fn stretches(chances: &[f32]) -> Vec<(f64, f64)> {
    let step = voice::STEP as f64 / RATE;
    let mut parts = vec![];
    for (mut a, b) in voice::spans(chances, 0.25, 0.1) {
        while b - a > WINDOW {
            let (from, to) = (
                ((a + 0.6 * WINDOW) / step) as usize,
                ((a + WINDOW) / step) as usize,
            );
            let weakest = (from..to.min(chances.len()))
                .min_by(|x, y| chances[*x].total_cmp(&chances[*y]))
                .unwrap_or(to);
            let cut = (weakest as f64 + 0.5) * step;
            parts.push((a, cut));
            a = cut;
        }
        parts.push((a, b));
    }
    let mut out: Vec<(f64, f64)> = vec![];
    for (a, b) in parts {
        match out.last_mut() {
            Some(w) if b - w.0 <= WINDOW && a - w.1 <= LONG_SILENCE => w.1 = b,
            _ => out.push((a, b)),
        }
    }
    out
}

/// The windows to listen to: the [`stretches`], each with a little of the silence round it.
fn windows(chances: &[f32], seconds: f64) -> Vec<(f64, f64)> {
    let out = stretches(chances);
    let n = out.len();
    (0..n)
        .map(|i| {
            let before = if i > 0 { out[i - 1].1 } else { 0.0 };
            let after = if i + 1 < n { out[i + 1].0 } else { seconds };
            // the margin never reaches into the neighbour's words
            (
                (out[i].0 - MARGIN).max(before.min(out[i].0)),
                (out[i].1 + MARGIN).min(after.max(out[i].1)),
            )
        })
        .collect()
}

/// The windows that tell the language: the first, and when that leaves a doubt some from all over the track.
fn spread(windows: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let n = windows.len();
    let mut out: Vec<usize> = vec![];
    for i in [0, n / 2, n.saturating_sub(1), n / 4, 3 * n / 4] {
        if i < n && !out.contains(&i) {
            out.push(i);
        }
    }
    out.into_iter().map(|i| windows[i]).collect()
}

/// The language several windows speak for together: `told`, the chance of each language in each. Whisper
/// takes English with an accent for the language of the accent, and unclear English for Welsh: 5 of 32
/// meetings held in English. But it keeps English in mind, at 13 to 40 % in every window, where somebody
/// who does speak Dutch or Welsh leaves it under 2 %. So another language has to be ten times as likely: over all
/// windows it was at most 3 times in that English, and 37 times or more in 36 talks in 12 other languages.
fn spoken(told: &[Vec<f32>], english: Option<usize>) -> Option<usize> {
    const CLEARLY: f32 = 10.0;
    let n = told.first()?.len();
    // a window that is certain of a wrong one does not outvote all the others by itself
    let of = |l: usize| told.iter().map(|t| t[l].max(1e-3).ln()).sum::<f32>() / told.len() as f32;
    let all: Vec<f32> = (0..n).map(of).collect();
    let first = best(&all);
    english
        .filter(|e| all[first] - all[*e] < CLEARLY.ln())
        .or(Some(first))
}

/// Seconds of voice without a word that are worth a second question; an "um" is shorter.
const SKIPPED: f64 = 0.7;
/// Nobody says one word for longer: a single "um" that is said to last till the window ends covers nothing.
const LONGEST: f64 = 1.5;

/// The stretches of `from..to` in which somebody certainly speaks and no word was written down.
fn skipped(speaking: &[bool], words: &[Word], from: f64, to: f64) -> Vec<(f64, f64)> {
    let step = voice::STEP as f64 / RATE;
    // from, to, and the seconds of voice in between
    let mut out: Vec<(f64, f64, f64)> = vec![];
    let voiced = speaking.iter().enumerate().filter(|(_, v)| **v);
    for t in voiced.map(|(i, _)| (i as f64 + 0.5) * step) {
        let told = |w: &Word| w.start - 0.25 < t && t < w.end.min(w.start + LONGEST) + 0.25;
        if t < from || t > to || words.iter().any(told) {
            continue;
        }
        let between = |a: f64| words.iter().any(|w| a < w.start && w.start < t);
        match out.last_mut() {
            Some(s) if t - s.1 < 2.0 && !between(s.1) => (s.1, s.2) = (t, s.2 + step),
            _ => out.push((t, t, step)),
        }
    }
    out.retain(|s| s.2 >= SKIPPED);
    out.iter()
        .map(|s| ((s.0 - MARGIN).max(from), (s.1 + MARGIN).min(to)))
        .collect()
}

/// The names of what the decoder remembers: four for each layer, its own half first.
fn memories(of: &str, layers: usize) -> Vec<String> {
    let of_a_layer = |l: usize| {
        ["decoder", "encoder"]
            .into_iter()
            .flat_map(move |side| ["key", "value"].map(|kv| format!("{of}.{l}.{side}.{kv}")))
    };
    (0..layers).flat_map(of_a_layer).collect()
}

/// Whether the value at `i` of [`memories`] grows with every word; the encoder's half never changes.
fn own_half(i: usize) -> bool {
    i % 4 < 2
}

impl Listener {
    /// The model in `folder` ([`FILES`]); what is wrong with it, otherwise.
    pub fn open(folder: &Path) -> Result<Listener, String> {
        let bytes_of =
            |name: &str| std::fs::read(folder.join(name)).map_err(|e| format!("{name}: {e}"));
        let model = |name: &str, raw| Model::load(raw).map_err(|e| format!("{name}: {e}"));
        let json = |name: &str| -> Result<Json, String> {
            let raw = std::fs::read(folder.join(name)).map_err(|e| format!("{name}: {e}"))?;
            serde_json::from_slice(&raw).map_err(|e| format!("{name}: {e}"))
        };
        let (config, how, vocab) = (
            json("config.json")?,
            json("generation_config.json")?,
            json("vocab.json")?,
        );
        let number = |v: &Json, what: &str| {
            v.as_u64()
                .map(|n| n as usize)
                .ok_or_else(|| format!("the model's settings have no {what}"))
        };
        let ids = |v: &Json| -> Vec<usize> {
            v.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(Json::as_u64)
                        .map(|n| n as usize)
                        .collect()
                })
                .unwrap_or_default()
        };
        let end = number(&how["eos_token_id"], "eos_token_id")?;
        let bytes = byte_of_char();
        let mut pieces = vec![vec![]; end];
        for (text, id) in vocab.as_object().ok_or("vocab.json is not a word list")? {
            if let Some(p) = id.as_u64().and_then(|i| pieces.get_mut(i as usize)) {
                *p = text
                    .chars()
                    .filter_map(|c| bytes.get(&c).copied())
                    .collect();
            }
        }
        let heads = number(
            &config["decoder_attention_heads"],
            "decoder_attention_heads",
        )?;
        let align: Vec<(usize, usize)> = how["alignment_heads"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| Some((p[0].as_u64()? as usize, p[1].as_u64()? as usize)))
                    .collect()
            })
            .unwrap_or_default();
        if align.is_empty() {
            return Err(
                "this model does not say which heads follow the sound (alignment_heads)".into(),
            );
        }
        let raw = bytes_of(FILES[0])?;
        let raw = even(&raw).unwrap_or(raw);
        let (encoder, positions) = match elastic(&raw) {
            Some(e) => {
                drop(raw);
                let encoder = model(FILES[0], e.model)?;
                let at = encoder.node_id(&e.table).map_err(|e| e.to_string())?;
                let wide = e.positions.len() / e.rows;
                let table = NdTensor::from_data([e.rows, wide], e.positions);
                (encoder, Some((at, table)))
            }
            None => (model(FILES[0], raw)?, None),
        };
        let raw = bytes_of(FILES[1])?;
        let layers = number(&config["decoder_layers"], "decoder_layers")?;
        let (decoder, shaped) = match laid_open(&raw) {
            Some(o) => {
                drop(raw);
                let decoder = model(FILES[1], o.model)?;
                let names = memories("past_key_values", layers);
                let place = |(from, to): &(String, String)| {
                    Some((
                        names.iter().position(|n| n == from)?,
                        decoder.find_node(to)?,
                    ))
                };
                let shaped: Option<Vec<_>> = o.shaped.iter().map(place).collect();
                let shaped = shaped.filter(|s| s.len() == 2 * layers);
                (
                    decoder,
                    shaped.ok_or_else(|| format!("{}: it is built another way", FILES[1]))?,
                )
            }
            None => (model(FILES[1], raw)?, vec![]),
        };
        Ok(Listener {
            encoder,
            decoder,
            shaped,
            positions,
            bands: config["num_mel_bins"].as_u64().unwrap_or(80) as usize,
            layers,
            heads,
            head_width: number(&config["d_model"], "d_model")? / heads,
            align,
            pieces,
            languages: how["lang_to_id"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| {
                            Some((
                                k.trim_matches(['<', '|', '>']).to_string(),
                                v.as_i64()? as i32,
                            ))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            never: ids(&how["suppress_tokens"]),
            never_first: ids(&how["begin_suppress_tokens"]),
            start: number(&how["decoder_start_token_id"], "decoder_start_token_id")? as i32,
            end: end as i32,
            transcribe: number(&how["task_to_id"]["transcribe"], "task_to_id")? as i32,
            no_times: number(&how["no_timestamps_token_id"], "no_timestamps_token_id")? as i32,
            previous: how["prev_sot_token_id"].as_i64().unwrap_or(0) as i32,
        })
    }

    fn leaning(&self, m: &Manner) -> Leaning {
        let mut before = in_pieces(&m.before, &self.pieces);
        before.truncate(MOST_TOKENS / 2);
        let first = |w: &String| in_pieces(w, &self.pieces).first().map(|i| *i as usize);
        let mut rather: Vec<usize> = m.rather.iter().filter_map(first).collect();
        rather.sort_unstable();
        rather.dedup();
        Leaning {
            before,
            rather,
            by: m.by,
        }
    }

    /// The languages it knows, as codes.
    pub fn languages(&self) -> Vec<&str> {
        self.languages.iter().map(|(l, _)| l.as_str()).collect()
    }

    fn names(&self, of: &str) -> Vec<String> {
        memories(of, self.layers)
    }

    /// One turn of the decoder: the wanted outputs after `ids`, given what it remembers.
    fn turn(
        &self,
        ids: &[i32],
        sound: &Value,
        memory: Option<&[Value]>,
        wanted: &[NodeId],
        on: &RunOptions,
    ) -> Result<Vec<Value>, String> {
        let id = |n: &str| self.decoder.node_id(n).map_err(|e| format!("{n}: {e}"));
        let mut inputs: Vec<(NodeId, ValueOrView)> = vec![
            (
                id("input_ids")?,
                NdTensor::from_data([1, ids.len()], ids.to_vec()).into(),
            ),
            (id("encoder_hidden_states")?, sound.into()),
            (
                id("use_cache_branch")?,
                NdTensor::from_data([1], vec![memory.is_some() as i32]).into(),
            ),
        ];
        for (i, name) in self.names("past_key_values").iter().enumerate() {
            inputs.push((
                id(name)?,
                match memory {
                    Some(m) => (&m[i]).into(),
                    None => {
                        NdTensor::<f32, 4>::from_data([1, self.heads, 0, self.head_width], vec![])
                            .into()
                    }
                },
            ));
        }
        self.decoder
            .run(inputs, wanted, Some(on.clone()))
            .map_err(|e| format!("decoder: {e}"))
    }

    /// The turn after the first of a decoder that is laid open: `fixed` is the encoder's half of what it
    /// remembers, which is handed over as it is used.
    fn later_turn(
        &self,
        ids: &[i32],
        memory: &[Value],
        fixed: &[(NodeId, Value)],
        wanted: &[NodeId],
        on: &RunOptions,
    ) -> Result<Vec<Value>, String> {
        let id = |n: &str| self.decoder.node_id(n).map_err(|e| format!("{n}: {e}"));
        let ids = NdTensor::from_data([1, ids.len()], ids.to_vec());
        let mut inputs: Vec<(NodeId, ValueOrView)> = vec![(id("input_ids")?, ids.into())];
        for (i, name) in self.names("past_key_values").iter().enumerate() {
            if own_half(i) {
                inputs.push((id(name)?, (&memory[i]).into()));
            }
        }
        inputs.extend(fixed.iter().map(|(id, v)| (*id, v.into())));
        self.decoder
            .run(inputs, wanted, Some(on.clone()))
            .map_err(|e| format!("decoder: {e}"))
    }

    /// What the encoder makes of `mel`, whose first `seconds` hold a sound.
    fn encode(&self, mel: Vec<f32>, seconds: f64, on: &RunOptions) -> Result<Value, String> {
        let failed = |e: rten::RunError| format!("encoder: {e}");
        let Some((at, table)) = &self.positions else {
            let mel = NdTensor::from_data([1, self.bands, COLUMNS], mel);
            return self
                .encoder
                .run_one(mel.view().into(), Some(on.clone()))
                .map_err(failed);
        };
        let [rows, _] = table.shape();
        let long = (((seconds + SPARE) * 50.0).ceil() as usize).min(rows);
        let part = |band: usize| mel[band * COLUMNS..][..2 * long].iter().copied();
        let part: Vec<f32> = (0..self.bands).flat_map(part).collect();
        let part = NdTensor::from_data([1, self.bands, 2 * long], part);
        let inputs = vec![
            (self.encoder.input_ids()[0], part.view().into()),
            (*at, table.slice(..long).into()),
        ];
        let out = self.encoder.output_ids()[0];
        let mut out = self
            .encoder
            .run(inputs, &[out], Some(on.clone()))
            .map_err(failed)?;
        Ok(out.remove(0))
    }

    /// The chance of each language for an encoded window.
    fn language_chances(&self, sound: &Value) -> Result<Vec<f32>, String> {
        let logits = self.decoder.node_id("logits").map_err(|e| e.to_string())?;
        let (_, row) = end_rows(
            self.turn(
                &[self.start],
                sound,
                None,
                &[logits],
                &RunOptions::default(),
            )?
            .remove(0),
            0,
        )?;
        let of: Vec<f32> = self
            .languages
            .iter()
            .map(|(_, i)| row.get(*i as usize).copied().unwrap_or(f32::MIN))
            .collect();
        Ok((0..of.len()).map(|i| chance(&of, i)).collect())
    }

    fn english(&self) -> Option<usize> {
        self.languages.iter().position(|(l, _)| l == "en")
    }

    fn tongue(&self, told: &[Vec<f32>]) -> Option<usize> {
        spoken(told, self.english())
    }

    /// Whether the first window leaves no doubt.
    fn plain(&self, told: &[Vec<f32>]) -> bool {
        let [only] = told else {
            return false;
        };
        let english = self.english().map_or(0.0, |e| only[e]);
        english > 0.6 || only[best(only)] > 0.95 && english < 0.01
    }

    /// What is said in one window. `voiced`: whether each of its 20 ms columns holds a voice.
    fn decode(
        &self,
        sound: &Value,
        language: i32,
        leaning: &Leaning,
        voiced: &[bool],
        on: &RunOptions,
    ) -> Result<Tokens, String> {
        let columns = voiced.len();
        let id = |n: &str| self.decoder.node_id(n).map_err(|e| format!("{n}: {e}"));
        let mut layers: Vec<usize> = self.align.iter().map(|a| a.0).collect();
        layers.sort_unstable();
        layers.dedup();
        let open = !self.shaped.is_empty();
        let mut names = vec!["logits".to_string()];
        names.extend(layers.iter().map(|l| format!("cross_attentions.{l}")));
        let seen_first = names.len();
        names.extend(self.names("present"));
        let wanted = names.iter().map(|n| id(n)).collect::<Result<Vec<_>, _>>()?;
        let mut later = vec![];
        if open {
            for (i, n) in names.iter().enumerate() {
                if i < seen_first || own_half(i - seen_first) {
                    later.push(id(&format!("{LATER}{n}"))?);
                }
            }
        }
        let mut fixed: Vec<(NodeId, Value)> = vec![];
        // one row for each token, saying where in the sound the next one comes from
        let mut follow: Vec<Vec<f32>> = vec![vec![]; self.align.len()];
        let mut memory: Vec<Value> = vec![];
        let (mut ids, mut sure): (Vec<i32>, Vec<f32>) = (vec![], vec![]);
        let mut silent = 0.0;
        let mut say = vec![];
        if !leaning.before.is_empty() && self.previous > 0 {
            say.push(self.previous);
            say.extend(&leaning.before);
        }
        let begins = say.len();
        say.extend([self.start, language, self.transcribe, self.no_times]);
        loop {
            let first = memory.is_empty();
            let mut out = match open && !first {
                true => self.later_turn(&say, &memory, &fixed, &later, on)?,
                false => self.turn(&say, sound, (!first).then_some(&memory[..]), &wanted, on)?,
            }
            .into_iter();
            let at = if first { begins } else { 0 };
            let (opening, mut row) = end_rows(out.next().ok_or("no logits")?, at)?;
            if first {
                // the token before "no timestamps" says "nobody speaks here"
                silent = chance(&opening, self.no_times as usize - 1);
            }
            let mut seen: Vec<NdTensor<f32, 4>> = vec![];
            for _ in &layers {
                let v = out.next().ok_or("no attention")?;
                seen.push(v.try_into().map_err(|e| format!("attention: {e}"))?);
            }
            for (kept, (layer, head)) in follow.iter_mut().zip(&self.align) {
                let t = &seen[layers.iter().position(|l| l == layer).unwrap_or(0)];
                let at = t.shape()[2] - 1;
                kept.extend((0..columns).map(|c| t[[0, *head, at, c]]));
            }
            if first {
                memory = out.collect();
                for (i, at) in &self.shaped {
                    let none = NdTensor::<f32, 1>::from_data([0], vec![]).into();
                    let v = std::mem::replace(&mut memory[*i], none);
                    let v: NdTensor<f32, 4> = v.try_into().map_err(|e| format!("memory: {e}"))?;
                    let [_, heads, columns, wide] = v.shape();
                    let v = NdTensor::from_data([heads, columns, wide], v.into_data());
                    fixed.push((*at, v.into()));
                }
            } else {
                // the encoder's half is worked out once; where the model is not laid open it comes back empty
                let own = (0..memory.len()).filter(|i| own_half(*i));
                for (i, v) in own.zip(out.enumerate().filter(|(i, _)| open || own_half(*i))) {
                    memory[i] = v.1;
                }
            }
            for i in &self.never {
                if let Some(v) = row.get_mut(*i) {
                    *v = f32::MIN;
                }
            }
            row[self.end as usize + 1..].fill(f32::MIN);
            if ids.is_empty() {
                for i in &self.never_first {
                    if let Some(v) = row.get_mut(*i) {
                        *v = f32::MIN;
                    }
                }
            }
            let mut next = best(&row);
            // the same word is not leant to twice in a row, or an "uh" would never end
            let said = |i: &usize| ids.iter().rev().take(2).any(|t| *t as usize == *i);
            if !leaning.rather.iter().any(said) {
                let most = leaning.rather.iter().copied();
                let most = most.max_by(|a, b| row[*a].total_cmp(&row[*b]));
                next = most
                    .filter(|i| row[*i] + leaning.by > row[next])
                    .unwrap_or(next);
            }
            if next as i32 == self.end || ids.len() >= MOST_TOKENS {
                break;
            }
            sure.push(chance(&row, next));
            ids.push(next as i32);
            if let Some(keep) = loops(&ids) {
                ids.truncate(keep);
                sure.truncate(keep);
                break;
            }
            say = vec![next as i32];
        }
        let average = sure.iter().map(|p| p.max(1e-6).ln()).sum::<f32>() / sure.len().max(1) as f32;
        if invented(silent, average, ids.len()) {
            (ids, sure) = (vec![], vec![]);
        }
        let rows = ids.len() + 1;
        let kept = follow.iter_mut();
        kept.for_each(|f| f.truncate(rows * columns));
        let spans = place(&self.together(&follow, rows, columns), rows, voiced);
        let seconds = |c: usize| c as f64 * 2.0 * HOP as f64 / RATE;
        Ok(Tokens {
            spans: spans[..ids.len()]
                .iter()
                .map(|(a, b)| (seconds(*a), seconds(*b)))
                .collect(),
            ids,
            sure,
        })
    }

    /// The heads' views put together: each smoothed along the sound (a median of 7) and measured
    /// against how much every token looks there, then averaged.
    fn together(&self, follow: &[Vec<f32>], rows: usize, columns: usize) -> Vec<f32> {
        let mut m = vec![0f32; rows * columns];
        for head in follow {
            let mut smooth = vec![0f32; rows * columns];
            for r in 0..rows {
                let row = &head[r * columns..(r + 1) * columns];
                for c in 0..columns {
                    let mut near: [f32; 7] = std::array::from_fn(|k| {
                        let i = c as isize + k as isize - 3;
                        let last = columns as isize - 1;
                        let i = if i < 0 {
                            -i
                        } else if i > last {
                            2 * last - i
                        } else {
                            i
                        };
                        row[i.clamp(0, last) as usize]
                    });
                    near.sort_by(f32::total_cmp);
                    smooth[r * columns + c] = near[3];
                }
            }
            for c in 0..columns {
                let of = |r: usize| smooth[r * columns + c];
                let mean = (0..rows).map(of).sum::<f32>() / rows as f32;
                let spread = ((0..rows).map(|r| (of(r) - mean).powi(2)).sum::<f32>() / rows as f32)
                    .sqrt()
                    .max(1e-9);
                for r in 0..rows {
                    m[r * columns + c] += (of(r) - mean) / spread / follow.len() as f32;
                }
            }
        }
        m
    }

    /// The characters of a window's tokens: a Japanese one can take three tokens, and one token can hold four.
    fn letters(&self, t: &Tokens) -> Vec<Sung> {
        let mut letters = vec![];
        let (mut bytes, mut begin, mut sure) = (vec![], 0.0, 1f32);
        for (i, id) in t.ids.iter().enumerate() {
            if bytes.is_empty() {
                (begin, sure) = (t.spans[i].0, 1.0);
            }
            bytes.extend(&self.pieces[*id as usize]);
            sure = sure.min(t.sure[i]);
            let end = t.spans[i].1;
            let Ok(text) = std::str::from_utf8(&bytes) else {
                if bytes.len() > 12 {
                    bytes.clear();
                }
                continue;
            };
            let n = text.chars().count().max(1) as f64;
            for (k, c) in text.chars().enumerate() {
                let at = |k: usize| begin + (end - begin) * k as f64 / n;
                letters.push(Sung {
                    text: c,
                    start: at(k),
                    end: at(k + 1),
                    sure,
                });
            }
            bytes.clear();
        }
        letters
    }

    /// The words of a window's tokens, on the window's clock.
    fn words(&self, t: &Tokens, language: &str) -> Vec<Word> {
        let letters = self.letters(t);
        let text: String = letters.iter().map(|l| l.text).collect();
        let mut out = vec![];
        let mut at = 0;
        for piece in breaks::words(&text, language) {
            let n = piece.chars().count();
            let of = &letters[at..at + n];
            at += n;
            let shown = piece.trim();
            if shown.is_empty() {
                continue;
            }
            // a mark is looked for in the silence after its word: the word ends with its last letter
            let letter = |l: &&Sung| l.text.is_alphanumeric();
            let mut real: Vec<_> = of.iter().filter(letter).collect();
            if real.is_empty() {
                real = of.iter().filter(|l| !l.text.is_whitespace()).collect();
            }
            out.push(Word {
                text: shown.to_string(),
                start: real[0].start,
                end: real[real.len() - 1].end,
                sure: real.iter().map(|l| l.sure).sum::<f32>() / real.len() as f32,
            });
        }
        out
    }

    /// Every word said in `pcm` (16 kHz, one channel). `language`: a code, or None to find out.
    /// `told` hears the seconds done and the words so far after each window.
    pub fn listen(
        &self,
        pcm: &[f32],
        language: Option<&str>,
        told: impl FnMut(f64, &[Word]),
    ) -> Result<Heard, String> {
        let track = Track {
            pcm,
            chances: &voice::chances(pcm),
            within: &[],
        };
        self.listen_so(track, language, |_| Manner::default(), told)
    }

    /// [`Listener::listen`] in the manner `how` gives for the language, once that is known.
    pub fn listen_so(
        &self,
        track: Track,
        language: Option<&str>,
        how: impl Fn(&str) -> Manner,
        mut told: impl FnMut(f64, &[Word]),
    ) -> Result<Heard, String> {
        let (pcm, chances) = (track.pcm, track.chances);
        let mut parts = track.windows();
        let all_parts = parts.clone();
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        // the last digits of a sum depend on how many cores work on it: a window gets as many when only
        // a part of the track is listened to, and what is heard in it is the same to the thousandth
        let side_by_side = parts.len().clamp(1, cores.min(AT_ONCE));
        // a window reaches a little into the silence before and after it
        let inside = |w: &(f64, f64), s: &(f64, f64)| w.1.min(s.1) - w.0.max(s.0) > 1.5 * MARGIN;
        if !track.within.is_empty() {
            parts.retain(|w| track.within.iter().any(|s| inside(w, s)));
        }
        let speaking = voice::sure(chances);
        let sample = |s: f64| ((s * RATE) as usize).min(pcm.len());
        let part = |from: f64, to: f64| &pcm[sample(from)..sample(to)];
        // the windows heard to find the language out, by where they begin
        let mut encoded: Vec<(f64, Value)> = vec![];
        let (language, code) = match language {
            Some(l) => {
                let known = self.languages.iter().find(|(k, _)| k == l).cloned();
                known.ok_or_else(|| format!("this model does not know the language {l:?}"))?
            }
            None => {
                // the same windows of the track tell it, whichever are listened to
                let mut told: Vec<Vec<f32>> = vec![];
                for (from, to) in spread(&all_parts) {
                    let mel = log_mel(part(from, to), self.bands);
                    let sound = self.encode(mel, to - from, &RunOptions::default())?;
                    told.push(self.language_chances(&sound)?);
                    encoded.push((from, sound));
                    if self.plain(&told) {
                        break;
                    }
                }
                let l = self.tongue(&told);
                l.map_or_else(Default::default, |l| self.languages[l].clone())
            }
        };
        let encoded = Mutex::new(encoded);
        let manner = how(&language);
        let wanted: Vec<String> = manner.rather.iter().map(|w| plain(w)).collect();
        let leaning = self.leaning(&manner);
        let plainly = Leaning::default();
        type Turns = (f64, Vec<f32>);
        // the words of a stretch, and where the sound changes in it, to find the ends of an "um"
        let hear = |from: f64, to: f64, known: Option<Value>, so: &Leaning, on: &RunOptions| {
            let part = part(from, to);
            let mel = log_mel(part, self.bands);
            let turns = match wanted.is_empty() {
                true => vec![],
                false => pace::changes((part.len() / HOP).min(COLUMNS), self.bands, |band, t| {
                    mel[band * COLUMNS + t]
                }),
            };
            let sound = known.map_or_else(|| self.encode(mel, to - from, on), Ok)?;
            let columns = (part.len() / HOP / 2).clamp(1, COLUMNS / 2);
            let voiced: Vec<bool> = (0..columns)
                .map(|c| {
                    let step = |s: f64| ((from + s) * RATE / voice::STEP as f64) as usize;
                    let (a, b) = (step(c as f64 * 0.02), step((c + 1) as f64 * 0.02));
                    (a..=b).any(|i| speaking.get(i) == Some(&true))
                })
                .collect();
            let tokens = self.decode(&sound, code, so, &voiced, on)?;
            let mut words = self.words(&tokens, &language);
            for w in &mut words {
                w.start += from;
                w.end = (w.end + from).min(to);
            }
            Ok::<_, String>((words, (from, turns), sound))
        };
        let window = |i: usize, on: &RunOptions| -> Result<(Vec<Word>, Vec<Turns>), String> {
            let (from, to) = parts[i];
            let known = encoded.lock().ok().and_then(|mut e| {
                let at = e.iter().position(|k| k.0 == from)?;
                Some(e.swap_remove(at).1)
            });
            let (mut words, turns, sound) = hear(from, to, known, &leaning, on)?;
            let mut turns = vec![turns];
            let mut sound = Some(sound);
            // the model sometimes passes over a sentence or two: what it said nothing about, although
            // somebody speaks, it is asked about on its own
            for (a, b) in skipped(&speaking, &words, from, to) {
                let all = words.is_empty() && a - from < 1.0 && to - b < 1.0;
                let mut more = vec![];
                if !all {
                    let (w, t, _) = hear(a, b, None, &leaning, on)?;
                    more = w;
                    turns.push(t);
                }
                // asked for every "um" it now and then says little or nothing about a talk it hears well
                let silent =
                    |w: &[Word]| skipped(&speaking, w, a, b).iter().any(|s| s.1 - s.0 > 2.0);
                if silent(&more) {
                    let plain = match sound.take().filter(|_| all) {
                        Some(s) => hear(from, to, Some(s), &plainly, on)?.0,
                        None => hear(a, b, None, &plainly, on)?.0,
                    };
                    if plain.len() > more.len() {
                        more = plain;
                    }
                }
                let at = words
                    .iter()
                    .position(|w| w.start >= a)
                    .unwrap_or(words.len());
                words.splice(at..at, more);
            }
            Ok((words, turns))
        };
        // every window stands alone, so several are heard at the same time: a word follows from the word
        // before it, and one window alone keeps only one core busy most of the time
        let at_once = parts.len().min(side_by_side);
        let next = AtomicUsize::new(0);
        let mut all: Vec<Word> = vec![];
        let mut changes: Vec<f32> = vec![];
        let (tell, listened) = mpsc::channel();
        std::thread::scope(|s| {
            for _ in 0..at_once {
                let (tell, next, window, windows) = (tell.clone(), &next, &window, parts.len());
                s.spawn(move || {
                    let mut on = RunOptions::default();
                    if side_by_side > 1 {
                        let own = ThreadPool::with_num_threads(cores / side_by_side);
                        on = on.with_thread_pool(Some(Arc::new(own)));
                    }
                    loop {
                        let i = next.fetch_add(1, Relaxed);
                        if i >= windows || tell.send((i, window(i, &on))).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(tell);
            let listened = listened; // gone with an early return, and then nobody goes on
            let mut waiting: Vec<_> = parts.iter().map(|_| None).collect();
            let mut done = 0;
            for (i, got) in listened {
                waiting[i] = Some(got?);
                while let Some((words, turns)) = waiting.get_mut(done).and_then(Option::take) {
                    for (from, t) in turns.into_iter().filter(|t| !t.1.is_empty()) {
                        let first = (from * 100.0).round() as usize;
                        changes.resize(changes.len().max(first + t.len()), 0.0);
                        changes[first..first + t.len()].copy_from_slice(&t);
                    }
                    all.extend(words);
                    told(parts[done].1, &all);
                    done += 1;
                }
            }
            Ok::<_, String>(())
        })?;
        let mut heard = Heard {
            language,
            words: all,
        };
        let said = pace::speech(pcm, chances, &heard.words);
        pace::settle(&mut heard.words, &said);
        let unspaced = breaks::unspaced(&heard.language);
        let hesitations = runs(&heard.words, &wanted, unspaced);
        let sounds = match hesitations.is_empty() {
            true => vec![],
            false => pace::sounds(pcm, &said),
        };
        for (i, j) in hesitations {
            let (a, b) = pace::hesitation(&heard.words, (i, j), &said, &sounds, &changes);
            let words = &mut heard.words;
            (words[i].start, words[j - 1].end) = (a, b);
            if let Some(k) = i.checked_sub(1) {
                words[k].end = words[k].end.min(a);
            }
            if let Some(w) = words.get_mut(j) {
                w.start = w.start.max(b);
            }
        }
        for i in 1..heard.words.len() {
            let before = heard.words[i - 1].start;
            let w = &mut heard.words[i];
            w.start = w.start.max(before);
            w.end = w.end.max(w.start);
            let start = w.start;
            let b = &mut heard.words[i - 1];
            b.end = b.end.clamp(b.start, start);
        }
        Ok(heard)
    }
}

/// A word without its marks and its capitals.
fn plain(word: &str) -> String {
    let mark = |c: char| !c.is_alphanumeric();
    word.trim_matches(mark).to_lowercase()
}

/// Where a word of `list` stands in `words`, in one piece or in up to three.
fn runs(words: &[Word], list: &[String], unspaced: bool) -> Vec<(usize, usize)> {
    let said: Vec<String> = words.iter().map(|w| plain(&w.text)).collect();
    let gap = if unspaced { "" } else { " " };
    let (mut out, mut i) = (vec![], 0);
    while i < said.len() && !list.is_empty() {
        let longest = 3.min(said.len() - i);
        let found = (1..=longest)
            .rev()
            .find(|n| !said[i].is_empty() && list.contains(&said[i..i + n].join(gap)));
        out.extend(found.map(|n| (i, i + n)));
        i += found.unwrap_or(1);
    }
    out
}

/// First and last-plus-one column of each token. `m`: how much each token (row) looks at each column.
///
/// Silence belongs to no word, so the tokens are laid over the columns that hold a voice and nothing
/// else. The model looks at a word from the end of the one before it until it is over: one that
/// reaches across a rest is said after the rest, and what it covers before it is the end of the word
/// before.
fn place(m: &[f32], rows: usize, voiced: &[bool]) -> Vec<(usize, usize)> {
    /// A rest: longer than the closed lips of a p or a small っ.
    const REST: usize = 12;
    let columns = voiced.len();
    let mut used: Vec<usize> = (0..columns).filter(|c| voiced[*c]).collect();
    if used.len() < rows {
        used = (0..columns).collect();
    }
    let n = used.len();
    let part: Vec<f32> = (0..rows)
        .flat_map(|r| used.iter().map(move |c| m[r * columns + c]))
        .collect();
    let begins = walk(&part, rows, n);
    let mut spans: Vec<(usize, usize)> = (0..rows)
        .map(|r| {
            (
                begins[r],
                begins.get(r + 1).copied().unwrap_or(n).max(begins[r]),
            )
        })
        .collect();
    let rest = |i: usize| i > 0 && i < n && used[i] - used[i - 1] > REST;
    for r in 0..rows {
        let (a, b) = spans[r];
        let mut edges = vec![a];
        edges.extend((a + 1..b).filter(|i| rest(*i)));
        edges.push(b);
        if edges.len() < 3 {
            continue;
        }
        // a moment after the rest is only the next word found a little late
        let least = (6).min((b - a) / 2).max(1);
        let best = edges
            .windows(2)
            .rfind(|e| e[1] - e[0] >= least)
            .map_or((a, b), |e| (e[0], e[1]));
        spans[r] = best;
        // before the rest: the end of the token before; after it: the start of the next
        if r > 0 && best.0 > a && spans[r - 1].1 == a && !rest(a) {
            spans[r - 1].1 = edges[1];
        }
        if r + 1 < rows && best.1 < b && !rest(b) {
            let last = edges[edges.len() - 2];
            spans[r + 1].0 = spans[r + 1].0.min(last);
        }
    }
    spans
        .into_iter()
        .map(|(a, b)| {
            let first = used[a.min(n - 1)];
            (first, if b > a { used[b - 1] + 1 } else { first })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_word_does_not_answer_for_a_whole_window() {
        // twelve seconds of talk, and all that was heard is an "um" that never ends
        let speaking = vec![true; (12.0 * RATE / voice::STEP as f64) as usize];
        let um = Word {
            text: "um".into(),
            start: 5.0,
            end: 12.0,
            sure: 1.0,
        };
        let missed = skipped(&speaking, &[um], 0.0, 12.0);
        assert_eq!(missed.len(), 2, "{missed:?}");
        assert!(missed[1].0 < 7.0 && missed[1].1 > 11.9, "{missed:?}");
    }

    #[test]
    fn english_with_an_accent_is_english() {
        // English, Welsh, Dutch, as whisper small tells them
        let told = |rows: &[[f32; 3]]| rows.iter().map(|r| r.to_vec()).collect::<Vec<_>>();
        let en = Some(0);
        let unclear = [[0.20, 0.80, 0.0], [0.26, 0.73, 0.0], [0.40, 0.59, 0.0]];
        assert_eq!(spoken(&told(&unclear), en), Some(0));
        let accent = [[0.32, 0.0, 0.66], [0.28, 0.0, 0.71], [0.12, 0.0, 0.87]];
        assert_eq!(spoken(&told(&accent), en), Some(0));
        // one window that is certain of the wrong one
        let once = [[0.02, 0.97, 0.0], [0.70, 0.28, 0.0], [0.95, 0.03, 0.0]];
        assert_eq!(spoken(&told(&once), en), Some(0));
        // who does speak Welsh, once hard to understand
        let welsh = [[0.02, 0.93, 0.0], [0.001, 0.99, 0.0], [0.34, 0.43, 0.0]];
        assert_eq!(spoken(&told(&welsh), en), Some(1));
        assert_eq!(spoken(&told(&[[0.005, 0.0, 0.98]]), en), Some(2));
        assert_eq!(spoken(&[], en), None);
    }

    #[test]
    fn the_language_is_asked_for_all_over_the_track() {
        let w: Vec<(f64, f64)> = (0..12).map(|i| (i as f64, i as f64 + 1.0)).collect();
        let from: Vec<f64> = spread(&w).iter().map(|w| w.0).collect();
        assert_eq!(from, [0.0, 6.0, 11.0, 3.0, 9.0]);
        assert_eq!(spread(&w[..2]).len(), 2);
        assert!(spread(&[]).is_empty());
    }

    #[test]
    fn a_repeating_end_is_found_and_kept_once() {
        assert_eq!(loops(&[1, 2, 3, 4, 5]), None);
        let mut ids = vec![9, 9, 7];
        for _ in 0..4 {
            ids.extend([1, 2, 3]);
        }
        assert_eq!(loops(&ids), Some(6));
        // "no no no" is something people say
        assert_eq!(loops(&[4, 5, 5, 5]), None);
    }

    #[test]
    fn a_text_is_written_in_the_longest_pieces_there_are() {
        let list = ["", "U", "m", " u", " um", ",", " umbrella", "é"];
        let list = list.map(|p| p.as_bytes().to_vec());
        assert_eq!(in_pieces("Um, um", &list), [1, 2, 5, 4]);
        // what is in no list is left out
        assert_eq!(in_pieces("é?m", &list), [7, 2]);
    }

    #[test]
    fn a_hesitation_is_found_in_one_piece_or_in_two() {
        let word = |t: &str| Word {
            text: t.into(),
            start: 0.0,
            end: 0.0,
            sure: 1.0,
        };
        let list = ["um", "you know", "えーと", "えー"].map(String::from);
        let said = ["Well,", "Um,", "you", "know,", "umbrella"].map(word);
        assert_eq!(runs(&said, &list, false), [(1, 2), (2, 4)]);
        assert_eq!(
            runs(&["えー", "と、", "本"].map(word), &list, true),
            [(0, 2)]
        );
        assert_eq!(runs(&said, &[], false), []);
    }

    #[test]
    fn a_word_out_of_nowhere_is_not_believed() {
        assert!(invented(0.9, -0.4, 2) && invented(0.1, -2.5, 1) && invented(0.7, -1.0, 40));
        assert!(!invented(0.02, -0.3, 1) && !invented(0.7, -0.2, 40));
    }

    #[test]
    fn the_cheapest_way_follows_the_bright_cells() {
        let mut m = vec![-0.1f32; 3 * 9];
        for c in 0..3 {
            m[c] = 1.0;
            m[9 + 3 + c] = 1.0;
            m[18 + 6 + c] = 1.0;
        }
        assert_eq!(walk(&m, 3, 9), [0, 3, 6]);
    }

    #[test]
    fn windows_start_and_end_in_silence() {
        let step = voice::STEP as f64 / RATE;
        let mut c = vec![0.0f32; (100.0 / step) as usize];
        let mut on = |a: f64, b: f64| {
            c[(a / step) as usize..(b / step) as usize].fill(0.9);
        };
        on(1.0, 10.0);
        on(11.0, 25.0);
        on(26.0, 35.0);
        on(60.0, 61.0);
        let w = windows(&c, 100.0);
        assert_eq!(w.len(), 3, "{w:?}");
        assert!(
            (w[0].0 - 0.8).abs() < 0.1 && (w[0].1 - 25.2).abs() < 0.1,
            "{w:?}"
        );
        assert!(w.iter().all(|(a, b)| b - a <= 30.0));
    }

    /// Rows that look at one stretch each, a little at its neighbours, on `n` columns.
    fn view(n: usize, looks: &[(usize, usize)]) -> Vec<f32> {
        looks
            .iter()
            .flat_map(|(a, b)| (0..n).map(move |c| if (*a..*b).contains(&c) { 2.0 } else { -0.2 }))
            .collect()
    }

    #[test]
    fn silence_belongs_to_no_word() {
        // voice at 5..30 and 80..120; the second word starts after the rest
        let voiced: Vec<bool> = (0..150)
            .map(|c| (5..30).contains(&c) || (80..120).contains(&c))
            .collect();
        let s = place(&view(150, &[(5, 30), (80, 119), (119, 120)]), 3, &voiced);
        assert_eq!(s, [(5, 30), (80, 119), (119, 120)]);
    }

    #[test]
    fn a_word_across_a_rest_stays_where_it_is_said() {
        // "is" drawn out over 60..75, "looking" at 122..135 but begun too early in the model's view
        let voiced: Vec<bool> = (0..200)
            .map(|c| (0..30).contains(&c) || (60..75).contains(&c) || (122..170).contains(&c))
            .collect();
        let m = view(200, &[(0, 30), (30, 68), (68, 135), (135, 169), (169, 170)]);
        let s = place(&m, 5, &voiced);
        assert_eq!(s, [(0, 30), (60, 75), (122, 135), (135, 169), (169, 170)]);
    }

    #[test]
    fn a_sentence_the_model_passed_over_is_found() {
        let step = voice::STEP as f64 / RATE;
        let spoken =
            |t: f64| (1.0..3.0).contains(&t) || (5.0..7.0).contains(&t) || (8.0..8.3).contains(&t);
        let speaking: Vec<bool> = (0..320).map(|i| spoken((i as f64 + 0.5) * step)).collect();
        let word = |start: f64, end: f64| Word {
            text: "w".into(),
            start,
            end,
            sure: 1.0,
        };
        let s = skipped(&speaking, &[word(1.0, 2.0), word(2.1, 2.9)], 0.0, 10.0);
        // the second stretch whole; the short sound after it belongs to it, being so near
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(s[0].0 < 5.0 && s[0].1 > 7.0, "{s:?}");
        assert!(skipped(&speaking, &[word(1.0, 2.9), word(5.1, 6.9)], 0.0, 10.0).is_empty());
    }
}
