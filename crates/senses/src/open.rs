//! The two halves of the speech model, made to do nothing twice and nothing in vain. [`elastic`] is about the
//! encoder, [`laid_open`] about the decoder.
//!
//! The decoder, laid open. Its file holds two graphs in one "if": one for the first word of a
//! window and one for every word after it, and nothing of what is inside an "if" can be worked out ahead. The
//! second one begins by copying what the encoder found (110 MB) into another shape, for each word anew: half
//! of the time a word takes. Here both graphs stand side by side in one, the names of the second begin with
//! [`LATER`], and the copies are gone: whoever runs it hands those values over in their shape, once.
//!
//! The file is ONNX, which is a protobuf message: a list of fields, each with its number and its bytes. What
//! is not about the "if" is passed on as it is.

use std::collections::HashSet;

/// What the names of the second graph begin with.
pub const LATER: &str = "later/";

/// A model as it is read now, and what it wants in place of the encoder's half of its memory: the name of
/// each of those inputs, and the name to hand it over under, without its first dimension.
pub struct Open {
    pub model: Vec<u8>,
    pub shaped: Vec<(String, String)>,
}

/// One field of a message: its number, what is in it, and all of it as it stands in the file.
struct Field<'a> {
    number: u64,
    /// Nothing for a plain number.
    inside: Option<&'a [u8]>,
    whole: &'a [u8],
}

impl Field<'_> {
    /// The numbers in it: one, or several one after the other.
    fn numbers(&self) -> Option<Vec<i64>> {
        let (b, mut at) = match self.inside {
            Some(b) => (b, 0),
            None => {
                let mut at = 0;
                number(self.whole, &mut at)?;
                (self.whole, at)
            }
        };
        let mut out = vec![];
        while at < b.len() {
            out.push(number(b, &mut at)? as i64);
        }
        Some(out)
    }
}

fn number(b: &[u8], at: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *b.get(*at)?;
        *at += 1;
        v |= ((byte & 0x7f) as u64) << shift;
        if byte < 0x80 {
            return Some(v);
        }
    }
    None
}

fn fields(b: &[u8]) -> Option<Vec<Field<'_>>> {
    let (mut out, mut at) = (vec![], 0);
    while at < b.len() {
        let from = at;
        let tag = number(b, &mut at)?;
        let mut inside = None;
        match tag & 7 {
            0 => {
                number(b, &mut at)?;
            }
            1 => at += 8,
            5 => at += 4,
            2 => {
                let long = usize::try_from(number(b, &mut at)?).ok()?;
                let to = at.checked_add(long)?;
                inside = Some(b.get(at..to)?);
                at = to;
            }
            _ => return None,
        }
        let whole = b.get(from..at)?;
        out.push(Field {
            number: tag >> 3,
            inside,
            whole,
        });
    }
    Some(out)
}

fn write_number(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn write(out: &mut Vec<u8>, field: u64, inside: &[u8]) {
    write_number(out, field << 3 | 2);
    write_number(out, inside.len() as u64);
    out.extend_from_slice(inside);
}

fn text(f: &Field) -> Option<String> {
    String::from_utf8(f.inside?.to_vec()).ok()
}

/// The texts of the fields `of` in a message.
fn texts(b: &[u8], of: u64) -> Option<Vec<String>> {
    fields(b)?
        .iter()
        .filter(|f| f.number == of)
        .map(text)
        .collect()
}

/// `b` with the texts in its fields `of` put another way.
fn renamed(b: &[u8], of: &[u64], name: impl Fn(&str) -> String) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(b.len() + 64);
    for f in fields(b)? {
        if of.contains(&f.number) {
            write(&mut out, f.number, name(&text(&f)?).as_bytes());
        } else {
            out.extend_from_slice(f.whole);
        }
    }
    Some(out)
}

// the numbers of the fields, as onnx.proto3 has them
const GRAPH: u64 = 7;
const NODE: u64 = 1;
const TENSOR: u64 = 5;
const INPUT: u64 = 11;
const OUTPUT: u64 = 12;
const KNOWN: u64 = 13;
/// Of a node: what goes in, what comes out, its name, its kind and its settings.
const IN: u64 = 1;
const OUT: u64 = 2;
const NAME: u64 = 3;
const KIND: u64 = 4;
const SETTING: u64 = 5;
/// Of a setting: its name and the graph in it; and where a tensor's name is.
const CALLED: u64 = 1;
const INNER: u64 = 6;
const TENSOR_NAME: u64 = 8;

/// An encoder that works out as much sound as it is given, in place of thirty seconds each time: a word of a
/// second took as long as half a minute of them. How long the sound is stood in two places of the file: in
/// the table of positions, of which only the beginning is handed over now, and in the shapes.
pub struct Elastic {
    pub model: Vec<u8>,
    /// The name the table is handed over under, its rows, and all of it.
    pub table: String,
    pub rows: usize,
    pub positions: Vec<f32>,
}

/// The encoder made [`Elastic`]; nothing where it is built another way, and then it is run as it is.
pub fn elastic(model: &[u8]) -> Option<Elastic> {
    let all = fields(model)?;
    let graph = fields(all.iter().find(|f| f.number == GRAPH)?.inside?)?;
    let tensors = || graph.iter().filter(|f| f.number == TENSOR);
    let mut tables = tensors()
        .filter_map(|t| Tensor::read(t.inside?))
        .filter(|t| {
            t.name.ends_with("embed_positions.weight") && t.kind == FLOAT && t.shape.len() == 2
        });
    let (table, None) = (tables.next()?, tables.next()) else {
        return None;
    };
    let (rows, wide) = (table.shape[0], table.shape[1]);
    let positions: Vec<f32> = table
        .raw?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    if rows < 2 || wide < 1 || positions.len() as i64 != rows.checked_mul(wide)? {
        return None;
    }
    let mut out = Vec::with_capacity(model.len());
    let mut freed = 0;
    for f in &graph {
        let tensor = match f.number {
            TENSOR => Tensor::read(f.inside?),
            _ => None,
        };
        let Some(t) = tensor else {
            out.extend_from_slice(f.whole);
            continue;
        };
        if t.name == table.name {
            continue;
        }
        let shape = t.numbers().filter(|n| n.len() > 2 && n.contains(&rows));
        let Some(shape) = shape else {
            out.extend_from_slice(f.whole);
            continue;
        };
        // one window at a time: what was free to be anything is known, and the length is what is free now
        let shape = match shape[..] {
            [-1, n, m] if n == rows && m == rows => vec![0, 0, 0],
            [-1, n, w] if n == rows && w == wide => vec![1, -1, w],
            [-1, n, w] if n == rows && w > 0 && wide % w == 0 => vec![wide / w, -1, w],
            [-1, n, h, w] if n == rows => vec![1, -1, h, w],
            [-1, h, n, w] if n == rows => vec![1, h, -1, w],
            _ => return None,
        };
        let mut b = vec![
            DIMENSION as u8 * 8,
            shape.len() as u8,
            KIND_OF_TENSOR as u8 * 8,
            WHOLE as u8,
        ];
        write(&mut b, TENSOR_NAME, t.name.as_bytes());
        let raw: Vec<u8> = shape.iter().flat_map(|n: &i64| n.to_le_bytes()).collect();
        write(&mut b, RAW, &raw);
        write(&mut out, TENSOR, &b);
        freed += 1;
    }
    if freed == 0 {
        return None;
    }
    let mut input = vec![];
    write(&mut input, CALLED, table.name.as_bytes());
    write(&mut input, 2, &[0x0a, 2, 8, 1]);
    write(&mut out, INPUT, &input);
    Some(Elastic {
        model: with_graph(&all, &out),
        table: table.name,
        rows: rows as usize,
        positions,
    })
}

// of a tensor: its dimensions, what its numbers are, and the numbers, as bytes or one by one
const DIMENSION: u64 = 1;
const KIND_OF_TENSOR: u64 = 2;
const NUMBERS: u64 = 7;
const RAW: u64 = 9;
const FLOAT: u64 = 1;
const WHOLE: u64 = 7;

struct Tensor<'a> {
    name: String,
    shape: Vec<i64>,
    kind: u64,
    raw: Option<&'a [u8]>,
    listed: Vec<i64>,
}

impl Tensor<'_> {
    fn read(b: &[u8]) -> Option<Tensor<'_>> {
        let mut t = Tensor {
            name: String::new(),
            shape: vec![],
            kind: 0,
            raw: None,
            listed: vec![],
        };
        for f in fields(b)? {
            match f.number {
                DIMENSION => t.shape.extend(f.numbers()?),
                KIND_OF_TENSOR => t.kind = *f.numbers()?.first()? as u64,
                NUMBERS => t.listed.extend(f.numbers()?),
                TENSOR_NAME => t.name = text(&f)?,
                RAW => t.raw = f.inside,
                _ => {}
            }
        }
        Some(t)
    }

    /// The whole numbers in it.
    fn numbers(&self) -> Option<Vec<i64>> {
        (self.kind == WHOLE && self.shape.len() == 1).then(|| match self.raw {
            Some(r) => r
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| i64::from_le_bytes(*b))
                .collect(),
            None => self.listed.clone(),
        })
    }
}

/// The model with another graph in it.
fn with_graph(all: &[Field], graph: &[u8]) -> Vec<u8> {
    let mut whole = Vec::with_capacity(graph.len() + 1024);
    for f in all {
        match f.number {
            GRAPH => write(&mut whole, GRAPH, graph),
            _ => whole.extend_from_slice(f.whole),
        }
    }
    whole
}

/// The model laid open; nothing where it is built another way, and then it is run as it is.
pub fn laid_open(model: &[u8]) -> Option<Open> {
    let all = fields(model)?;
    let graph = fields(all.iter().find(|f| f.number == GRAPH)?.inside?)?;
    let kind = |node: &[u8]| texts(node, KIND).and_then(|t| t.into_iter().next());
    let nodes = || graph.iter().filter(|f| f.number == NODE);
    let mut ifs = nodes().filter(|n| n.inside.and_then(kind).as_deref() == Some("If"));
    let (the_if, None) = (ifs.next()?.inside?, ifs.next()) else {
        return None;
    };
    let mut branches = [None, None];
    for s in fields(the_if)?.iter().filter(|f| f.number == SETTING) {
        let which = texts(s.inside?, CALLED)?;
        let inner = fields(s.inside?)?.into_iter().find(|f| f.number == INNER)?;
        match which.first()?.as_str() {
            "else_branch" => branches[0] = inner.inside,
            "then_branch" => branches[1] = inner.inside,
            _ => return None,
        }
    }
    let (first, later) = (fields(branches[0]?)?, fields(branches[1]?)?);
    let results = texts(the_if, OUT)?;
    let gives = |b: &[Field]| -> Option<Vec<String>> {
        b.iter()
            .filter(|f| f.number == OUTPUT)
            .map(|f| texts(f.inside?, CALLED)?.into_iter().next())
            .collect()
    };
    if gives(&first)? != results || gives(&later)? != results {
        return None;
    }

    // what the second graph names itself; the rest it takes from outside
    let mut own = HashSet::new();
    for f in &later {
        match f.number {
            NODE => own.extend(texts(f.inside?, OUT)?),
            TENSOR => own.extend(texts(f.inside?, TENSOR_NAME)?),
            _ => {}
        }
    }
    let name = |n: &str| match own.contains(n) {
        true => format!("{LATER}{n}"),
        false => n.to_string(),
    };

    let mut out = Vec::with_capacity(model.len());
    for f in graph.iter().chain(&first) {
        let of_the_if = f.number == NODE && f.inside? == the_if;
        if matches!(f.number, NODE | TENSOR) && !of_the_if {
            out.extend_from_slice(f.whole);
        }
    }
    let mut shaped = vec![];
    for f in &later {
        match f.number {
            NODE => {
                let node = f.inside?;
                let settings = fields(node)?;
                for s in settings.iter().filter(|s| s.number == SETTING) {
                    if fields(s.inside?)?.iter().any(|f| f.number == INNER) {
                        return None;
                    }
                }
                let from = texts(node, IN)?.into_iter().next().unwrap_or_default();
                let memory = from.starts_with("past_key_values.") && from.contains(".encoder.");
                if memory {
                    // the copy: its result comes from outside from now on
                    if kind(node).as_deref() != Some("Reshape") {
                        return None;
                    }
                    shaped.push((from, name(texts(node, OUT)?.first()?)));
                    continue;
                }
                let node = renamed(node, &[IN, OUT], |n| name(n))?;
                write(
                    &mut out,
                    NODE,
                    &renamed(&node, &[NAME], |n| format!("{LATER}{n}"))?,
                );
            }
            TENSOR => write(
                &mut out,
                TENSOR,
                &renamed(f.inside?, &[TENSOR_NAME], |n| name(n))?,
            ),
            _ => {}
        }
    }
    for f in graph.iter() {
        match f.number {
            NODE | TENSOR | KNOWN => {}
            OUTPUT => {
                out.extend_from_slice(f.whole);
                let too = renamed(f.inside?, &[CALLED], |n| format!("{LATER}{n}"))?;
                write(&mut out, OUTPUT, &too);
            }
            _ => out.extend_from_slice(f.whole),
        }
    }
    for (_, n) in &shaped {
        // a name, and a type: a tensor (1) of floats (1)
        let mut input = vec![];
        write(&mut input, CALLED, n.as_bytes());
        write(&mut input, 2, &[0x0a, 2, 8, 1]);
        write(&mut out, INPUT, &input);
    }
    (!shaped.is_empty()).then(|| Open {
        model: with_graph(&all, &out),
        shaped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(kind: &str, of: &[&str], to: &[&str], more: &[u8]) -> Vec<u8> {
        let mut b = vec![];
        of.iter().for_each(|n| write(&mut b, IN, n.as_bytes()));
        to.iter().for_each(|n| write(&mut b, OUT, n.as_bytes()));
        write(&mut b, NAME, to[0].as_bytes());
        write(&mut b, KIND, kind.as_bytes());
        b.extend_from_slice(more);
        b
    }

    fn named(n: &str) -> Vec<u8> {
        let mut b = vec![];
        write(&mut b, CALLED, n.as_bytes());
        b
    }

    fn graph(nodes: &[Vec<u8>], results: &[&str]) -> Vec<u8> {
        let mut b = vec![];
        nodes.iter().for_each(|n| write(&mut b, NODE, n));
        results
            .iter()
            .for_each(|r| write(&mut b, OUTPUT, &named(r)));
        b
    }

    fn model() -> Vec<u8> {
        let key = "past_key_values.0.encoder.key";
        let first = graph(
            &[node("Add", &["ids", "weight"], &["logits"], &[])],
            &["logits"],
        );
        let later = graph(
            &[
                node("Reshape", &[key, "shape"], &["turned"], &[]),
                node("MatMul", &["ids", "turned"], &["step"], &[]),
                node("Add", &["step", "weight"], &["logits"], &[]),
            ],
            &["logits"],
        );
        let mut settings = vec![];
        for (n, g) in [("else_branch", first), ("then_branch", later)] {
            let mut s = named(n);
            write(&mut s, INNER, &g);
            write(&mut settings, SETTING, &s);
        }
        let g = graph(
            &[node("If", &["again"], &["logits"], &settings)],
            &["logits"],
        );
        let mut m = vec![8, 7]; // a plain number: the format's version
        write(&mut m, GRAPH, &g);
        m
    }

    #[test]
    fn both_halves_stand_side_by_side_and_the_copy_is_gone() {
        let o = laid_open(&model()).unwrap();
        assert_eq!(
            o.shaped,
            [(
                "past_key_values.0.encoder.key".to_string(),
                "later/turned".to_string()
            )]
        );
        let all = fields(&o.model).unwrap();
        assert_eq!(all[0].whole, [8, 7]);
        let g = fields(all[1].inside.unwrap()).unwrap();
        let of = |n: u64| g.iter().filter(move |f| f.number == n);
        let nodes: Vec<Vec<String>> = of(NODE)
            .map(|f| {
                let t = |k| texts(f.inside.unwrap(), k).unwrap();
                [t(KIND), t(IN), t(OUT)].concat()
            })
            .collect();
        assert_eq!(
            nodes,
            [
                vec!["Add", "ids", "weight", "logits"],
                vec!["MatMul", "ids", "later/turned", "later/step"],
                vec!["Add", "later/step", "weight", "later/logits"],
            ]
        );
        let names = |n| -> Vec<String> {
            of(n)
                .flat_map(|f| texts(f.inside.unwrap(), CALLED).unwrap())
                .collect()
        };
        assert_eq!(names(OUTPUT), ["logits", "later/logits"]);
        assert_eq!(names(INPUT), ["later/turned"]);
    }

    fn tensor(name: &str, kind: u64, shape: &[i64], raw: &[u8]) -> Vec<u8> {
        let mut b = vec![];
        for n in shape {
            write_number(&mut b, DIMENSION << 3);
            write_number(&mut b, *n as u64);
        }
        write_number(&mut b, KIND_OF_TENSOR << 3);
        write_number(&mut b, kind);
        write(&mut b, TENSOR_NAME, name.as_bytes());
        write(&mut b, RAW, raw);
        b
    }

    fn whole(numbers: &[i64]) -> Vec<u8> {
        numbers.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    fn encoder(shapes: &[&[i64]]) -> Vec<u8> {
        // four rows of six: as wide as two heads of three
        let table: Vec<u8> = (0..24).flat_map(|n| (n as f32).to_le_bytes()).collect();
        let mut g = vec![];
        write(
            &mut g,
            TENSOR,
            &tensor("m.embed_positions.weight", FLOAT, &[4, 6], &table),
        );
        write(&mut g, TENSOR, &tensor("four", WHOLE, &[1], &whole(&[4])));
        for (i, s) in shapes.iter().enumerate() {
            let t = tensor(&format!("s{i}"), WHOLE, &[s.len() as i64], &whole(s));
            write(&mut g, TENSOR, &t);
        }
        let mut m = vec![];
        write(&mut m, GRAPH, &g);
        m
    }

    #[test]
    fn an_encoder_takes_as_much_sound_as_there_is() {
        let shapes: [&[i64]; 6] = [
            &[-1, 4, 2, 3],
            &[-1, 2, 4, 3],
            &[-1, 4, 3],
            &[-1, 4, 4],
            &[-1, 4, 6],
            &[-1, 5, 3],
        ];
        let e = elastic(&encoder(&shapes)).unwrap();
        assert_eq!((e.rows, e.positions.len(), e.positions[7]), (4, 24, 7.0));
        let all = fields(&e.model).unwrap();
        let g = fields(all[0].inside.unwrap()).unwrap();
        let tensors: Vec<Tensor> = g
            .iter()
            .filter(|f| f.number == TENSOR)
            .map(|f| Tensor::read(f.inside.unwrap()).unwrap())
            .collect();
        let got: Vec<Vec<i64>> = tensors.iter().map(|t| t.numbers().unwrap()).collect();
        let wanted: [&[i64]; 7] = [
            &[4],
            &[1, -1, 2, 3],
            &[1, 2, -1, 3],
            &[2, -1, 3],
            &[0, 0, 0],
            &[1, -1, 6],
            &[-1, 5, 3],
        ];
        assert_eq!(got, wanted);
        let input = g.iter().find(|f| f.number == INPUT).unwrap();
        assert_eq!(texts(input.inside.unwrap(), CALLED).unwrap(), [e.table]);
    }

    #[test]
    fn an_encoder_built_another_way_is_run_as_it_is() {
        assert!(elastic(&encoder(&[])).is_none());
        assert!(elastic(&encoder(&[&[7, 4, 3]])).is_none());
        assert!(elastic(&model()).is_none());
        let m = encoder(&[&[-1, 4, 3]]);
        for n in 0..m.len() {
            assert!(elastic(&m[..n]).is_none(), "{n}");
        }
    }

    #[test]
    fn what_is_built_another_way_or_broken_off_is_left_alone() {
        let m = model();
        assert!(laid_open(&[]).is_none());
        for n in 0..m.len() {
            assert!(laid_open(&m[..n]).is_none(), "{n}");
        }
        let mut plain = vec![];
        write(
            &mut plain,
            GRAPH,
            &graph(&[node("Add", &["a"], &["b"], &[])], &["b"]),
        );
        assert!(laid_open(&plain).is_none());
    }
}
