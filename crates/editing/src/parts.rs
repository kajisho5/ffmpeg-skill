//! One long video, several hands: where it is divided so that everybody gets about as much to do, and
//! what has to be so before the parts are put together again.

/// A stretch of the video that one of them has.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub start: f64,
    pub end: f64,
    pub cut: Cut,
}

/// What the end of a part lies in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cut {
    Silence,
    /// Nobody stops talking for so long that a word may have been divided.
    Voice,
    /// The end of the video.
    End,
}

impl Cut {
    pub fn name(self) -> &'static str {
        match self {
            Cut::Silence => "silence",
            Cut::Voice => "voice",
            Cut::End => "end",
        }
    }

    pub fn named(name: &str) -> Option<Cut> {
        [Cut::Silence, Cut::Voice, Cut::End]
            .into_iter()
            .find(|c| c.name() == name)
    }
}

/// A caption: from, to, and what it says.
pub type Line = (f64, f64, String);

/// Times are kept to the thousandth, as subtitle files write them.
fn thousandth(t: f64) -> f64 {
    (t * 1000.0).round() / 1000.0
}

/// The time from 0 to `seconds` in `n` parts, one after the other without a gap. They are divided
/// between two of the `stretches` (from, to, how much there is to do in it), in the middle of the
/// silence between them, so that each has about as much to do. There are fewer parts where there are
/// not so many stretches.
pub fn divide(stretches: &[(f64, f64, f64)], seconds: f64, n: usize) -> Vec<Part> {
    // where it can be divided: the moment, what is to be done before it, whether it is silent there
    let mut done = 0.0;
    let mut places = vec![];
    for w in stretches.windows(2) {
        done += w[0].2;
        let rest = w[1].0 - w[0].1;
        let at = thousandth((w[0].1 + w[1].0) / 2.0);
        if rest >= 0.0 && at > 0.0 && at < seconds {
            places.push((at, done, rest > 0.0));
        }
    }
    let all: f64 = stretches.iter().map(|s| s.2).sum();
    let n = n.clamp(1, places.len() + 1);
    let share = all / n as f64;
    let mut out: Vec<Part> = vec![];
    let mut first = 0;
    for k in 1..n {
        // enough places are left for those that follow
        let last = places.len() - (n - 1 - k);
        // a quarter of a share more or less is better than a word in two
        let off = |p: &(f64, f64, bool)| {
            (p.1 - share * k as f64).abs() + if p.2 { 0.0 } else { 0.25 * share }
        };
        let i = (first..last)
            .min_by(|a, b| off(&places[*a]).total_cmp(&off(&places[*b])))
            .unwrap_or(first);
        let (at, _, silent) = places[i];
        out.push(Part {
            start: out.last().map_or(0.0, |p| p.end),
            end: at,
            cut: if silent { Cut::Silence } else { Cut::Voice },
        });
        first = i + 1;
    }
    out.push(Part {
        start: out.last().map_or(0.0, |p| p.end),
        end: thousandth(seconds),
        cut: Cut::End,
    });
    out
}

/// A moment as a player shows it: `15:03.400`, `1:02:15.000`.
pub fn clock(t: f64) -> String {
    let ms = (t.max(0.0) * 1000.0).round() as u64;
    let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
    let ms = ms % 1000;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{ms:03}")
    } else {
        format!("{m}:{s:02}.{ms:03}")
    }
}

/// What is wrong with the captions written for a part, each in a sentence that names the caption by its
/// number in the file and its time.
pub fn wrong(lines: &[Line], part: &Part) -> Vec<String> {
    // the files are rounded to the thousandth
    const HAIR: f64 = 0.0011;
    let mut out = vec![];
    for (i, (from, to, text)) in lines.iter().enumerate() {
        let name = format!("caption {} at {}", i + 1, clock(*from));
        if to <= from {
            out.push(format!("{name} ends at {}, before it begins", clock(*to)));
        }
        if *from < part.start - HAIR {
            let at = clock(part.start);
            out.push(format!("{name} begins before this part does ({at})"));
        }
        if *to > part.end + HAIR {
            let (to, at) = (clock(*to), clock(part.end));
            out.push(format!("{name} ends at {to}, after this part does ({at})"));
        }
        if let Some(before) = i.checked_sub(1).map(|b| &lines[b])
            && *from < before.1 - HAIR
        {
            let to = clock(before.1);
            out.push(format!("{name} begins before caption {i} ends ({to})"));
        }
        if text.trim().is_empty() {
            out.push(format!("{name} has no text"));
        }
    }
    out
}

/// The stretches of `talk` nothing was written for, when they hold at least `least` seconds of it. A
/// caption stands for what is said a second before and after it; stretches with less than two seconds
/// between them are one.
pub fn unwritten(talk: &[(f64, f64)], lines: &[Line], least: f64) -> Vec<(f64, f64)> {
    // from, to, and the seconds of talk in between
    let mut out: Vec<(f64, f64, f64)> = vec![];
    let mut add = |a: f64, b: f64| {
        if b <= a {
            return;
        }
        let between = |x: f64| lines.iter().any(|l| x <= l.0 && l.1 <= a);
        match out.last_mut() {
            Some(o) if a - o.1 < 2.0 && !between(o.1) => (o.1, o.2) = (b, o.2 + b - a),
            _ => out.push((a, b, b - a)),
        }
    };
    for (a, b) in talk {
        let mut at = *a;
        for l in lines.iter().filter(|l| l.1 + 1.0 > *a && l.0 - 1.0 < *b) {
            add(at, l.0 - 1.0);
            at = at.max(l.1 + 1.0);
        }
        add(at, *b);
    }
    out.retain(|o| o.2 >= least);
    out.iter().map(|o| (o.0, o.1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Talk of `long` seconds each, `rest` seconds between.
    fn talk(n: usize, long: f64, rest: f64) -> Vec<(f64, f64, f64)> {
        let at = |i: usize| i as f64 * (long + rest);
        (0..n).map(|i| (at(i), at(i) + long, long)).collect()
    }

    #[test]
    fn the_parts_follow_each_other_and_share_the_work() {
        // forty minutes of music before the talk begins
        let mut t = talk(80, 25.0, 1.0);
        t.iter_mut()
            .for_each(|s| (s.0, s.1) = (s.0 + 2400.0, s.1 + 2400.0));
        let p = divide(&t, 4500.0, 4);
        assert_eq!((p.len(), p[0].start, p[3].end), (4, 0.0, 4500.0));
        for w in p.windows(2) {
            assert_eq!(w[0].end, w[1].start);
            assert_eq!(w[0].cut, Cut::Silence);
        }
        assert_eq!(p[3].cut, Cut::End);
        let of = |p: &Part| t.iter().filter(|s| p.start <= s.0 && s.1 <= p.end).count();
        assert_eq!(p.iter().map(of).collect::<Vec<_>>(), [20, 20, 20, 20]);
        // the same every time
        assert_eq!(divide(&t, 4500.0, 4), p);
    }

    #[test]
    fn a_word_is_divided_only_where_nobody_stops() {
        // the middle lies between two stretches without a rest; a rest is not far
        let mut t = talk(10, 10.0, 1.0);
        t[5].0 = t[4].1;
        let p = divide(&t, 110.0, 2);
        assert_eq!(p[0].cut, Cut::Silence);
        assert!((p[0].end - 54.5).abs() > 5.0);
        let p = divide(&[(0.0, 29.0, 29.0), (29.0, 58.0, 29.0)], 60.0, 2);
        assert_eq!((p[0].end, p[0].cut), (29.0, Cut::Voice));
    }

    #[test]
    fn there_are_no_more_parts_than_places_to_divide() {
        assert_eq!(divide(&talk(2, 5.0, 1.0), 12.0, 4).len(), 2);
        let whole = divide(&[], 7.5, 4);
        assert_eq!((whole.len(), whole[0].start, whole[0].end), (1, 0.0, 7.5));
    }

    #[test]
    fn what_is_wrong_is_said_with_its_number() {
        let part = Part {
            start: 10.0,
            end: 20.0,
            cut: Cut::Silence,
        };
        let l = |a: f64, b: f64, t: &str| (a, b, t.to_string());
        assert!(wrong(&[l(10.0, 12.0, "a"), l(12.0, 20.0, "b")], &part).is_empty());
        let odd = wrong(
            &[l(9.0, 12.0, "a"), l(11.0, 11.0, " "), l(19.0, 21.0, "c")],
            &part,
        );
        assert_eq!(
            odd,
            [
                "caption 1 at 0:09.000 begins before this part does (0:10.000)",
                "caption 2 at 0:11.000 ends at 0:11.000, before it begins",
                "caption 2 at 0:11.000 begins before caption 1 ends (0:12.000)",
                "caption 2 at 0:11.000 has no text",
                "caption 3 at 0:19.000 ends at 0:21.000, after this part does (0:20.000)",
            ]
        );
        assert_eq!(clock(3735.0), "1:02:15.000");
    }

    #[test]
    fn talk_without_a_caption_is_found() {
        let l = |a: f64, b: f64| (a, b, "x".to_string());
        let talk = [(0.0, 30.0), (31.0, 60.0), (100.0, 103.0)];
        // the file ends after twenty seconds
        assert_eq!(
            unwritten(&talk, &[l(0.0, 10.0), l(10.5, 20.0)], 8.0),
            [(21.0, 60.0)]
        );
        // a pause for breath between two captions is no gap
        assert!(unwritten(&talk[..2], &[l(0.0, 28.0), l(33.0, 60.0)], 8.0).is_empty());
        assert_eq!(unwritten(&talk, &[], 2.0), [(0.0, 60.0), (100.0, 103.0)]);
    }
}
