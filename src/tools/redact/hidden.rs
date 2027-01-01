//! `redact --faces` and `--words`: what must not be seen or heard when the video is out. Faces are looked for
//! in every picture and covered wherever they go, words are taken out of the sound and out of a subtitle
//! file. Nothing else of the source goes along: a title, a chapter or a track of subtitles may say the name.

use super::TOOL;
use super::people::{Hidden, Person, cells, hide, lasting, mask, people, renumbered, shots};
use super::spoken;
use crate::analysis::{
    PROBED_VIDEO, display_size, guard_sidecar, input_length, read_text_or_die, square_pixels,
    write_sidecar,
};
use crate::args::{Opt, Parsed, refuse_unread};
use crate::cache::{Cache, short};
use crate::captions::splitext_root;
use crate::decision::{
    aac_args, boxblur_chroma_radius, cfr_args, cfr_at_input, default_output, escape_filter_path,
    fmt_secs, overlay_format, video_args,
};
use crate::emit::{emit, result_video};
use crate::heard::{self, Ask};
use crate::os::ext_of;
use crate::probe::{Role, probe};
use crate::py::path_join;
use crate::runner::{ffmpeg_base, make_temp_dir, remove_temp_dir, run_ffmpeg};
use crate::see::{self, Look, Seen};
use crate::state::{die, die_hint, info, note, st};
use senses::faces::{Face, Finder};
use serde_json::{Value, json};
use std::io::Write;

/// Every picture there is: more looks a second than any file has pictures.
const EVERY: f64 = 1000.0;
/// Squares across the largest face.
const SQUARES: f32 = 6.0;
/// Pictures on a sheet.
const MOST: usize = 48;
const SHOWN: usize = 12;

pub fn asked(a: &Parsed) -> bool {
    a.flag("faces") || a.flag("list_faces") || !a.list("words").is_empty()
}

/// Everything seen in a stretch of the file, from the cache where it was looked at before. `closer`: with
/// pictures twice as large.
fn look(path: &str, shown: (i64, i64), at: (f64, f64), closer: bool) -> Result<Seen, String> {
    let cache = Cache::about(path, true);
    let on =
        json!({"shown": [shown.0, shown.1], "at": [short(at.0), short(at.1)], "closer": closer});
    if let Some(seen) = cache.get("every-face", &on).as_ref().and_then(from_kept) {
        return Ok(seen);
    }
    let finder = match closer {
        true => Finder::keener(),
        false => Finder::keen(),
    };
    let seen = see::look(&finder, path, shown, at.0, at.1, EVERY)?;
    let face = |f: &Face| json!([f.score, f.x, f.y, f.w, f.h]);
    let looks: Vec<Value> = seen
        .looks
        .iter()
        .map(|l| json!([l.t, l.faces.iter().map(face).collect::<Vec<_>>()]))
        .collect();
    cache.put(
        "every-face",
        &on,
        &json!({"cuts": seen.cuts, "looks": looks}),
    );
    Ok(seen)
}

fn from_kept(v: &Value) -> Option<Seen> {
    let number = |v: &Value| v.as_f64();
    let face = |v: &Value| {
        let n = |i: usize| v[i].as_f64().map(|x| x as f32);
        Some(Face {
            score: n(0)?,
            x: n(1)?,
            y: n(2)?,
            w: n(3)?,
            h: n(4)?,
            marks: [(0.0, 0.0); 5],
        })
    };
    let look = |v: &Value| {
        let faces = v[1].as_array()?.iter().map(face).collect::<Option<_>>()?;
        Some(Look {
            t: v[0].as_f64()?,
            faces,
        })
    };
    Some(Seen {
        looks: v["looks"]
            .as_array()?
            .iter()
            .map(look)
            .collect::<Option<_>>()?,
        cuts: v["cuts"]
            .as_array()?
            .iter()
            .map(number)
            .collect::<Option<_>>()?,
        written: vec![],
    })
}

/// One picture of a sheet: of which moment, which part of it in pixels, and what is written on it.
struct Tile {
    at: f64,
    part: Option<(i64, i64, i64, i64)>,
    says: String,
}

/// A sheet of pictures of `path`.
fn sheet(path: &str, square: &str, tiles: &[Tile], size: (i64, i64), out: &str) -> bool {
    let cols = (tiles.len() as f64).sqrt().ceil() as usize;
    let cols = if tiles.len() > 4 {
        cols.max(4)
    } else {
        tiles.len()
    };
    let rows = tiles.len().div_ceil(cols);
    let font = crate::analysis::default_font_file("DejaVu Sans")
        .map(|f| format!("fontfile={}:", escape_filter_path(&f)))
        .unwrap_or_default();
    let writes = crate::runner::ffmpeg_filters().contains("drawtext");
    let square = if square.is_empty() {
        String::new()
    } else {
        format!("{square},")
    };
    let mut cmd = ffmpeg_base();
    let (mut graph, mut all) = (String::new(), String::new());
    for (i, t) in tiles.iter().enumerate() {
        cmd.extend(["-threads", "1", "-ss"].map(String::from));
        cmd.extend([format!("{:.4}", t.at.max(0.0)), "-i".into(), path.into()]);
        let part = t.part.map_or(String::new(), |(x, y, w, h)| {
            format!("crop={w}:{h}:{x}:{y}:exact=1,")
        });
        let text = match writes {
            true => format!(
                ",drawtext={font}text='{}':x=8:y=8:fontsize=20:fontcolor=white:box=1:boxcolor=black@0.7:boxborderw=5",
                t.says.replace(':', "\\:")
            ),
            false => String::new(),
        };
        graph += &format!(
            "[{i}:v:0]{square}{part}scale={}:{},setsar=1{text},trim=end_frame=1,setpts=0[t{i}];",
            size.0, size.1
        );
        all += &format!("[t{i}]");
    }
    graph += &format!(
        "{all}concat=n={}:v=1:a=0,tile={cols}x{rows}:padding=2:margin=2:color=0x202020,format=rgb24[sheet]",
        tiles.len()
    );
    cmd.extend(["-filter_complex", &graph, "-map", "[sheet]"].map(String::from));
    cmd.extend(["-frames:v", "1", "-update", "1", out].map(String::from));
    run_ffmpeg(cmd, false).ok()
}

/// The numbers of `--except`.
fn numbers(list: &str, most: usize) -> Vec<usize> {
    editing::sentences::numbers(list, most).unwrap_or_else(|why| {
        die_hint(
            format!("--except {list}: {why}"),
            "--list-faces writes a picture with the number of every face",
        )
    })
}

/// A face with what is around it, as a square in pixels.
fn around(f: &Face, (w, h): (i64, i64)) -> (i64, i64, i64, i64) {
    let side = ((f.w as f64 * w as f64).max(f.h as f64 * h as f64) * 2.0).round() as i64;
    let side = side.clamp(16, w.min(h).max(16)).min(w).min(h);
    let at = |middle: f32, all: i64| {
        ((middle as f64 * all as f64).round() as i64 - side / 2).clamp(0, all - side)
    };
    (at(f.cx(), w), at(f.cy(), h), side, side)
}

/// Everybody in the file. Where somebody was lost for a moment, or everywhere if it is to be thorough, it is
/// looked at a second time and closer, and whoever is found then is hidden as well, with a number behind the
/// others: a number means the same one whether it is thorough or not.
fn everyone(
    path: &str,
    shown: (i64, i64),
    long: f64,
    thorough: bool,
) -> Result<Vec<Person>, String> {
    let mut seen = look(path, shown, (0.0, long + 1.0), false)?;
    let count = |seen: &Seen| people(&lasting(&seen.looks, long), &shots(seen), long);
    let mut all = count(&seen);
    let lost = hide(&all.iter().collect::<Vec<_>>(), long).unsure;
    let mut closer: Vec<(Vec<(f64, f64)>, Vec<Look>)> = vec![];
    if thorough {
        let looks = look(path, shown, (0.0, long + 1.0), true)?.looks;
        closer.push((lost, looks.clone()));
        closer.push((vec![(0.0, f64::INFINITY)], looks));
    } else if !lost.is_empty() {
        let mut looks = vec![];
        for at in &lost {
            looks.extend(look(path, shown, *at, true)?.looks);
        }
        closer.push((lost, looks));
    }
    for (when, looks) in closer {
        let inside = |l: &&Look| when.iter().any(|w| l.t >= w.0 - 1e-3 && l.t <= w.1 + 1e-3);
        for l in looks.iter().filter(inside) {
            let n = seen.looks.partition_point(|o| o.t < l.t - 1e-3);
            let Some(o) = seen.looks.get_mut(n).filter(|o| o.t < l.t + 1e-3) else {
                continue;
            };
            for f in &l.faces {
                if o.faces.iter().all(|k| k.overlap(f) < 0.3) {
                    o.faces.push(f.clone());
                }
            }
        }
        all = renumbered(&all, count(&seen));
    }
    Ok(all)
}

/// Whether a file of this kind takes the picture as it is.
fn holds(output: &str, codec: &str) -> bool {
    match ext_of(output).to_lowercase().as_str() {
        ".mp4" | ".m4v" => ["h264", "hevc", "av1", "vp9", "mpeg4"].contains(&codec),
        ".mov" => ["h264", "hevc", "mpeg4", "prores", "mjpeg", "dnxhd"].contains(&codec),
        ".mkv" => true,
        _ => false,
    }
}

pub fn main(a: &Parsed, opts: &[Opt], crf: i64, preset: &str) {
    let listing = a.flag("list_faces");
    let faces = a.flag("faces") && !listing;
    let wanted = spoken::list(&a.list("words"));
    let speaks = !wanted.is_empty() && !listing;
    if !a.list("words").is_empty() && wanted.is_empty() {
        die("--words: there is no word in it");
    }
    if let Some(o) = ["x", "y", "width", "height"]
        .iter()
        .find(|o| a.int(o).is_some())
    {
        die_hint(
            format!(
                "--{o} is a fixed rectangle; faces and words are hidden in a call of their own"
            ),
            "hide the rectangle in the file this call writes",
        );
    }
    refuse_unread(
        a,
        opts,
        &[
            (
                "blur_strength",
                false,
                "with a rectangle: here the face gives the size",
            ),
            (
                "block_size",
                false,
                "with a rectangle: here the face gives the size",
            ),
            ("except", faces, "with --faces"),
            ("thorough", faces || listing, "with --faces"),
            ("no_picture", faces, "with --faces"),
            ("mode", faces, "with --faces or a rectangle"),
            ("over_words", speaks, "with --words"),
            ("captions", speaks, "with --words"),
            ("fps", faces, "with --faces or a rectangle"),
        ],
    );
    let mode = match a.given.contains(&"mode") {
        true => a.str("mode").unwrap(),
        false => "pixelate".into(),
    };
    if mode == "delogo" {
        die_hint(
            "--mode delogo takes a mark out of a fixed place, and a face moves",
            "--faces --mode pixelate, blur or solid",
        );
    }
    if a.str("plan").is_some_and(|p| !p.is_empty()) {
        die_hint(
            "--plan cannot hold what is hidden here: it is found again in every run",
            "run it without --plan; --dry-run says what would be done",
        );
    }
    let fps = a.rate("fps");
    let meta = probe(&a.input, Role::Input);
    let video = &meta["video"];
    if video.is_null() {
        die("input has no video stream");
    }
    let streams = meta["audio_streams"].as_array().map_or(0, Vec::len) as i128;
    let stream = a.int("audio_stream").unwrap_or(0);
    if streams > 0 && !(0..streams).contains(&stream) || stream != 0 && streams == 0 {
        die(format!(
            "--audio-stream {stream}: input has {streams} audio stream(s)"
        ));
    }
    if speaks && streams == 0 {
        die("--words: the input has no sound");
    }
    let output = a.str("output").filter(|o| !o.is_empty());
    // an encoder takes no odd side: the last row or column goes
    let shown = display_size(video);
    let size = (shown.0.max(2) & !1, shown.1.max(2) & !1);
    let square = square_pixels(video);
    let long = input_length(&meta, &a.input);
    let dry = st().dry_run;

    let mut everybody: Vec<Person> = vec![];
    if faces || listing {
        info("looking for faces in every picture");
        everybody = everyone(&a.input, shown, long, a.flag("thorough"))
            .unwrap_or_else(|why| die(format!("the pictures could not be looked at: {why}")));
    }
    let told = |p: &Person| json!({"face": p.number, "from": short(p.from()), "to": short(p.to())});

    if listing {
        if everybody.is_empty() {
            die("--list-faces: no face was found in any picture");
        }
        let out = output.unwrap_or_else(|| format!("{}_faces.png", splitext_root(&a.input)));
        if ![".png", ".jpg", ".jpeg"].contains(&ext_of(&out).to_lowercase().as_str()) {
            die("--list-faces writes a picture: name a .png");
        }
        guard_sidecar(&out, &[&a.input], &[]);
        // the longest ones where there is no room for all
        let mut shown: Vec<&Person> = everybody.iter().collect();
        shown.sort_by(|a, b| (b.to() - b.from()).total_cmp(&(a.to() - a.from())));
        shown.truncate(MOST);
        shown.sort_by_key(|p| p.number);
        let tile = |p: &&Person| {
            let (at, f) = p.best();
            Tile {
                at: *at,
                part: Some(around(f, size)),
                says: format!("{}  {:.1}-{:.1} s", p.number, p.from(), p.to()),
            }
        };
        let tiles: Vec<Tile> = shown.iter().map(tile).collect();
        if !sheet(&a.input, &square, &tiles, (240, 240), &out) {
            die("the picture with the faces could not be written");
        }
        let n = everybody.len();
        if n > MOST {
            note(format!(
                "{} more faces were seen only for a moment and have no room here",
                n - MOST
            ));
        }
        info(&format!("wrote {out} ({n} faces)"));
        emit(
            &out,
            vec![("faces".into(), everybody.iter().map(told).collect())],
        );
        return;
    }

    let output = output.unwrap_or_else(|| default_output(&a.input, TOOL));
    let root = splitext_root(&output);
    let captions = a.str("captions").filter(|c| !c.is_empty());
    let mut beside: Vec<String> = vec![];
    let written = captions.as_ref().map(|c| {
        let ext = ext_of(c).to_lowercase();
        if ![".srt", ".vtt"].contains(&ext.as_str()) {
            die(format!(
                "--captions {c}: a .srt or a .vtt file is read here"
            ));
        }
        let out = format!("{root}{ext}");
        guard_sidecar(&out, &[&a.input, c], &[&output]);
        beside.push(out.clone());
        (read_text_or_die(c, "--captions"), out)
    });
    let picture = (faces && !a.flag("no_picture")).then(|| {
        let out = format!("{root}_hidden.png");
        let taken: Vec<&str> = beside
            .iter()
            .map(String::as_str)
            .chain([output.as_str()])
            .collect();
        guard_sidecar(&out, &[&a.input], &taken);
        out
    });

    if !dry {
        crate::runner::refuse_existing_outputs(std::slice::from_ref(&output));
    }
    // the words first: where there are none of them nothing has to be written
    let mut extra: Vec<(String, Value)> = vec![];
    let mut gone = vec![];
    let mut starred = None;
    if speaks {
        let ask = Ask {
            stream,
            otherwise: "cut the sound yourself: ffmpeg-skill audio",
            ..Default::default()
        };
        let heard = heard::words(&a.input, &ask);
        let gap = match editing::breaks::unspaced(&heard.language) {
            true => "",
            false => " ",
        };
        let spoken::Said {
            times: found,
            heard: all,
        } = spoken::said(&heard.words, &wanted, gap);
        gone = spoken::stretches(&found);
        let missing: Vec<&String> = wanted
            .iter()
            .zip(&found)
            .filter(|f| f.1.is_empty())
            .map(|f| f.0)
            .collect();
        if gone.is_empty() && !faces {
            die_hint(
                format!("--words: none of them was heard, by {}", heard.from),
                format!("this was heard, and a name may be spelled another way: {all}"),
            );
        }
        if !missing.is_empty() {
            let missing: Vec<&str> = missing.iter().map(|m| m.as_str()).collect();
            note(format!(
                "not heard, so not hidden in the sound: {}; read what was heard, a name may be spelled another way",
                missing.join(", ")
            ));
        }
        let times: Vec<Value> = gone
            .iter()
            .map(|(a, b)| json!([short(*a), short(*b)]))
            .collect();
        extra.push((
            "words".into(),
            json!({"hidden": times, "not_heard": missing, "over": a.str("over_words"),
                "heard": all, "model": heard.from, "language": heard.language}),
        ));
        if let Some((text, out)) = &written {
            let (text, n) = spoken::starred_file(text, &wanted);
            if n == 0 {
                note(format!(
                    "none of the words stands in {}: nothing was hidden there",
                    captions.as_deref().unwrap_or("")
                ));
            }
            extra.push(("captions".into(), json!({"file": out, "hidden": n})));
            starred = Some((out.clone(), text));
        }
    }

    let stay: Vec<usize> = a.str("except").map_or(vec![], |e| {
        numbers(&e, everybody.iter().map(|p| p.number).max().unwrap_or(0))
    });
    let (stay, go): (Vec<&Person>, Vec<&Person>) =
        everybody.iter().partition(|p| stay.contains(&p.number));
    if faces && go.is_empty() && gone.is_empty() {
        die(match everybody.is_empty() {
            true => "--faces: no face was found in any picture, so there is nothing to hide",
            false => "--except leaves nobody to hide",
        });
    }
    let Hidden { covers, unsure } = hide(&go, long);

    let mut cmd = ffmpeg_base();
    cmd.extend(["-i".into(), a.input.clone()]);
    let covered = !covers.is_empty();
    // a picture of an album is no film, and is not the one that was looked at
    let source = format!("[0:{PROBED_VIDEO}]");
    let mut first = match square.as_str() {
        "" => String::new(),
        s => format!("{s},"),
    };
    if size != shown {
        first += &format!("crop={}:{}:0:0,", size.0, size.1);
    }
    let mut graph = None;
    let mut dir = None;
    if covered {
        // each picture of the mask has all that is covered until the next, so thirty a second do for any video
        let rate = video["fps"].as_f64().filter(|f| *f > 0.0).unwrap_or(30.0);
        let rate = (rate.clamp(10.0, 30.0) * 1000.0).round() / 1000.0;
        let small = cells(size.0, size.1);
        // where the rate changes a picture is moved by up to half of one
        let given = fps.as_ref().map_or(rate, |f| f.value).clamp(0.5, rate);
        let moved = 0.5 / given + 0.001;
        let folder = make_temp_dir("ffmpeg-skill-hidden-");
        let file = path_join(&folder, "mask.gray");
        if !dry {
            let write = || -> std::io::Result<()> {
                let mut out = std::io::BufWriter::new(crate::files::own_file(&file)?);
                for n in 0..((long + 1.0) * rate).ceil() as u64 {
                    let at = (n as f64 / rate - moved, (n + 1) as f64 / rate + moved);
                    out.write_all(&mask(&covers, at, small))?;
                }
                out.flush()
            };
            if let Err(e) = write() {
                crate::files::not_placed(&file, &e);
            }
        }
        cmd.extend(["-f", "rawvideo", "-pix_fmt", "gray", "-video_size"].map(String::from));
        cmd.extend([format!("{}x{}", small.0, small.1), "-framerate".into()]);
        cmd.extend([format!("{rate}"), "-i".into(), file]);
        dir = Some(folder);

        let widest = go.iter().flat_map(|p| &p.seen).map(|s| s.1.w);
        let widest = widest.fold(0.0f32, f32::max) as f64 * size.0 as f64;
        let side = ((widest / SQUARES as f64).round() as i64).max(8);
        let (w, h) = size;
        let over = match mode.as_str() {
            "solid" => "drawbox=t=fill:c=black".to_string(),
            "blur" => {
                let radius = (side * 2).min(w.min(h) / 2 - 1).max(1);
                let chroma = boxblur_chroma_radius((radius / 2).max(1));
                format!("boxblur={radius}:3:{chroma}:3")
            }
            _ => format!(
                "scale={}:{}:flags=area,scale={w}:{h}:flags=neighbor",
                (w / side).max(1),
                (h / side).max(1)
            ),
        };
        graph = Some(format!(
            "{source}{first}split=2[base][whole];[whole]{over}[over];\
             [1:v]scale={w}:{h}:flags=bilinear,format=gray,lut=y='if(gte(val,128),255,0)',tpad=stop=-1:stop_mode=clone[mask];\
             [over][mask]alphamerge=shortest=1[hidden];[base][hidden]overlay=0:0:shortest=1{}[out]",
            overlay_format(&meta)
        ));
    } else if !holds(&output, video["codec"].as_str().unwrap_or("")) {
        graph = Some(format!("{source}{first}null[out]"));
    }
    let encoded = graph.is_some();
    if let Some(graph) = graph {
        let graph = cfr_at_input(&graph, &meta, fps.as_ref(), &source, None);
        cmd.extend([
            "-filter_complex".into(),
            graph,
            "-map".into(),
            "[out]".into(),
        ]);
    } else {
        cmd.extend(["-map".into(), format!("0:{PROBED_VIDEO}")]);
    }
    if streams > 0 {
        cmd.extend(["-map".into(), format!("0:a:{stream}")]);
    }
    if encoded {
        cmd.extend(video_args(&meta, crf, preset));
        cmd.extend(cfr_args(&meta, fps.as_ref()));
    } else {
        cmd.extend(["-c:v", "copy"].map(String::from));
    }
    if !gone.is_empty() {
        let tone = a.str("over_words").as_deref() != Some("silence");
        cmd.extend(["-af".into(), spoken::filters(&gone, tone)]);
    }
    match streams > 0 {
        true => cmd.extend(aac_args()),
        false => cmd.push("-an".into()),
    }
    // what else the file says of itself may be what is hidden here
    cmd.extend(["-map_metadata", "-1", "-map_chapters", "-1", "-sn", "-dn"].map(String::from));
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);
    if let Some(d) = dir {
        remove_temp_dir(&d);
    }
    let result = probe(&output, Role::Output);
    result_video(&output, &result);
    if let Some((out, text)) = starred.filter(|_| !dry) {
        write_sidecar(&out, &text);
    }

    if faces {
        let mut doc = json!({"found": everybody.len(), "mode": mode,
            "hidden": go.iter().map(|p| told(p)).collect::<Vec<_>>(),
            "stay": stay.iter().map(|p| p.number).collect::<Vec<_>>(),
            "unsure": unsure.iter().map(|(a, b)| json!([short(*a), short(*b)])).collect::<Vec<_>>()});
        if let Some(out) = picture.filter(|_| covered && !dry) {
            // doubtful moments first, then the people who are seen longest
            let mut times: Vec<f64> = unsure.iter().map(|(a, b)| (a + b) / 2.0).collect();
            times.truncate(SHOWN / 2);
            let mut long: Vec<&&Person> = go.iter().collect();
            long.sort_by(|a, b| (b.to() - b.from()).total_cmp(&(a.to() - a.from())));
            times.extend(long.iter().map(|p| p.best().0).take(SHOWN - times.len()));
            times.sort_by(f64::total_cmp);
            let tile = |t: &f64| Tile {
                at: *t,
                part: None,
                says: format!("{t:.1} s"),
            };
            let tiles: Vec<Tile> = times.iter().map(tile).collect();
            let wide = if size.0 >= size.1 { 400 } else { 240 };
            let high = (wide * size.1 / size.0.max(1)).max(2);
            match sheet(&output, "", &tiles, (wide, high), &out) {
                true => doc["picture"] = json!(out),
                false => note("the picture of what was hidden could not be written"),
            }
        }
        if !unsure.is_empty() {
            note(format!(
                "a face was lost for a moment and stayed covered where it was, {} times: see \"unsure\"",
                unsure.len()
            ));
        }
        extra.push(("faces".into(), doc));
    }
    info(&format!(
        "wrote {output} ({}, {} faces and {} stretches of sound hidden)",
        fmt_secs(result["duration"].as_f64()),
        go.len(),
        gone.len()
    ));
    emit(&output, extra);
}
