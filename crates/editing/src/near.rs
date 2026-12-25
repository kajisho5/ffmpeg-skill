//! The name somebody meant.

fn matching_total(a: &[char], b: &[char]) -> usize {
    // SequenceMatcher(None, a, b).get_matching_blocks(), summed (no junk: b is short)
    fn longest(
        a: &[char],
        b: &[char],
        alo: usize,
        ahi: usize,
        blo: usize,
        bhi: usize,
    ) -> (usize, usize, usize) {
        let (mut besti, mut bestj, mut bestsize) = (alo, blo, 0);
        let mut j2len: std::collections::HashMap<usize, usize> = Default::default();
        for (i, ai) in a.iter().enumerate().take(ahi).skip(alo) {
            let mut newj2len: std::collections::HashMap<usize, usize> = Default::default();
            for (j, bj) in b.iter().enumerate().take(bhi).skip(blo) {
                if bj != ai {
                    continue;
                }
                let k = j
                    .checked_sub(1)
                    .and_then(|p| j2len.get(&p))
                    .copied()
                    .unwrap_or(0)
                    + 1;
                newj2len.insert(j, k);
                if k > bestsize {
                    besti = i + 1 - k;
                    bestj = j + 1 - k;
                    bestsize = k;
                }
            }
            j2len = newj2len;
        }
        while besti > alo && bestj > blo && a[besti - 1] == b[bestj - 1] {
            besti -= 1;
            bestj -= 1;
            bestsize += 1;
        }
        while besti + bestsize < ahi
            && bestj + bestsize < bhi
            && a[besti + bestsize] == b[bestj + bestsize]
        {
            bestsize += 1;
        }
        (besti, bestj, bestsize)
    }
    let mut total = 0;
    let mut queue = vec![(0, a.len(), 0, b.len())];
    while let Some((alo, ahi, blo, bhi)) = queue.pop() {
        let (i, j, k) = longest(a, b, alo, ahi, blo, bhi);
        if k > 0 {
            total += k;
            if alo < i && blo < j {
                queue.push((alo, i, blo, j));
            }
            if i + k < ahi && j + k < bhi {
                queue.push((i + k, ahi, j + k, bhi));
            }
        }
    }
    total
}

/// The closest of `possibilities` to `word` with a ratio of at least 0.6, as difflib picks it.
pub fn close_match(word: &str, possibilities: &[&str]) -> Option<String> {
    close_matches(word, possibilities, 1, 0.6).pop()
}

/// difflib.get_close_matches: the `n` best with a ratio of at least `cutoff`, best first (of two
/// alike, the one that sorts later).
pub fn close_matches(word: &str, possibilities: &[&str], n: usize, cutoff: f64) -> Vec<String> {
    let b: Vec<char> = word.chars().collect();
    let mut found: Vec<(f64, &str)> = possibilities
        .iter()
        .filter_map(|x| {
            let a: Vec<char> = x.chars().collect();
            let t = a.len() + b.len();
            let r = if t == 0 {
                1.0
            } else {
                2.0 * matching_total(&a, &b) as f64 / t as f64
            };
            (r >= cutoff).then_some((r, *x))
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| b.1.cmp(a.1)));
    found.truncate(n);
    found.into_iter().map(|(_, x)| x.to_string()).collect()
}
