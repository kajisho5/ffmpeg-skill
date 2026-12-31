//! What the finished clip has to be, and whether it is. A condition is pass, fail or not measured;
//! what was not measured never counts as passed.

use super::cache::short as few;
use super::render::Made;
use editing::edit::Edit;
use editing::plan::Plan;
use serde_json::{Value, json};

pub struct Condition {
    pub name: &'static str,
    pub want: Value,
    /// Null: not measured.
    pub got: Value,
    pub ok: bool,
}

impl Condition {
    pub fn result(&self) -> &'static str {
        match (&self.got, self.ok) {
            (Value::Null, _) => "not measured",
            (_, true) => "pass",
            _ => "fail",
        }
    }
    pub fn to_json(&self) -> Value {
        json!({"name": self.name, "want": self.want, "got": self.got, "result": self.result()})
    }
}

/// `written`: what a probe of the finished file says.
pub fn conditions(
    written: &Value,
    plan: &Plan,
    made: &Made,
    e: &Edit,
    sound: bool,
) -> Vec<Condition> {
    let mut out = vec![];
    let mut say = |name, want: Value, got: Value, ok: bool| {
        out.push(Condition {
            name,
            want,
            got,
            ok,
        })
    };
    let v = &written["video"];
    let (w, h) = (plan.frame.width, plan.frame.height);
    say(
        "frame",
        json!(format!("{w}x{h}")),
        json!(format!("{}x{}", v["width"], v["height"])),
        v["width"] == w && v["height"] == h,
    );
    let long = written["duration"].as_f64();
    let most = e.most();
    say(
        "max_seconds",
        json!(most),
        long.map_or(Value::Null, few),
        long.is_some_and(|s| s <= most + 0.05),
    );
    if long.is_some_and(|s| (s - plan.seconds()).abs() >= 0.15) {
        say(
            "length",
            few(plan.seconds()),
            long.map_or(Value::Null, few),
            false,
        );
    }
    if sound {
        // measured on the encoded track, which the clip then holds as it is
        let l = made.level;
        say(
            "loudness",
            json!(e.lufs),
            l.map_or(Value::Null, |l| few(l.lufs)),
            l.is_some_and(|l| (l.lufs - e.lufs).abs() <= 1.0),
        );
        say(
            "true_peak",
            json!(-1.0),
            l.map_or(Value::Null, |l| few(l.peak)),
            l.is_some_and(|l| l.peak <= -1.0),
        );
        if let Some(rest) = made.longest_rest.filter(|_| !e.pauses) {
            // half a second is left alone, and an edge is heard to a tenth
            say("longest_pause", json!(0.7), few(rest), rest <= 0.7);
        }
    }
    let path = &plan.window.path;
    if path.with_face > 0 && e.look_at.is_empty() {
        let part = path.in_frame as f64 / path.with_face as f64;
        say("face_in_frame", json!(1.0), few(part), part >= 0.98);
    }
    if let Some((_, (x, y, cw, ch))) = &made.captions {
        let safe = e.safe();
        let (fw, fh) = (w as f64, h as f64);
        let side = safe.left.max(safe.right) * 0.85;
        let clear = *x as f64 >= side * fw
            && (x + cw) as f64 <= (1.0 - side) * fw
            && *y as f64 >= safe.top * fh
            && (y + ch) as f64 <= (1.0 - safe.bottom) * fh + 1.0;
        say(
            "captions",
            json!("clear of the app's buttons"),
            json!({"x": x, "y": y, "width": cw, "height": ch}),
            clear,
        );
    }
    out
}
