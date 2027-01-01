//! follow MODEL FILE.f32 LANGUAGE HEARD.json LYRICS.txt OUT.json: to measure how well a known text is laid over a song.
use rten::RunOptions;
use senses::whisper::Listener;
fn norm(s: &str) -> String { s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect() }
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let l = Listener::open(std::path::Path::new(&a[1])).unwrap();
    let raw = std::fs::read(&a[2]).unwrap();
    let pcm: Vec<f32> = raw.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
    let text = std::fs::read_to_string(&a[5]).unwrap();
    let mut words: Vec<(String, bool)> = vec![];
    for line in text.lines() {
        let n = line.split_whitespace().count();
        words.extend(line.split_whitespace().enumerate().map(|(i, w)| (w.to_string(), i + 1 == n)));
    }
    // the heard rows give each word of the text a first guess of its time, in order
    let heard: serde_json::Value = serde_json::from_slice(&std::fs::read(&a[4]).unwrap()).unwrap();
    let mut t: Vec<Option<(f64, f64)>> = vec![None; words.len()];
    let mut at = 0;
    for r in heard["words"].as_array().unwrap() {
        let Some(s) = r["script"].as_str() else { continue };
        for w in s.split_whitespace() {
            let Some(k) = (at..words.len()).find(|k| norm(&words[*k].0) == norm(w)) else { continue };
            if k - at > 12 { continue; }
            if let (Some(b), Some(e), Some("same")) = (r["start"].as_f64(), r["end"].as_f64(), r["why"].as_str()) { t[k] = Some((b, e)); }
            at = k + 1;
        }
    }
    let quiet = |from: f64, to: f64| -> f64 {
        let (mut best, mut x) = ((f32::MAX, from), from);
        while x <= to {
            let i = ((x - 0.1).max(0.0) * 16000.0) as usize;
            let part = &pcm[i.min(pcm.len())..(i + 3200).min(pcm.len())];
            let e: f32 = part.iter().map(|v| v * v).sum();
            if e < best.0 { best = (e, x); }
            x += 0.05;
        }
        best.1
    };
    // cuts: between two lines whose words next to the cut were both heard
    let mut cuts: Vec<(usize, f64, f64)> = vec![];
    for k in 0..words.len() - 1 {
        if let (true, Some((_, e)), Some((b, _))) = (words[k].1, t[k], t[k + 1]) {
            if b >= e - 0.1 { let c = quiet(e - 0.1, b + 0.05); cuts.push((k + 1, c.min(e + 1.0), c.max(b - 1.0))); }
        }
    }
    let first = t.iter().position(Option::is_some).unwrap();
    let last = t.iter().rposition(Option::is_some).unwrap();
    let end = pcm.len() as f64 / 16000.0;
    cuts.push((words.len(), (t[last].unwrap().1 + 1.0 + 0.6 * (words.len() - 1 - last) as f64).min(end), end));
    let (mut from, mut begin) = (0, (t[first].unwrap().0 - 1.0 - 0.6 * first as f64).max(0.0));
    let longest: f64 = a.get(7).and_then(|x| x.parse().ok()).unwrap_or(28.0);
    // words a second where they were heard, to guess how many fit in where none were
    let known: Vec<(usize, f64)> = t.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x.0))).collect();
    let mut rates: Vec<f64> = known.windows(2).filter(|w| w[1].0 == w[0].0 + 1 && w[1].1 > w[0].1).map(|w| w[1].1 - w[0].1).collect();
    rates.sort_by(f64::total_cmp);
    let each = rates.get(rates.len() / 2).copied().unwrap_or(0.4).clamp(0.15, 0.8);
    let lay = |from: usize, to: usize, begin: f64, stop: f64, out: &mut Vec<(f64, f64, f32)>| -> bool {
        let said: Vec<&str> = words[from..to].iter().map(|w| w.0.as_str()).collect();
        let sound = &pcm[(begin * 16000.0) as usize..((stop * 16000.0) as usize).min(pcm.len())];
        let Some(g) = l.follow(sound, &a[3], &said.join(" "), &RunOptions::default()).unwrap() else { return false };
        let mut i = 0;
        for w in &said {
            while i < g.len() && g[i].text.is_whitespace() { i += 1; }
            let n = w.chars().count().min(g.len() - i);
            if n == 0 { out.push((stop, stop, 0.0)); continue; }
            let sure = g[i..i + n].iter().map(|x| x.sure).sum::<f32>() / n as f32;
            out.push((begin + g[i].start, begin + g[i + n - 1].end, sure));
            i += n;
        }
        true
    };
    let mut all: Vec<(f64, f64, f32)> = vec![];
    while from < words.len() {
        let fit = cuts.iter().filter(|c| c.0 > from && c.1 - begin <= longest).last();
        if let Some(c) = fit {
            eprintln!("{:.1}-{:.1} {} words", begin, c.1, c.0 - from);
            if lay(from, c.0, begin, c.1, &mut all) { (from, begin) = (c.0, c.2); continue; }
        }
        // no cut in reach: as many lines as surely end within the window, and all but the last of them are kept
        let stop = (begin + 29.0).min(end);
        let c = cuts.iter().find(|c| c.0 > from).unwrap();
        let room = c.1.min(stop) - begin;
        let share = ((c.0 - from) as f64 * room / (c.1 - begin) * 0.85) as usize;
        let most = from + share.min((room / each * 0.9) as usize).max(4);
        let most = (from..c.0).find(|k| t[*k].is_some_and(|x| x.0 > stop - 1.0)).map_or(most, |k| most.min(k)).max(from + 1);
        let ends: Vec<usize> = (from + 1..=most.min(c.0)).filter(|k| words[k - 1].1).collect();
        let (to, keep) = match ends[..] {
            [] => (most.min(c.0), most.min(c.0)),
            [one] => (one, one),
            [.., before, last] => (last, before),
        };
        let mut got = vec![];
        eprintln!("{:.1}-{:.1} {} words, {} kept, no cut until {:.1}", begin, stop, to - from, keep - from, c.1);
        if !lay(from, to, begin, stop, &mut got) { break; }
        got.truncate(keep - from);
        begin = got.last().unwrap().1.max(begin + 0.5).min(end - 1.0);
        all.extend(got);
        from = keep;
    }
    let out: Vec<_> = all.iter().zip(&words).map(|(x, w)| serde_json::json!({"caption": w.0, "start": x.0, "end": x.1, "sure": x.2})).collect();
    std::fs::write(&a[6], serde_json::json!({"words": out}).to_string()).unwrap();
}
