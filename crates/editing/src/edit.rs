//! What somebody wants done with a source, as small as it can be written: everything not said is as
//! an editor would do it. An agent gives it as options, a person as presses in the review page; both
//! end up here, and a file of it (`--edit`) makes the same clip again.

use crate::near::close_match;
use crate::places::{FRAMES, PLACES, Safe, WIDEST, place};
use crate::sentences;
use crate::style::Ink;
use serde_json::{Map, Value, json};

pub const STYLES: &[&str] = &["bold", "box"];

/// What becomes of subtitles that are in the picture already.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Old {
    /// Where new ones are written, the old ones are left out of the frame; where that would take too
    /// much of the picture they stay, and no new ones are written over them.
    #[default]
    Auto,
    Cut,
    Keep,
}

impl Old {
    pub const NAMES: &[&str] = &["auto", "cut", "keep"];
    pub fn named(name: &str) -> Option<Old> {
        let all = [Old::Auto, Old::Cut, Old::Keep];
        Old::NAMES.iter().position(|n| *n == name).map(|i| all[i])
    }
    pub fn name(self) -> &'static str {
        Old::NAMES[self as usize]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub place: String,
    pub frame: Option<String>,
    pub most: Option<f64>,
    /// The sentences to keep, numbered from 1; None is all of them.
    pub keep: Option<Vec<usize>>,
    /// The only stretches of the source to use, in its seconds; none is all of it.
    pub only: Vec<(f64, f64)>,
    /// Stretches taken out, in the source's seconds. A word belongs to the stretch its middle lies in
    /// and is never cut in two, so these hold whoever listens and however often.
    pub cut: Vec<(f64, f64)>,
    /// What the word said at a moment should have been. Empty: it is said but not written.
    pub fix: Vec<(f64, String)>,
    /// Resolve corrections against the full recording used by review, even after selecting a range.
    pub full_transcript: bool,
    /// Automatic gaps to preserve, in source seconds. Manual exclusions still win.
    pub restore_pauses: Vec<(f64, f64)>,
    /// Stretches that stay whole, silent or not, in source seconds: no pause and no "um" is taken out of them. What
    /// `cut` names goes all the same, and nothing outside of `only` comes back.
    pub protect: Vec<(f64, f64)>,
    /// All that stays, as it was settled before: nothing is found out anew, and only `cut` still takes away from it.
    /// `restore_pauses` are then the rests in it that are meant.
    pub exact: Vec<(f64, f64)>,
    pub pauses: bool,
    /// Leave every "um" in.
    pub ums: bool,
    pub captions: bool,
    pub old_captions: Old,
    pub style: String,
    pub accent: Option<String>,
    /// Height of the captions' middle, 0 the top and 1 the bottom; None finds a free place.
    pub captions_at: Option<f64>,
    pub title: Option<String>,
    pub title_at: Option<f64>,
    /// Where the frame was put by hand: from and to in source seconds, and its middle.
    pub look_at: Vec<(f64, f64, f64)>,
    /// Whom to follow: a moment of the source, and about where that person stands then. It holds for
    /// the whole shot.
    pub follow: Vec<(f64, f64)>,
    pub lufs: f64,
}

impl Default for Edit {
    fn default() -> Self {
        Edit {
            place: "shorts".into(),
            frame: None,
            most: None,
            keep: None,
            only: vec![],
            cut: vec![],
            fix: vec![],
            full_transcript: false,
            restore_pauses: vec![],
            protect: vec![],
            exact: vec![],
            pauses: false,
            ums: false,
            captions: true,
            old_captions: Old::Auto,
            style: "bold".into(),
            accent: None,
            captions_at: None,
            title: None,
            title_at: None,
            look_at: vec![],
            follow: vec![],
            lufs: -14.0,
        }
    }
}

fn one_of(what: &str, got: &str, all: &[&str]) -> Result<(), String> {
    if all.contains(&got) {
        return Ok(());
    }
    Err(format!("{what} {got:?} is not one of {}", all.join(", ")))
}

impl Edit {
    pub fn frame_name(&self) -> &str {
        self.frame
            .as_deref()
            .or_else(|| place(&self.place).map(|p| p.frame))
            .unwrap_or("9:16")
    }

    pub fn size(&self) -> (u32, u32) {
        let name = self.frame_name();
        FRAMES
            .iter()
            .find(|f| f.0 == name)
            .map_or((1080, 1920), |f| f.1)
    }

    pub fn most(&self) -> f64 {
        self.most
            .or_else(|| place(&self.place).map(|p| p.most))
            .unwrap_or(180.0)
    }

    /// What the app draws over the picture.
    pub fn safe(&self) -> Safe {
        if self.frame_name() != "9:16" {
            return Safe::all(0.05);
        }
        place(&self.place).map_or(WIDEST, |p| p.covers)
    }

    pub fn accent(&self) -> Option<Ink> {
        self.accent.as_deref().and_then(Ink::read)
    }

    /// What is wrong with it, before anything is done. `sentences`: how many there are.
    pub fn check(&self, sentences: usize) -> Result<(), String> {
        one_of(
            "the place",
            &self.place,
            &PLACES.iter().map(|p| p.name).collect::<Vec<_>>(),
        )?;
        if let Some(f) = &self.frame {
            one_of(
                "the frame",
                f,
                &FRAMES.iter().map(|f| f.0).collect::<Vec<_>>(),
            )?;
        }
        one_of("the style", &self.style, STYLES)?;
        if let Some(a) = &self.accent
            && Ink::read(a).is_none()
        {
            return Err(format!("the colour {a:?} is not written like #ffd60a"));
        }
        if let Some(k) = &self.keep {
            if k.is_empty() {
                return Err("no sentence is left".into());
            }
            if let Some(n) = k.iter().find(|n| **n < 1 || **n > sentences) {
                return Err(format!(
                    "there is no sentence {n}: they are numbered 1 to {sentences}"
                ));
            }
        }
        for (what, all) in [
            ("only", &self.only),
            ("cut", &self.cut),
            ("restore_pauses", &self.restore_pauses),
            ("protect", &self.protect),
            ("exact", &self.exact),
        ] {
            if let Some(r) = all.iter().find(|r| !(0.0 <= r.0 && r.0 < r.1)) {
                return Err(format!(
                    "{what}: {} to {} is not a stretch of the video, in seconds",
                    r.0, r.1
                ));
            }
        }
        let chosen = self.keep.is_some() || !self.only.is_empty();
        if !self.exact.is_empty() && chosen {
            return Err("exact is all that stays: cut goes with it, keep and only do not".into());
        }
        for (what, v) in [
            ("captions_at", self.captions_at),
            ("title_at", self.title_at),
        ] {
            if v.is_some_and(|v| !(0.0..=1.0).contains(&v)) {
                return Err(format!("{what} is a height from 0 (top) to 1 (bottom)"));
            }
        }
        if !(-30.0..=-5.0).contains(&self.lufs) {
            return Err(format!(
                "{} LUFS is not a loudness to deliver; the apps play at -14",
                self.lufs
            ));
        }
        if self.most.is_some_and(|m| !(1.0..=43200.0).contains(&m)) {
            return Err("the most seconds a clip may have is at least 1".into());
        }
        if self
            .look_at
            .iter()
            .any(|l| l.1 <= l.0 || !(0.0..=1.0).contains(&l.2))
        {
            return Err(
                "look_at is [from, to, middle]: two times in the source and a place from 0 to 1"
                    .into(),
            );
        }
        if self.follow.iter().any(|f| !(0.0..=1.0).contains(&f.1)) {
            return Err(
                "follow is [time, place]: a moment of the source and a place from 0 to 1".into(),
            );
        }
        Ok(())
    }

    /// Only what differs from what would be done anyway.
    pub fn to_json(&self) -> Value {
        let plain = Edit::default();
        let mut m = Map::new();
        let mut put = |k: &str, differs: bool, v: Value| {
            if differs {
                m.insert(k.into(), v);
            }
        };
        put("for", self.place != plain.place, json!(self.place));
        put("frame", self.frame.is_some(), json!(self.frame));
        put("max_seconds", self.most.is_some(), json!(self.most));
        put("keep", self.keep.is_some(), json!(self.keep));
        put("only", !self.only.is_empty(), json!(self.only));
        put("cut", !self.cut.is_empty(), json!(self.cut));
        put("fix", !self.fix.is_empty(), json!(self.fix));
        put("full_transcript", self.full_transcript, json!(true));
        put(
            "restore_pauses",
            !self.restore_pauses.is_empty(),
            json!(self.restore_pauses),
        );
        put("protect", !self.protect.is_empty(), json!(self.protect));
        put("exact", !self.exact.is_empty(), json!(self.exact));
        put("pauses", self.pauses, json!(true));
        put("ums", self.ums, json!(true));
        put("captions", !self.captions, json!(false));
        put(
            "old_captions",
            self.old_captions != Old::Auto,
            json!(self.old_captions.name()),
        );
        put("style", self.style != plain.style, json!(self.style));
        put("accent", self.accent.is_some(), json!(self.accent));
        put(
            "captions_at",
            self.captions_at.is_some(),
            json!(self.captions_at),
        );
        put("title", self.title.is_some(), json!(self.title));
        put("title_at", self.title_at.is_some(), json!(self.title_at));
        put("look_at", !self.look_at.is_empty(), json!(self.look_at));
        put("follow", !self.follow.is_empty(), json!(self.follow));
        put("lufs", self.lufs != plain.lufs, json!(self.lufs));
        Value::Object(m)
    }

    /// Read what [`Edit::to_json`] writes. A key it does not know is refused: it would be a wish
    /// nobody hears.
    pub fn from_json(v: &Value) -> Result<Edit, String> {
        let mut e = Edit::default();
        let all = v.as_object().ok_or("an edit is a JSON object")?;
        for (k, v) in all {
            let wrong = || format!("{k} cannot be {v}");
            let text = || v.as_str().map(String::from).ok_or_else(wrong);
            let number = || v.as_f64().ok_or_else(wrong);
            let yes = || v.as_bool().ok_or_else(wrong);
            let empty = v.is_null() || v.as_str() == Some("");
            match k.as_str() {
                "source" | "job" => {}
                _ if empty => {}
                "for" => e.place = text()?,
                "frame" => e.frame = Some(text()?),
                "max_seconds" => e.most = Some(number()?),
                "keep" => {
                    let list = match v {
                        Value::String(s) => sentences::numbers(s, usize::MAX)?,
                        _ => whole_numbers(v).ok_or_else(wrong)?,
                    };
                    e.keep = Some(list);
                }
                "only" => e.only = stretches(v).ok_or_else(wrong)?,
                "cut" => e.cut = stretches(v).ok_or_else(wrong)?,
                "fix" => {
                    let one = |p: &Value| Some((p[0].as_f64()?, p[1].as_str()?.to_string()));
                    e.fix = v
                        .as_array()
                        .and_then(|a| a.iter().map(one).collect())
                        .ok_or_else(wrong)?;
                }
                "full_transcript" => e.full_transcript = yes()?,
                "restore_pauses" => e.restore_pauses = stretches(v).ok_or_else(wrong)?,
                "protect" => e.protect = stretches(v).ok_or_else(wrong)?,
                "exact" => e.exact = stretches(v).ok_or_else(wrong)?,
                "pauses" => e.pauses = yes()?,
                "ums" => e.ums = yes()?,
                "captions" => e.captions = yes()?,
                "old_captions" => {
                    let name = text()?;
                    one_of("old_captions", &name, Old::NAMES)?;
                    e.old_captions = Old::named(&name).unwrap_or_default();
                }
                "style" => e.style = text()?,
                "accent" => e.accent = Some(text()?),
                "captions_at" => e.captions_at = Some(number()?),
                "title" => e.title = Some(text()?),
                "title_at" => e.title_at = Some(number()?),
                "look_at" => {
                    let three = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?));
                    e.look_at = v
                        .as_array()
                        .and_then(|a| a.iter().map(three).collect())
                        .ok_or_else(wrong)?;
                }
                "follow" => {
                    let two = |p: &Value| Some((p[0].as_f64()?, p[1].as_f64()?));
                    e.follow = v
                        .as_array()
                        .and_then(|a| a.iter().map(two).collect())
                        .ok_or_else(wrong)?;
                }
                "lufs" => e.lufs = number()?,
                _ => {
                    const KNOWN: [&str; 23] = [
                        "for",
                        "frame",
                        "max_seconds",
                        "keep",
                        "only",
                        "cut",
                        "fix",
                        "full_transcript",
                        "restore_pauses",
                        "protect",
                        "exact",
                        "pauses",
                        "ums",
                        "captions",
                        "old_captions",
                        "style",
                        "accent",
                        "captions_at",
                        "title",
                        "title_at",
                        "look_at",
                        "follow",
                        "lufs",
                    ];
                    let near = close_match(k, &KNOWN);
                    return Err(format!(
                        "an edit has no {k:?}{}",
                        near.map_or(String::new(), |n| format!("; did you mean {n:?}?"))
                    ));
                }
            }
        }
        Ok(e)
    }
}

/// Stretches of time: pairs of seconds, or the text [`ranges`] reads.
fn stretches(v: &Value) -> Option<Vec<(f64, f64)>> {
    if let Some(t) = v.as_str() {
        return ranges(t).ok();
    }
    v.as_array()?
        .iter()
        .map(|p| Some((p[0].as_f64()?, p[1].as_f64()?)))
        .collect()
}

/// `12.5`, `1:30`, `1:02:03.5`, `1m30s`: a moment in seconds.
pub fn time(text: &str) -> Option<f64> {
    // nothing here is a thousand hours long; a photo for 1e9 seconds would be written for days
    read(text).filter(|t| *t <= 3.6e6)
}

fn read(text: &str) -> Option<f64> {
    if let Some(t) = crate::clock::with_units(text) {
        return Some(t);
    }
    let mut parts = text.trim().rsplit(':');
    let seconds: f64 = parts.next()?.trim().parse().ok()?;
    let mut more = 0.0;
    let mut of = 60.0;
    for p in parts {
        more += p.trim().parse::<u32>().ok()? as f64 * of;
        of *= 60.0;
    }
    (seconds.is_finite() && seconds >= 0.0 && of <= 216000.0).then_some(seconds + more)
}

/// `1:00-2:00, 95.5-99`: stretches of time in seconds, minutes or hours, as people write them.
pub fn ranges(text: &str) -> Result<Vec<(f64, f64)>, String> {
    let one = |p: &str| {
        let (a, b) = p.split_once(['-', '–'])?;
        let (a, b) = (time(a)?, time(b)?);
        (a < b).then_some((a, b))
    };
    text.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| {
            one(p)
                .ok_or_else(|| format!("{p:?} is not a stretch of time like 12.5-14 or 1:00-2:00"))
        })
        .collect::<Result<Vec<_>, _>>()
        .and_then(|r| {
            if r.is_empty() {
                Err("no stretch of time is given".into())
            } else {
                Ok(r)
            }
        })
}

fn whole_numbers(v: &Value) -> Option<Vec<usize>> {
    v.as_array()?
        .iter()
        .map(|n| n.as_u64().map(|n| n as usize))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_is_written_as_short_as_it_can_be_and_read_back() {
        assert_eq!(Edit::default().to_json(), json!({}));
        let e = Edit {
            keep: Some(vec![1, 2, 5]),
            only: vec![(60.0, 120.5)],
            cut: vec![(3.25, 4.0)],
            restore_pauses: vec![(8.5, 9.75)],
            fix: vec![(7.1, "FFmpeg".to_string())],
            full_transcript: true,
            title: Some("Three things".into()),
            frame: Some("1:1".into()),
            look_at: vec![(1.0, 2.5, 0.3)],
            ..Edit::default()
        };
        assert_eq!(Edit::from_json(&e.to_json()).unwrap(), e);
        assert_eq!(e.size(), (1080, 1080));
    }

    #[test]
    fn a_wish_nobody_would_hear_is_refused_with_the_near_one() {
        let said = Edit::from_json(&json!({"titel": "x"})).unwrap_err();
        assert!(said.contains("did you mean \"title\""), "{said}");
        assert!(Edit::from_json(&json!({"keep": "all"})).is_err());
        assert_eq!(
            Edit::from_json(&json!({"keep": "1-3,7"})).unwrap().keep,
            Some(vec![1, 2, 3, 7])
        );
    }

    #[test]
    fn numbers_that_do_not_exist_are_named() {
        let e = Edit {
            keep: Some(vec![1, 9]),
            ..Edit::default()
        };
        assert!(e.check(8).unwrap_err().contains("1 to 8"));
        assert!(Edit::default().check(0).is_ok());
        let e = Edit {
            cut: vec![(5.0, 4.0)],
            ..Edit::default()
        };
        assert!(e.check(8).is_err());
    }

    #[test]
    fn stretches_of_time_are_read_as_people_write_them() {
        assert_eq!(
            ranges("1:00-2:00, 95.5-99,1:00:00-1:00:01.5").unwrap(),
            [(60.0, 120.0), (95.5, 99.0), (3600.0, 3601.5)]
        );
        for wrong in ["", "12", "5-4", "a-b", "-3", "1:2:3:4-9", "1e999-2"] {
            assert!(ranges(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_place_brings_its_frame_and_its_length() {
        let e = Edit {
            place: "x".into(),
            ..Edit::default()
        };
        assert_eq!((e.size(), e.most()), ((1080, 1080), 140.0));
    }
}
