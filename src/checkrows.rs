//! The rows of `check`: one fact of the file each, held against a limit or only shown.

use serde_json::{Value, json};

/// The status of a fact nothing is asked of.
pub const SHOWN: &str = "INFO";

#[derive(Default)]
pub struct Rows {
    pub rows: Vec<Value>,
    /// The rows whose limit is a platform's own, which it changes: missed, they warn.
    guidance: Vec<&'static str>,
    note: String,
}

impl Rows {
    pub fn new(guidance: Vec<&'static str>, note: String) -> Rows {
        Rows {
            rows: vec![],
            guidance,
            note,
        }
    }

    /// A fact held against something: PASS, WARN or FAIL. `reason` is kept for what does not pass.
    pub fn add(
        &mut self,
        name: &str,
        status: &str,
        value: impl Into<Value>,
        expected: &str,
        fix: &str,
        reason: &str,
    ) {
        let guidance = self.guidance.contains(&name);
        let passed = status == "PASS";
        let mut why = if passed { "" } else { reason }.to_string();
        if guidance && !passed {
            if !why.is_empty() {
                why.push_str("; ");
            }
            why.push_str(&self.note);
        }
        let mut row = blank(name, value.into());
        row["status"] = json!(if guidance && !passed { "WARN" } else { status });
        row["expected"] = json!(expected);
        row["fix"] = json!(if passed { "" } else { fix });
        row["reason"] = json!(why);
        row["basis"] = json!(if guidance { "guidance" } else { "requirement" });
        self.rows.push(row);
    }

    /// A fact nothing is asked of.
    pub fn show(&mut self, name: &str, value: impl Into<Value>) {
        self.rows.push(blank(name, value.into()));
    }

    /// The last row's value as a number or a name, what it was held against, and its unit.
    pub fn measured(&mut self, value: impl Into<Value>, limit: Value, unit: &str) {
        if let Some(row) = self.rows.last_mut() {
            row["measured"] = value.into();
            row["limit"] = limit;
            row["unit"] = json!(Some(unit).filter(|u| !u.is_empty()));
        }
    }

    pub fn find(&mut self, name: &str) -> Option<&mut Value> {
        self.rows.iter_mut().find(|r| r["check"] == name)
    }

    /// How many rows are held against something.
    pub fn held(&self) -> usize {
        self.rows.iter().filter(|r| r["status"] != SHOWN).count()
    }

    pub fn with(&self, status: &str) -> Vec<String> {
        let these = self.rows.iter().filter(|r| r["status"] == status);
        these
            .map(|r| r["check"].as_str().unwrap_or("").to_string())
            .collect()
    }
}

fn blank(name: &str, value: Value) -> Value {
    json!({
        "id": name.replace(' ', "_"), "check": name, "status": SHOWN, "value": value, "expected": null,
        "measured": null, "limit": null, "unit": null, "fix": "", "reason": "", "basis": null,
    })
}
