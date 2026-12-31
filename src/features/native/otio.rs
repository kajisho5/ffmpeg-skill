//! OpenTimelineIO interchange. All record and source offsets are integer
//! frames. Only the interchange boundary uses OTIO RationalTime doubles.
use super::*;
use edl::Clock;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
fn name<'a>(d: &'a Value, k: &str) -> &'a str {
    d[k].as_str().unwrap_or("")
}
fn kind(d: &Value) -> &str {
    name(d, "OTIO_SCHEMA").split('.').next().unwrap_or("")
}
fn list<'a>(d: &'a Value, k: &str) -> Result<&'a [Value], String> {
    match d.get(k) {
        None | Some(Value::Null) => Ok(&[]),
        Some(a) => a
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| format!("{k} must be an array")),
    }
}
fn frames(v: &Value) -> Result<i64, String> {
    v.as_i64()
        .filter(|n| n.abs_diff(0) < 1_000_000_000)
        .ok_or_else(|| "invalid frame count".into())
}
#[derive(Clone, Copy)]
struct Rate([u32; 2]);
impl Rate {
    fn parse(v: &Value) -> Result<Self, String> {
        let val = v
            .as_str()
            .map(str::to_owned)
            .unwrap_or_else(|| v.to_string());
        let f = val.parse::<f64>().unwrap_or(0.);
        let pair = if let Some((n, d)) = val.split_once('/') {
            [n.parse().unwrap_or(0), d.parse().unwrap_or(0)]
        } else if let Some(n) = [24000, 30000, 60000]
            .into_iter()
            .find(|n| (*n as f64 / 1001. - f).abs() < 0.001)
        {
            [n, 1001]
        } else if f.fract() == 0. {
            [f as u32, 1]
        } else {
            return Err("unsupported OTIO rate".into());
        };
        Clock::new(pair, false)?;
        Ok(Self(pair))
    }
    fn fps(self) -> f64 {
        self.0[0] as f64 / self.0[1] as f64
    }
    fn label(self) -> String {
        let [n, d] = self.0;
        if d == 1 {
            n.to_string()
        } else {
            format!("{n}/{d}")
        }
    }
    fn rt(self, v: i64) -> Value {
        json!({"OTIO_SCHEMA":"RationalTime.1","rate":self.fps(),"value":v as f64})
    }
    fn range(self, start: i64, len: i64) -> Value {
        json!({"OTIO_SCHEMA":"TimeRange.1","start_time":self.rt(start),"duration":self.rt(len)})
    }
    fn read(self, t: &Value) -> Result<i64, String> {
        Ok(self.exact(t)?.round() as i64)
    }
    fn exact(self, t: &Value) -> Result<f64, String> {
        let rate = t["rate"]
            .as_f64()
            .filter(|v| *v > 0.)
            .ok_or("missing RationalTime rate")?;
        let value = t["value"].as_f64().ok_or("missing RationalTime value")? * self.fps() / rate;
        check(value.abs() < 1e9, "OTIO time out of bounds")?;
        Ok(value)
    }
    fn gap(self, n: i64) -> Value {
        json!({"OTIO_SCHEMA":"Gap.1","name":"","source_range":self.range(0,n),"metadata":{},"markers":[],"effects":[],"enabled":true})
    }
}
fn url(path: &str, legacy_file_urls: bool) -> String {
    let p = path.replace('\\', "/");
    let mut s = if p.starts_with("//") {
        "file:"
    } else if p.starts_with('/') {
        "file://"
    } else if p.as_bytes().get(1) == Some(&b':') {
        "file:///"
    } else if legacy_file_urls {
        // The old writer placed the first relative component in the host
        // field. Use this spelling only when explicitly requested.
        "file://"
    } else {
        return path.into();
    }
    .to_string();
    for b in p.bytes() {
        if b.is_ascii_alphanumeric() || b"/:._~-".contains(&b) {
            s.push(b as char)
        } else {
            write!(s, "%{b:02X}").unwrap()
        }
    }
    s
}
fn path(url: &str) -> Result<String, String> {
    let Some(mut p) = url.strip_prefix("file:") else {
        return Ok(url.into());
    };
    if let Some(s) = p.strip_prefix("//localhost/") {
        p = &p[p.len() - s.len() - 1..]
    } else if p.starts_with("///") {
        p = &p[2..]
    }
    if p.starts_with('/') && p.as_bytes().get(2) == Some(&b':') {
        p = &p[1..]
    }
    let mut it = p.bytes();
    let mut bytes = vec![];
    while let Some(b) = it.next() {
        bytes.push(if b == b'%' {
            let mut hex = || {
                it.next()
                    .and_then(|x| (x as char).to_digit(16))
                    .ok_or("invalid media URL")
            };
            (hex()? * 16 + hex()?) as u8
        } else {
            b
        })
    }
    String::from_utf8(bytes).map_err(|e| e.to_string())
}
fn group(schema: &str, label: &str, children: Vec<Value>) -> Value {
    json!({"OTIO_SCHEMA":schema,"name":label,"children":children,"metadata":{},"markers":[],"effects":[],"enabled":true,"source_range":null})
}
struct Writer<'a> {
    tl: &'a Value,
    r: Rate,
    length: i64,
    legacy_file_urls: bool,
}
impl Writer<'_> {
    fn clip(&self, id: &str, label: &str, start: i64, n: i64, meta: Value, on: bool) -> Answer {
        let a = &self.tl["assets"][id];
        check(
            !name(a, "path").is_empty() && start >= 0 && n > 0,
            "missing asset or invalid source range",
        )?;
        let r = self.r;
        let mut base = 0;
        if let Some(tc) = a["start_timecode"].as_str() {
            let ar = if a["fps"].is_null() {
                r
            } else {
                Rate::parse(&a["fps"])?
            };
            base = (Clock::new(ar.0, a["drop_frame"] == true)?.frames(tc)? as f64 * r.fps()
                / ar.fps())
            .round() as i64;
        }
        let avail = if a["duration_frames"].is_null() {
            Value::Null
        } else {
            let dur = frames(&a["duration_frames"])?;
            check(start + n <= dur, "clip exceeds available_range")?;
            r.range(base, dur)
        };
        let mut reference = json!({"OTIO_SCHEMA":"ExternalReference.1","metadata":{"nle_bridge":{"asset":id}},"name":name(a,"name"),"available_range":avail,"available_image_bounds":null,"target_url":url(name(a,"path"),self.legacy_file_urls)});
        if avail.is_null() && base != 0 {
            reference["metadata"]["nle_bridge"]["origin_frames"] = json!(base);
        }
        Ok(
            json!({"OTIO_SCHEMA":"Clip.2","metadata":{"nle_bridge":meta},"name":label,"source_range":r.range(base+start,n),"effects":[],"markers":[],"enabled":on,"media_references":{"DEFAULT_MEDIA":reference},"active_media_reference_key":"DEFAULT_MEDIA"}),
        )
    }
    fn stack(&self, item: &Value, mut meta: Value, start: i64, len: i64) -> Answer {
        let mc = &self.tl["multicam"];
        let active = &item["multicam"]["angle"];
        let mut children = vec![];
        let mut at = None;
        let angles = list(mc, "angles")?;
        check((2..=64).contains(&angles.len()), "expected 2..64 angles")?;
        for a in angles {
            let asset = name(a, "asset");
            let offset = frames(&a["offset_frames"])?;
            let on = a["angle"] == *active;
            let media = &self.tl["assets"][asset];
            if on {
                check(
                    at.is_none() && asset == name(item, "asset"),
                    "ambiguous multicam angle",
                )?;
                at = Some(offset + start)
            }
            let pos = offset.max(0);
            let extent = if on {
                self.length.max(offset + start + len)
            } else {
                self.length.max(pos + 1)
            };
            let end = media["duration_frames"]
                .as_i64()
                .map(|d| extent.min(offset.saturating_add(d)))
                .unwrap_or(extent);
            check(
                end > pos && (!on || (offset + start >= pos && offset + start + len <= end)),
                "multicam angle cannot cover source range",
            )?;
            let mut clips = vec![];
            if pos > 0 {
                clips.push(self.r.gap(pos))
            }
            let label = name(media, "name");
            clips.push(self.clip(
                asset,
                label,
                pos - offset,
                end - pos,
                json!({"angle":a["angle"],"offset_frames":offset}),
                true,
            )?);
            let mut tr = group("Track.1", label, clips);
            tr["kind"] = json!("Video");
            tr["enabled"] = json!(on);
            tr["metadata"] = json!({"nle_bridge":{"angle":a["angle"]}});
            children.push(tr)
        }
        let at = at
            .filter(|x| *x >= 0)
            .ok_or("invalid multicam offset or angle")?;
        let mut st = group("Stack.1", name(item, "name"), children);
        meta["multicam"] = json!({"group":mc["id"],"angle":active});
        meta["multicam_name"] = mc["name"].clone();
        st["metadata"] = json!({"nle_bridge":meta});
        st["source_range"] = self.r.range(at, len);
        st["enabled"] = json!(item["enabled"] != false);
        Ok(st)
    }
}
fn export(t: &Value, legacy_file_urls: bool) -> Answer {
    check(
        t.get("schema").is_none_or(|s| s == "nle-bridge/timeline@1") && t["tracks"].is_array(),
        "invalid timeline schema or missing tracks",
    )?;
    check(
        t.get("drop_frame").is_none_or(Value::is_boolean),
        "invalid drop_frame",
    )?;
    let r = Rate::parse(&t["rate"])?;
    let drop = t["drop_frame"] == true;
    let clock = Clock::new(r.0, drop)?;
    let tc =
        t["start_timecode"]
            .as_str()
            .unwrap_or(if drop { "00:00:00;00" } else { "00:00:00:00" });
    let start = clock.frames(tc)?;
    let mut writer = Writer {
        tl: t,
        r,
        length: 0,
        legacy_file_urls,
    };
    let mut tracks = vec![];
    let mut warns = vec![];
    let mut ids = BTreeSet::new();
    let source = list(t, "tracks")?;
    check(!source.is_empty(), "missing tracks")?;
    let angles = list(&t["multicam"], "angles")?;
    let mut count = 0;
    for tr in source {
        for item in list(tr, "items")? {
            if !item["multicam"].is_null() {
                count += angles.len();
                check(count <= 10000, "too many multicam entries")?;
                let angle = angles
                    .iter()
                    .find(|a| a["angle"] == item["multicam"]["angle"])
                    .ok_or("missing angle")?;
                writer.length = writer.length.max(
                    frames(&item["source_in"])?
                        + frames(&angle["offset_frames"])?
                        + frames(&item["record_out"])?
                        - frames(&item["record_in"])?,
                )
            }
        }
    }
    for tr in source {
        let video = match name(tr, "kind") {
            "video" => true,
            "audio" => false,
            _ => return Err("unsupported track".into()),
        };
        let mut pos = 0;
        let mut children = vec![];
        for item in list(tr, "items")? {
            let id = name(item, "id");
            let a = frames(&item["record_in"])?;
            let b = frames(&item["record_out"])?;
            let n = b - a;
            check(
                !id.is_empty() && ids.insert(id) && a >= pos && n > 0,
                "duplicate id, overlapping or empty clip",
            )?;
            if a > pos {
                children.push(r.gap(a - pos))
            }
            check(
                matches!(name(item, "kind"), "" | "clip"),
                "titles and generators need a rendered layer",
            )?;
            let first = frames(&item["source_in"])?;
            check(
                item["source_out"].is_null() || item["source_out"] == first + n,
                "unsupported speed or mismatched source duration",
            )?;
            check(
                item["speed"].is_null() || item["speed"] == 1 || item["speed"] == 1.,
                "unsupported speed: render the clip first",
            )?;
            check(
                item["reverse"].is_null() || item["reverse"] == false,
                "unsupported reverse: render the clip first",
            )?;
            let mut meta = json!({"id":id,"kind":"clip"});
            for k in ["gain_db", "layer"] {
                if !item[k].is_null() {
                    meta[k] = item[k].clone()
                }
            }
            if !item["gain_db"].is_null() {
                warns.push(json!({"code":"LEVEL_METADATA_ONLY","item":id}))
            }
            let dz = &item["transition_in"];
            if !dz.is_null() {
                let f = frames(&dz["frames"])?;
                let before = frames(&dz["before"])?;
                check(
                    name(dz, "type") == "dissolve"
                        && a == pos
                        && pos > 0
                        && f > 0
                        && (0..=f).contains(&before),
                    "invalid dissolve",
                )?;
                children.push(json!({"OTIO_SCHEMA":"Transition.1","metadata":{"nle_bridge":{"item":id}},"name":if video{"Cross Dissolve"}else{"Cross Fade (+3dB)"},"transition_type":"SMPTE_Dissolve","in_offset":r.rt(before),"out_offset":r.rt(f-before)}))
            }
            children.push(if video && !item["multicam"].is_null() {
                writer.stack(item, meta, first, n)?
            } else {
                writer.clip(
                    name(item, "asset"),
                    name(item, "name"),
                    first,
                    n,
                    meta,
                    item["enabled"] != false,
                )?
            });
            pos = b
        }
        let mut track = group("Track.1", name(tr, "name"), children);
        track["kind"] = json!(if video { "Video" } else { "Audio" });
        track["enabled"] = json!(tr["enabled"] != false);
        tracks.push(track)
    }
    let mut stack = group("Stack.1", "tracks", tracks);
    let mut markers = vec![];
    for m in list(t, "markers")? {
        let at = frames(&m["at_frame"])?;
        let len = frames(m.get("duration_frames").unwrap_or(&json!(0)))?;
        check(at >= 0 && len >= 0, "invalid marker")?;
        markers.push(json!({"OTIO_SCHEMA":"Marker.2","name":name(m,"name"),"metadata":{"nle_bridge":{"kind":m["kind"].as_str().unwrap_or("marker")}},"color":m["color"].as_str().unwrap_or("GREEN"),"comment":name(m,"comment"),"marked_range":r.range(at,len)}))
    }
    stack["markers"] = json!(markers);
    check(
        list(t, "captions")?.is_empty(),
        "export captions separately before OTIO conversion",
    )?;
    Ok(
        json!({"otio":{"OTIO_SCHEMA":"Timeline.1","metadata":{"nle_bridge":{"schema":"nle-bridge/timeline@1","rate":r.label(),"drop_frame":drop,"start_timecode":tc}},"name":name(t,"name"),"tracks":stack,"global_start_time":r.rt(start as i64)},"warnings":warns}),
    )
}

struct Reader {
    r: Rate,
    assets: Value,
    paths: BTreeMap<String, (String, f64, Option<f64>)>,
    ids: BTreeSet<String>,
    warnings: Vec<Value>,
    mc: Value,
}
impl Reader {
    fn asset(&mut self, c: &Value) -> Result<(String, f64), String> {
        let a = if c["media_references"].is_null() {
            &c["media_reference"]
        } else {
            &c["media_references"][c["active_media_reference_key"]
                .as_str()
                .unwrap_or("DEFAULT_MEDIA")]
        };
        check(
            kind(a) == "ExternalReference",
            "missing or unsupported OTIO media reference",
        )?;
        let p = path(name(a, "target_url"))?;
        check(!p.is_empty(), "missing media URL")?;
        let mut id = name(&a["metadata"]["nle_bridge"], "asset").to_string();
        if id.is_empty() {
            id = format!("m{}", self.paths.len() + 1)
        }
        while self.assets.get(&id).is_some() {
            id.push('_')
        }
        let range = &a["available_range"];
        // Validate in the unquantized source clock. On a mixed-rate
        // timeline a full clip may occupy either floor or ceil frames.
        let (origin, available) = if range.is_null() {
            (
                a["metadata"]["nle_bridge"]
                    .get("origin_frames")
                    .map(frames)
                    .transpose()?
                    .unwrap_or(0) as f64,
                None,
            )
        } else {
            (
                self.r.exact(&range["start_time"])?,
                Some(self.r.exact(&range["duration"])?),
            )
        };
        let relative = self.r.exact(&c["source_range"]["start_time"])? - origin;
        let span = self.r.exact(&c["source_range"]["duration"])?;
        const EPS: f64 = 1e-6;
        check(
            origin >= 0.
                && relative >= -EPS
                && span > 0.
                && available.is_none_or(|n| n > 0. && relative + span <= n + EPS),
            "invalid or exceeded available_range",
        )?;
        if let Some((id, prior, length)) = self.paths.get(&p) {
            check(
                (origin - prior).abs() <= EPS
                    && match (available, *length) {
                        (Some(a), Some(b)) => (a - b).abs() <= EPS,
                        (None, None) => true,
                        _ => false,
                    },
                "conflicting available ranges for media URL",
            )?;
            return Ok((id.clone(), relative));
        }
        let start = origin.round() as i64;
        let len = available.map(|n| ((n - EPS).ceil() as i64).max(1));
        let tc = if start == 0 {
            None
        } else {
            Some(Clock::new(self.r.0, false)?.label(start as u64)?)
        };
        let mut label = name(a, "name");
        if label.is_empty() {
            label = p.rsplit(['/', '\\']).next().unwrap_or("")
        }
        self.assets[&id] = json!({"path":p,"name":label,"duration_frames":len,"start_timecode":tc});
        self.paths.insert(p, (id.clone(), origin, available));
        Ok((id, relative))
    }
    fn multicam(&mut self, c: &Value, meta: &Value, start: i64) -> Result<(String, i64), String> {
        let mut layout = vec![];
        let mut selected = None;
        for tr in list(c, "children")? {
            let angle = &tr["metadata"]["nle_bridge"]["angle"];
            let mut offset = 0;
            let mut track_media = false;
            for piece in list(tr, "children")? {
                let range = &piece["source_range"];
                if kind(piece) == "Gap" {
                    offset += self.r.read(&range["duration"])?;
                    continue;
                }
                check(
                    !track_media && kind(piece) == "Clip",
                    "unsupported nested multicam edits",
                )?;
                track_media = true;
                let (asset, relative) = self.asset(piece)?;
                offset -= relative.round() as i64;
                layout.push(json!({"angle":angle,"asset":asset,"name":name(tr,"name"),"offset_frames":offset}));
                if *angle == meta["multicam"]["angle"] {
                    check(
                        selected.is_none() && start >= offset,
                        "invalid selected camera",
                    )?;
                    selected = Some((asset, start - offset))
                }
            }
        }
        let id = &meta["multicam"]["group"];
        let label = meta
            .get("multicam_name")
            .filter(|v| !v.is_null())
            .unwrap_or(id);
        let mc = json!({"id":id,"name":label,"angles":layout});
        check(
            self.mc.is_null() || self.mc == mc,
            "inconsistent camera groups",
        )?;
        self.mc = mc;
        selected.ok_or_else(|| "missing selected camera".into())
    }
    fn marker(&self, m: &Value, origin: i64) -> Answer {
        let range = &m["marked_range"];
        let at = self.r.read(&range["start_time"])? + origin;
        let color = m["color"].as_str().unwrap_or("GREEN").to_uppercase();
        Ok(
            json!({"at_frame":at.max(0),"duration_frames":self.r.read(&range["duration"])?,"color":color,"kind":m["metadata"]["nle_bridge"]["kind"].as_str().unwrap_or("marker"),"name":name(m,"name"),"comment":name(m,"comment")}),
        )
    }
    fn track(&mut self, tr: &Value, markers: &mut Vec<Value>) -> Answer {
        let r = self.r;
        let label = name(tr, "name");
        let mut pos = 0;
        let mut elapsed = 0.;
        let mut items = vec![];
        let mut pending = None;
        let mut prev = false;
        check(
            kind(tr) == "Track"
                && matches!(name(tr, "kind"), "Audio" | "Video")
                && tr["children"].is_array()
                && tr["source_range"].is_null(),
            "expected untrimmed OTIO Track",
        )?;
        for (i, c) in list(tr, "children")?.iter().enumerate() {
            let ty = kind(c);
            if ty == "Transition" {
                check(
                    prev && pending.is_none() && c["transition_type"] == "SMPTE_Dissolve",
                    "invalid or unsupported transition",
                )?;
                let a = r.read(&c["in_offset"])?;
                let b = r.read(&c["out_offset"])?;
                check(a >= 0 && b >= 0 && a + b > 0, "invalid transition handles")?;
                pending = Some(json!({"type":"dissolve","frames":a+b,"before":a}));
                continue;
            }
            let range = &c["source_range"];
            // Quantize edit points, carrying each fractional frame into the next item.
            elapsed += r.exact(&range["duration"])?;
            let len = elapsed.round() as i64 - pos;
            check(len > 0, "missing or invalid clip length")?;
            if ty == "Gap" {
                check(pending.is_none(), "transition into gap")?;
                pos += len;
                prev = false;
                continue;
            }
            let meta = &c["metadata"]["nle_bridge"];
            let raw = r.read(&range["start_time"])?;
            let (asset, start) = match ty {
                "Clip" => {
                    let (a, relative) = self.asset(c)?;
                    let first = relative.round() as i64;
                    let offset = self.assets[&a]["duration_frames"]
                        .as_i64()
                        .map_or(first, |n| first.min(n - len));
                    (a, offset)
                }
                "Stack" if !meta["multicam"].is_null() => self.multicam(c, meta, raw)?,
                _ => return Err(format!("unsupported OTIO item {ty}")),
            };
            check(start >= 0, "negative source offset")?;
            if let Some(duration) = self.assets[&asset]["duration_frames"].as_i64() {
                check(
                    start + len <= duration,
                    "imported clip exceeds available_range",
                )?
            }
            let id = name(meta, "id");
            let base = if id.is_empty() {
                format!("{label}-{}", i + 1)
            } else {
                id.into()
            };
            let mut id = base.clone();
            let mut count = 1;
            while !self.ids.insert(id.clone()) {
                id = format!("{base}@{label}");
                if count > 1 {
                    write!(id, "-{count}").unwrap()
                }
                count += 1
            }
            for e in list(c, "effects")? {
                self.warnings.push(json!({"code":if matches!(kind(e),"LinearTimeWarp"|"FreezeFrame"|"TimeEffect"){"SPEED_NOT_IMPORTED"}else{"EFFECT_NOT_IMPORTED"},"item":id}))
            }
            let mut item = json!({"id":id,"kind":"clip","name":name(c,"name"),"asset":asset,"source_in":start,"source_out":start+len,"record_in":pos,"record_out":pos+len,"enabled":c["enabled"]!=false});
            for k in ["layer", "gain_db", "multicam"] {
                if !meta[k].is_null() {
                    item[k] = meta[k].clone()
                }
            }
            if let Some(d) = pending.take() {
                item["transition_in"] = d
            }
            for m in list(c, "markers")? {
                markers.push(self.marker(m, pos - raw)?)
            }
            items.push(item);
            pos += len;
            prev = true;
        }
        check(pending.is_none(), "dangling dissolve")?;
        if !prev && pos > 0 {
            self.warnings
                .push(json!({"code":"TRAILING_GAP","track":label,"end":pos}))
        }
        if !list(tr, "effects")?.is_empty() || !list(tr, "markers")?.is_empty() {
            self.warnings
                .push(json!({"code":"TRACK_PROPERTIES_NOT_IMPORTED","track":label}))
        }
        let mut track =
            json!({"kind":if tr["kind"]=="Audio"{"audio"}else{"video"},"name":label,"items":items});
        if tr["enabled"] == false {
            track["enabled"] = json!(false);
        }
        Ok(track)
    }
}
fn detect_rate(v: &Value) -> Option<&Value> {
    if kind(v) == "RationalTime" {
        return v.get("rate");
    }
    match v {
        Value::Object(m) => m.values().find_map(detect_rate),
        Value::Array(a) => a.iter().find_map(detect_rate),
        _ => None,
    }
}
fn import(doc: &Value) -> Answer {
    let d = if kind(doc) == "SerializableCollection" {
        list(doc, "children")?
            .iter()
            .find(|c| kind(c) == "Timeline")
            .ok_or("no Timeline")?
    } else {
        doc
    };
    check(
        kind(d) == "Timeline"
            && kind(&d["tracks"]) == "Stack"
            && d["tracks"]["children"].is_array(),
        "expected OTIO Timeline",
    )?;
    let meta = &d["metadata"]["nle_bridge"];
    let r = Rate::parse(
        meta.get("rate")
            .or_else(|| detect_rate(d))
            .ok_or("missing timeline rate")?,
    )?;
    let drop = meta["drop_frame"]
        .as_bool()
        .unwrap_or(d["metadata"]["Resolve_OTIO"]["Timecode Drop Frame"] == true);
    let clock = Clock::new(r.0, drop)?;
    let start = if d["global_start_time"].is_null() {
        0
    } else {
        r.read(&d["global_start_time"])?
    };
    check(start >= 0, "negative timeline origin")?;
    let tc = if let Some(s) = meta["start_timecode"].as_str() {
        check(
            clock.frames(s)? == start as u64,
            "conflicting timeline origins",
        )?;
        s.into()
    } else {
        clock.label(start as u64)?
    };
    let mut reader = Reader {
        r,
        assets: json!({}),
        paths: BTreeMap::new(),
        ids: BTreeSet::new(),
        warnings: vec![],
        mc: Value::Null,
    };
    let stack = &d["tracks"];
    let mut markers = vec![];
    let mut tracks = vec![];
    check(
        stack["source_range"].is_null()
            && list(stack, "effects")?.is_empty()
            && stack["enabled"] != false,
        "unsupported stack trim, effect or mute",
    )?;
    for m in list(stack, "markers")? {
        markers.push(reader.marker(m, 0)?)
    }
    for t in list(stack, "children")? {
        tracks.push(reader.track(t, &mut markers)?)
    }
    let mut timeline = json!({"name":name(d,"name"),"rate":r.label(),"drop_frame":drop,"start_timecode":tc,"assets":reader.assets,"tracks":tracks,"markers":markers,"warnings":reader.warnings,"source":{"format":"otio"}});
    if !reader.mc.is_null() {
        timeline["multicam"] = reader.mc
    }
    Ok(json!({"timeline":timeline}))
}
pub(super) fn run(d: &Value) -> Answer {
    check(
        d.as_object().is_some_and(|v| {
            v.len() == 1
                || v.len() == 2
                    && v.contains_key("timeline")
                    && v.get("legacy_file_urls").is_some_and(Value::is_boolean)
        }),
        "choose timeline or otio",
    )?;
    match (d.get("timeline"), d.get("otio")) {
        (Some(t), None) => export(t, d["legacy_file_urls"] == true),
        (None, Some(o)) => import(o),
        _ => Err("expected timeline or otio".into()),
    }
}
