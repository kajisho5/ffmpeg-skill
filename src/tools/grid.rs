//! grid: a port of ffmpeg-skill's grid.py. COLSxROWS clips side by side in one xstack: every cell
//! letterboxed to --cell-width x --cell-height (a non-square-pixel clip squared first) and
//! conformed to --fps, labelled with its file name (cut to fit with an ellipsis), the gap and the
//! letterbox drawn in --background; the grid ends with its shortest clip or, with --pad, holds the
//! shorter ones out to the longest; --audio-from's track is conformed to the grid's length to the
//! sample. A still cell lasts as long as the grid. tests/compare.py runs both on the same inputs.

use crate::analysis::{input_length, is_still_input, square_pixels};
use crate::args::{Opt, Ty, Val, apply_common, choice, common, opt, parse_many, refuse_unread};
use crate::color::{as_limited, drawn_chain_full, draws_chroma, mix_color_chains, validate_color};
use crate::cuetimes::ws;
use crate::decision::{
    Rate, X264_PRESETS, aac_args, cfr_args, conform_output_t, conform_to_length, default_output,
    default_output_ext, fmt_secs, rate_text, truthy, video_args,
};
use crate::emit::{emit, result_video};
use crate::fonts::{Asked, script_font_for_text};
use crate::probe::{Role, probe, size_said};
use crate::py::{escape_drawtext, py_str};
use crate::runner::{
    drawtext_text_opts, ffmpeg_base, ffmpeg_filters, run_ffmpeg, still_input_args,
};
use crate::state::{DieOpts, die, die_with, info, note, record_fallback};
use crate::text::{drawtext_fontfile, font_choice, record_font_choice, width_em};
use serde_json::{Value, json};

const TOOL: &str = "grid";
const LABEL_MARGIN: i128 = 10;
const DEFAULT_FONT: &str = "DejaVu Sans";

pub fn options() -> Vec<Opt> {
    let mut o = vec![
        opt(&["-o", "--output"], "output", Ty::Str, "", Val::None),
        opt(
            &["--cols"],
            "cols",
            Ty::Int,
            "grid columns: the layout is --cols by --rows",
            Val::None,
        ),
        opt(&["--rows"], "rows", Ty::Int, "grid rows", Val::None),
        opt(
            &["--cell-width"],
            "cell_width",
            Ty::Int,
            "each cell's width in px, must be even (default 480)",
            Val::Int(480),
        ),
        opt(
            &["--cell-height"],
            "cell_height",
            Ty::Int,
            "each cell's height in px, must be even (default 270)",
            Val::Int(270),
        ),
        opt(
            &["--fps"],
            "fps",
            Ty::Fps,
            "output frame rate every cell is conformed to (default 30)",
            Val::None,
        ),
        choice(&["--label"], "label", &["auto", "none"], "auto"),
        opt(
            &["--font"],
            "font",
            Ty::Str,
            "",
            Val::Str(DEFAULT_FONT.into()),
        ),
        opt(
            &["--font-size"],
            "font_size",
            Ty::Int,
            "label font size, > 0 (default 16)",
            Val::Int(16),
        ),
        opt(
            &["--font-color"],
            "font_color",
            Ty::Str,
            "",
            Val::Str("white".into()),
        ),
        opt(&["--pad"], "pad", Ty::Flag, "", Val::Bool(false)),
        opt(
            &["--audio", "--audio-from"],
            "audio_from",
            Ty::Int,
            "0-based index into inputs to take audio from (default: no audio)",
            Val::None,
        ),
        opt(
            &["--gap"],
            "gap",
            Ty::Int,
            "gap between cells in px, must be even (default 0, cells touch)",
            Val::Int(0),
        ),
        opt(
            &["--pad-color", "--background"],
            "background",
            Ty::Str,
            "",
            Val::Str("black".into()),
        ),
        choice(&["--preset"], "preset", &X264_PRESETS, "medium"),
    ];
    o.extend(common(18));
    o
}

/// _fit_label(stem, cell_width, font_size): the label as drawn, its head and an ellipsis when it
/// is wider than the cell.
fn fit_label(stem: &str, cell_width: i128, font_size: i128) -> String {
    let room = (cell_width - 2 * LABEL_MARGIN - 8) as f64 / font_size.max(1) as f64;
    if width_em(stem) <= room {
        return stem.to_string();
    }
    let first: String = stem.chars().take(1).collect();
    if room <= 1.0 {
        return first;
    }
    let mut head = stem.to_string();
    while !head.is_empty() && width_em(&format!("{head}\u{2026}")) > room {
        head.pop();
    }
    if head.is_empty() {
        first
    } else {
        format!("{}\u{2026}", head.trim_end_matches(ws))
    }
}

pub fn main() {
    let opts = options();
    let mut a = parse_many(TOOL, &opts, "inputs", &["cols", "rows"]);
    a.vals.insert("crf", Val::Int(18));
    apply_common(TOOL, &opts, &mut a);
    let crf = a.int("crf").unwrap_or(18) as i64;
    let preset = a.str("preset").unwrap();
    let inputs = a.inputs.clone();
    let fps = a.rate("fps").unwrap_or(Rate {
        value: 30.0,
        text: "30".into(),
        exact: None,
    });
    let mut label = a.str("label").unwrap();
    let named = label == "auto";
    let font = |k| (k, named, "with --label auto");
    refuse_unread(
        &a,
        &opts,
        &[font("font"), font("font_size"), font("font_color")],
    );
    let filters = ffmpeg_filters();
    if label == "auto" && !filters.is_empty() && !filters.contains("drawtext") {
        label = "none".into();
        record_fallback(
            "this ffmpeg build has no drawtext filter, so the cells are not labelled (the same as --label none)",
            "grid_no_drawtext",
            vec![],
        );
        note(format!(
            "no cell labels: this ffmpeg build has no drawtext filter ({})",
            crate::os::filter_missing_hint("drawtext")
        ));
    }
    let auto = label == "auto";
    let (cols, rows) = (a.int("cols").unwrap(), a.int("rows").unwrap());
    let n = cols * rows;
    if cols <= 0 || rows <= 0 {
        die(format!(
            "--cols/--rows must be > 0, got cols={cols} rows={rows}"
        ));
    }
    if n == 1 {
        die(
            "--cols 1 --rows 1 is a single cell; a grid needs at least two (ffmpeg-skill fit letterboxes one clip)",
        );
    }
    if inputs.len() as i128 != n {
        die(format!(
            "--cols {cols} --rows {rows} needs exactly {n} inputs, got {}",
            inputs.len()
        ));
    }
    let (cw, ch) = (
        a.int("cell_width").unwrap_or(480),
        a.int("cell_height").unwrap_or(270),
    );
    if cw <= 0 || ch <= 0 {
        die(format!(
            "--cell-width/--cell-height must be > 0, got width={cw} height={ch}"
        ));
    }
    if cw % 2 != 0 || ch % 2 != 0 {
        die(format!(
            "--cell-width/--cell-height must be even (4:2:0 chroma), got width={cw} height={ch}"
        ));
    }
    let gap = a.int("gap").unwrap_or(0);
    if gap % 2 != 0 {
        die(format!("--gap must be even, got {gap}"));
    }
    let background = a.str("background").unwrap();
    validate_color(&background, "--background");
    let font_color = a.str("font_color").unwrap();
    if !font_color.is_empty() {
        validate_color(&font_color, "--font-color");
    }
    let audio_from = a.int("audio_from");
    if let Some(af) = audio_from
        && !(0..n).contains(&af)
    {
        die(format!(
            "--audio-from {af}: must be an input index 0..{}",
            n - 1
        ));
    }
    let n = n as usize;
    let metas: Vec<Value> = inputs.iter().map(|p| probe(p, Role::Input)).collect();
    for (p, m) in inputs.iter().zip(&metas) {
        if !truthy(&m["video"]) {
            die(format!("{p}: input has no video stream"));
        }
    }
    if let Some(af) = audio_from
        && !truthy(&metas[af as usize]["audio"])
    {
        die(format!(
            "--audio-from {af}: {} has no audio stream",
            inputs[af as usize]
        ));
    }
    let stills: Vec<bool> = metas.iter().map(is_still_input).collect();
    if stills.iter().all(|s| *s) {
        die_with(
            "input",
            "every cell is a still picture, so the grid has no length to take from a clip",
            DieOpts {
                hint: Some("give at least one video cell, or make a clip of a still first (ffmpeg-skill insert STILL --duration T)".into()),
                ..Default::default()
            },
        );
    }
    let length = |m: &Value| -> f64 {
        let file = m["file"].as_str().unwrap_or("the input").to_string();
        input_length(m, &file)
    };
    let clip_lengths: Vec<f64> = metas
        .iter()
        .zip(&stills)
        .filter(|(_, s)| !**s)
        .map(|(m, _)| length(m))
        .collect();
    let pad = a.flag("pad");
    let fold = |f: fn(f64, f64) -> f64| {
        clip_lengths[1..]
            .iter()
            .fold(clip_lengths[0], |x, y| f(x, *y))
    };
    let target = if pad {
        fold(|x, y| if y > x { y } else { x })
    } else {
        fold(|x, y| if y < x { y } else { x })
    };
    let durations: Vec<f64> = metas
        .iter()
        .zip(&stills)
        .map(|(m, s)| if *s { target } else { length(m) })
        .collect();
    let longest = durations[1..]
        .iter()
        .fold(durations[0], |x, y| if *y > x { *y } else { x });
    if !pad && longest - target > 0.05 {
        note(format!(
            "the grid stops at its shortest clip ({target:.2} s); {:.2} s of the longest is cut. --pad holds each shorter cell's last frame out to the longest instead",
            longest - target
        ));
    }

    let stems: Vec<String> = inputs
        .iter()
        .map(|p| {
            let base = crate::runner::basename(p);
            let ext = crate::runner::ext_of(&base);
            base[..base.len() - ext.len()].to_string()
        })
        .collect();
    let font = a.str("font").unwrap();
    let font_size = a.int("font_size").unwrap_or(16);
    // each label is drawn with a font that covers its own script
    let explicit = font != DEFAULT_FONT;
    let fonts: Vec<Value> = if auto {
        stems
            .iter()
            .map(|stem| {
                let asked = Asked {
                    font: Some(&font),
                    explicit,
                    ..Default::default()
                };
                let (_, script) = script_font_for_text(stem, &asked);
                font_choice(&font, None, &script)
            })
            .collect()
    } else {
        vec![]
    };
    if let Some(first) = fonts.first() {
        record_font_choice(first);
        let mut files: Vec<&Value> = Vec::new();
        for f in &fonts {
            if !files.contains(&&f["file"]) {
                files.push(&f["file"]);
            }
        }
        if files.len() > 1 {
            let mut named: Vec<String> = fonts
                .iter()
                .map(|f| {
                    py_str(if truthy(&f["family"]) {
                        &f["family"]
                    } else {
                        &f["file"]
                    })
                })
                .collect();
            named.sort();
            named.dedup();
            note(format!(
                "cell labels drawn with more than one font, by script: {}",
                named.join("; ")
            ));
        }
    }
    let labels: Vec<String> = if auto {
        stems.iter().map(|s| fit_label(s, cw, font_size)).collect()
    } else {
        // not drawn: only the count of shortened ones is read, and only with labels
        stems.clone()
    };
    let cut = stems.iter().zip(&labels).filter(|(s, l)| s != l).count();
    if auto && cut > 0 {
        note(format!(
            "{cut} cell label(s) wider than the {cw} px cell at --font-size {font_size} were shortened from the end with an ellipsis"
        ));
    }
    let output = a
        .str("output")
        .filter(|o| !o.is_empty())
        .unwrap_or_else(|| {
            if stills[0] {
                default_output_ext(&inputs[0], "grid", "mp4")
            } else {
                default_output(&inputs[0], "grid")
            }
        });

    let mut cmd = ffmpeg_base();
    for (p, still) in inputs.iter().zip(&stills) {
        if *still {
            cmd.extend(["-loop".into(), "1".into()]);
            cmd.extend(still_input_args(p));
            cmd.extend(["-t".into(), format!("{:.3}", target.max(0.001))]);
        }
        cmd.extend(["-i".into(), p.clone()]);
    }
    let mut colours: Vec<&str> = vec![&background];
    if auto {
        colours.push(&font_color);
    }
    let chroma = draws_chroma(&colours, &Value::Null);
    let convert = mix_color_chains(&metas, chroma);
    let mut parts: Vec<String> = vec![];
    for i in 0..n {
        let mut drawn: Vec<(String, String)> = vec![
            (
                format!("pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:color={background}"),
                format!("pad={cw}:{ch}:(ow-iw)/2:(oh-ih)/2:color=black"),
            ),
            ("setsar=1".into(), "setsar=1".into()),
        ];
        if pad && durations[i] < target {
            let f = format!(
                "tpad=stop_mode=clone:stop_duration={:.3}",
                target - durations[i]
            );
            drawn.push((f.clone(), f));
        } else if !pad {
            let f = format!("trim=duration={target:.3}");
            drawn.push((f.clone(), f));
        }
        if auto {
            let font_opt = match fonts[i]["file"].as_str() {
                Some(f) => drawtext_fontfile(f),
                None => format!("font='{}'", escape_drawtext(&font)),
            };
            drawn.push((
                format!(
                    "drawtext={}:{font_opt}:fontsize={font_size}:fontcolor={font_color}:x=w-tw-{LABEL_MARGIN}:y=h-th-{LABEL_MARGIN}:box=1:boxcolor=black@0.5:boxborderw=4",
                    drawtext_text_opts(&labels[i])
                ),
                "null".into(),
            ));
        }
        let (c, r) = (i as i128 % cols, i as i128 / cols);
        let gap_r = if c < cols - 1 { gap } else { 0 };
        let gap_b = if r < rows - 1 { gap } else { 0 };
        if chroma && (gap_r != 0 || gap_b != 0) {
            drawn.push((
                format!("pad=iw+{gap_r}:ih+{gap_b}:0:0:color={background}"),
                format!("pad=iw+{gap_r}:ih+{gap_b}:0:0:color=black"),
            ));
        }
        let square = square_pixels(&metas[i]["video"]);
        let sq = if square.is_empty() {
            String::new()
        } else {
            format!("{square},")
        };
        let colour_chain: Vec<&str> = drawn.iter().map(|d| d.0.as_str()).collect();
        let neutral_chain: Vec<&str> = drawn.iter().map(|d| d.1.as_str()).collect();
        let chain = format!(
            "fps={},{sq}scale={cw}:{ch}:force_original_aspect_ratio=decrease,{}",
            rate_text(Some(&fps), 30.0),
            drawn_chain_full(
                &colour_chain.join(","),
                &as_limited(&metas[i]),
                &colours,
                &neutral_chain.join(","),
                &Value::Null,
                &format!("c{i}"),
                true,
            )
        );
        parts.push(format!("[{i}:v]{}{chain}[v{i}]", convert[i]));
    }
    let (sw, shh) = (cw + gap, ch + gap);
    let mut layout = vec![];
    for r in 0..rows {
        for c in 0..cols {
            layout.push(format!("{}_{}", c * sw, r * shh));
        }
    }
    parts.push(format!(
        "{}xstack=inputs={n}:layout={}:fill={background}[out]",
        (0..n).map(|i| format!("[v{i}]")).collect::<String>(),
        layout.join("|")
    ));
    let audio_rate = audio_from
        .map(|af| {
            metas[af as usize]["audio"]["sample_rate"]
                .as_i64()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let conformed = audio_rate != 0 && target > 0.0;
    let mut audio_source: Option<String> = None;
    if let Some(af) = audio_from {
        if conformed {
            parts.push(format!(
                "[{af}:a:0]{}[aout]",
                conform_to_length(target, audio_rate)
            ));
            audio_source = Some("[aout]".into());
        } else if pad && durations[af as usize] < target {
            parts.push(format!("[{af}:a:0]apad,atrim=duration={target:.3}[aout]"));
            audio_source = Some("[aout]".into());
        } else {
            audio_source = Some(format!("{af}:a:0"));
        }
    }
    cmd.extend([
        "-filter_complex".into(),
        parts.join(";"),
        "-map".into(),
        "[out]".into(),
    ]);
    if let Some(s) = &audio_source {
        cmd.extend(["-map".into(), s.clone()]);
    }
    if metas.iter().any(|m| truthy(&m["video"]["bt2020_or_hdr"])) {
        info(
            "note: an HDR input is composited into an 8-bit SDR grid (ffmpeg-skill grid is a comparison artefact); use ffmpeg-skill color --to-sdr first for a graded conversion",
        );
    }
    cmd.extend(video_args(&Value::Null, crf, &preset));
    cmd.extend(cfr_args(&Value::Null, Some(&fps)));
    if audio_from.is_some() {
        cmd.extend(aac_args());
    } else {
        cmd.push("-an".into());
    }
    cmd.push("-t".into());
    cmd.push(if conformed {
        conform_output_t(target, audio_rate)
    } else {
        format!("{target:.3}")
    });
    cmd.push(output.clone());
    run_ffmpeg(cmd, true);

    let result = probe(&output, Role::Output);
    let v = result_video(&output, &result);
    info(&format!(
        "wrote {output} ({}, {}, {cols}x{rows} grid, {n} clips, {})",
        fmt_secs(result["duration"].as_f64()),
        size_said(v),
        if pad {
            "padded to longest"
        } else {
            "stopped at shortest"
        }
    ));
    let mut extra: Vec<(String, Value)> = vec![
        ("cols".into(), json!(cols)),
        ("rows".into(), json!(rows)),
        ("clips".into(), json!(n)),
    ];
    extra.push(("picture_from".into(), json!(inputs)));
    if auto {
        extra.push(("font_used".into(), fonts[0].clone()));
    }
    emit(&output, extra);
}
