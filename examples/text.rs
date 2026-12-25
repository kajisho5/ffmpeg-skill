//! For tests/text.py: reads one JSON document a line, says how wide the text is, which script it is in and where its
//! lines break, as 4.x's Python would.

use ffskill::{chars, text};
use serde_json::{Value, json};
use std::io::BufRead;

fn main() {
    for line in std::io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (t, lang) = (q["text"].as_str().unwrap(), q["lang"].as_str());
        let (em, mode) = (q["em"].as_f64().unwrap(), q["mode"].as_str().unwrap());
        let mut sliced = vec![];
        let lines = text::wrap_text(t, em, mode, lang, q["slice"] == true, &mut sliced);
        let variants = text::wrap_variants(t, em, mode, lang, q["slice"] == true, &mut vec![]);
        let all: Vec<char> = t.chars().collect();
        let clusters: Vec<Value> = chars::emoji_clusters(&all)
            .iter()
            .map(|c| json!([c.0, c.1.iter().collect::<String>()]))
            .collect();
        println!(
            "{}",
            json!({"width": text::width_em(t), "script": chars::detect_script(t, lang), "lines": lines,
                   "sliced": sliced, "variants": variants, "emoji": clusters})
        );
    }
}
