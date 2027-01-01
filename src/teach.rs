//! What a refused command line is answered with besides the refusal: the option a mistyped flag meant,
//! the tools that take it, and the whole call put right.

use crate::helps::{help, options, shared_naming, tools_naming};
use crate::old::hidden;
use crate::py::cmdline;
use editing::near::close_matches;

const SHARED: [&str; 9] = [
    "--dry-run",
    "--json",
    "--json-brief",
    "--progress",
    "--fast",
    "--timeout",
    "--overwrite",
    "--plan",
    "--output",
];

/// What people and agents write that no tool has, and the whole call that does it: the tool, the options, the call.
#[rustfmt::skip]
const SAID: &[(&str, &[&str], &str)] = &[
    ("redact", &["--region", "--area", "--rect", "--box"], "ffmpeg-skill redact IN -o OUT --x 0 --y 0 --width 300 --height 80"),
    ("redact", &["--mute", "--no-audio"], "ffmpeg-skill redact IN -o HIDDEN.mp4 --x 0 --y 0 --width 300 --height 80 && ffmpeg-skill audio HIDDEN.mp4 -o OUT --mute"),
    ("caption", &["--burn", "--burn-in", "--hard"], "ffmpeg-skill caption IN --srt WORDS.srt -o OUT"),
    ("caption", &["--auto"], "ffmpeg-skill caption IN --transcribe -o OUT"),
    ("check", &["--for", "--place", "--preset"], "ffmpeg-skill check IN --platform shorts"),
    ("make short", &["--music"], "ffmpeg-skill edit CLIP -o OUT --music MUSIC.mp3 (on the clip that is made)"),
    ("make short", &["--speed"], "ffmpeg-skill edit CLIP -o OUT --speed SPEED (on the clip that is made; 2 is twice as fast, 0.5 half as fast)"),
    ("make short", &["--text-vertical", "--text", "--logo"], "ffmpeg-skill edit CLIP -o OUT --text \"ANNA\" --text-vertical --logo LOGO.png (on the clip that is made)"),
];

/// Words a caller uses for one of a choice's levels.
fn other_word(word: &str) -> Option<&'static str> {
    match word {
        "strong" | "heavy" | "max" => Some("high"),
        "weak" | "light" | "mild" => Some("low"),
        "mid" | "normal" | "moderate" => Some("medium"),
        _ => None,
    }
}

/// re.search(rf"\b{word}", text, re.I), a hyphen of `word` matching a space too.
fn mentions(text: &str, word: &str) -> bool {
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let w: Vec<char> = word.to_lowercase().chars().collect();
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    !w.is_empty()
        && t.len() >= w.len()
        && (0..=t.len() - w.len()).any(|i| {
            (i == 0 || !is_word(t[i - 1]))
                && w.iter()
                    .zip(&t[i..])
                    .all(|(a, b)| a == b || (*a == '-' && *b == ' '))
        })
}

/// A number written with its unit (-30dB, 1080px) as the number alone, where the option did not know it.
fn without_unit(a: &str) -> &str {
    let low = a.to_ascii_lowercase();
    for unit in ["db", "px", "%"] {
        let Some(head) = low.strip_suffix(unit) else {
            continue;
        };
        let n = head.strip_prefix('-').unwrap_or(head);
        let mut parts = n.split('.');
        let digits = |p: Option<&str>| {
            p.is_some_and(|p| !p.is_empty() && p.bytes().all(|c| c.is_ascii_digit()))
        };
        if digits(parts.next())
            && parts.next().is_none_or(|p| digits(Some(p)))
            && parts.next().is_none()
        {
            return &a[..head.len()];
        }
    }
    a
}

fn long_flag(a: &str) -> bool {
    a.starts_with("--") && a.as_bytes().get(2).is_some_and(u8::is_ascii_lowercase)
}

#[derive(Default)]
pub struct Taught {
    /// An option that is not one here, and those it is near: "--start or --end".
    pub meant: Vec<(String, String)>,
    /// What else helps, a line each; the whole call put right comes last.
    pub tips: Vec<String>,
}

/// What `message` leaves unsaid about this call. `own` is every option of the running parser, and
/// `parses` says whether it takes a corrected line, so `try:` never offers one that is refused as well.
pub fn teach(
    tool: &str,
    own: &[&str],
    argv: &[String],
    message: &str,
    parses: &dyn Fn(&[String]) -> bool,
) -> Taught {
    // what the running parser takes and the generated list has not is 5.0's own
    let mut known: Vec<&str> = options(tool).to_vec();
    for name in own.iter().filter(|n| n.starts_with("--")) {
        if !known.contains(name) {
            known.push(name);
        }
    }
    let mut acts = known.clone();
    acts.retain(|o| !hidden(tool, o));
    let acts = &acts[..];
    let mut out = Taught::default();
    // what each mistake is corrected to; None where no single answer is left
    let mut fix: Vec<(String, Option<String>)> = vec![];
    let mut seen: Vec<&str> = vec![];
    for a in argv.iter().filter(|a| long_flag(a)) {
        let flag = a.split('=').next().unwrap_or("");
        if seen.contains(&flag) {
            continue;
        }
        seen.push(flag);
        if known.iter().any(|o| o.starts_with(flag)) {
            continue;
        }
        if let Some((_, _, call)) = SAID.iter().find(|s| s.0 == tool && s.1.contains(&flag)) {
            out.tips.push(format!("write: {call}"));
            fix.push((flag.to_string(), None));
            continue;
        }
        let word = if flag.len() > 5 && flag != "--from" {
            &flag[2..]
        } else {
            ""
        };
        let parts: Vec<&str> = flag[2..]
            .split('-')
            .filter(|p| !["to", "at", "in", "no", "min", "max", "from"].contains(p))
            .collect();
        let mut near: Vec<String> = acts
            .iter()
            .filter(|o| o[2..].split('-').any(|p| parts.contains(&p)))
            .take(5)
            .map(|o| o.to_string())
            .collect();
        if near.is_empty() {
            near = close_matches(flag, acts, 2, 0.85);
        }
        let said: Vec<String> = acts
            .iter()
            .filter(|o| {
                help(tool, o).is_some_and(|h| mentions(h, word))
                    && !near.iter().any(|n| n == *o)
                    && !SHARED.contains(o)
            })
            .take(2)
            .map(|o| o.to_string())
            .collect();
        let mut tools = tools_naming(flag).to_vec();
        tools.retain(|t| !hidden(t, flag));
        if !near.is_empty() {
            out.meant.push((flag.to_string(), near.join(" or ")));
        }
        let one = |n: usize| if n == 1 { "s" } else { "" };
        if !said.is_empty() {
            let named = said.join(" and ");
            out.tips
                .push(format!("{named} mention{} '{word}'", one(said.len())));
        }
        if !tools.is_empty() {
            let named: Vec<String> = tools.iter().map(|t| format!("ffmpeg-skill {t}")).collect();
            out.tips.push(format!(
                "{} take{} {flag}",
                named.join(" and "),
                one(tools.len())
            ));
        }
        // another tool's flag, a shared word or a mention mean something else: only a near spelling
        // that no file has is taken for the flag meant
        let taken = !tools.is_empty() || shared_naming(flag);
        let one: Vec<&String> = near.iter().chain(said.iter()).collect();
        let near_refs: Vec<&str> = near.iter().map(String::as_str).collect();
        let answer =
            (one.len() == 1 && !taken && !close_matches(flag, &near_refs, 1, 0.85).is_empty())
                .then(|| one[0].clone());
        fix.push((flag.to_string(), answer));
    }
    if let Some((value, list)) = message
        .split_once("invalid choice: '")
        .and_then(|(_, rest)| rest.split_once('\''))
        .and_then(|(value, rest)| {
            let (list, _) = rest.strip_prefix(" (choose from ")?.rsplit_once(')')?;
            (!value.is_empty()).then_some((value, list))
        })
    {
        let choices: Vec<&str> = list
            .split(',')
            .map(|c| c.trim_matches([' ', '\'']))
            .collect();
        // a place is not guessed: the rules of LinkedIn are not those of LINE
        let place = choices.contains(&"youtube");
        let near = if place { 0.8 } else { 0.6 };
        let answer = match other_word(&value.to_lowercase()) {
            Some(w) if choices.contains(&w) => Some(w.to_string()),
            _ => close_matches(value, &choices, 1, near).pop(),
        };
        let instead = match tool {
            "check" => {
                "Leave --platform out and say what it asks for: --max-mb 10, --aspect 9:16, --max-duration 60"
            }
            "make short" => {
                "Leave --for out and say what it asks for: --frame 9:16, --max-seconds 60"
            }
            _ => "",
        };
        if place && answer.is_none() && !instead.is_empty() {
            out.tips
                .push(format!("there are no rules of {value:?} here. {instead}"));
        }
        fix.retain(|(k, _)| k != value);
        fix.push((value.to_string(), answer));
    }
    if fix.iter().any(|(_, v)| v.is_none()) {
        return out;
    }
    let mut words: Vec<String> = vec![];
    let mut changed = false;
    for a in argv {
        let (name, rest) = match a.find('=') {
            Some(i) => a.split_at(i),
            None => (a.as_str(), ""),
        };
        let b = match fix.iter().find(|(k, _)| k == name) {
            Some((_, Some(v))) => format!("{v}{rest}"),
            // 3dB where a time goes is another thing meant, not the number 3
            _ if message.contains(" is not a time") => a.to_string(),
            _ => without_unit(a).to_string(),
        };
        changed |= b != *a;
        // argparse reads `--threshold -30dB` as two options; joined with = the value stays the option's
        let negative = b.starts_with('-') && b.as_bytes().get(1).is_some_and(u8::is_ascii_digit);
        match words.last_mut() {
            Some(last) if long_flag(last) && !last.contains('=') && negative => {
                last.push('=');
                last.push_str(&b);
            }
            _ => words.push(b),
        }
    }
    if changed && parses(&words) {
        let mut line = vec!["ffmpeg-skill".to_string(), tool.to_string()];
        line.extend(words);
        out.tips.push(format!("try: {}", cmdline(&line)));
    }
    out
}
