//! Drawn colours (ffmpeg-skill's color.py and the drawing half of decision.py, the parts pad,
//! straighten and background use): a `--color` token checked before it reaches a filter graph,
//! whether a colour has chroma (a grey is the same YUV under every matrix), and the chain that
//! makes a drawn colour land in the BT.709 the output is tagged with (drawn_chain: on FFmpeg
//! before 7.1 the drawing runs on an RGB copy, rgb_island; from 7.1 an untagged picture is
//! labelled BT.709 first).

use crate::decision::{is_rgb, rgb_to_bt709_filter, truthy};
use crate::py::repr;
use crate::runner::ffmpeg_version;
use crate::state::{die, st};
use editing::colours;
use editing::near::close_match;
use serde_json::Value;

fn video(meta: &Value) -> &Value {
    &meta["video"]
}

/// keeps_source_tags(): an editing master (--codec prores, a line with an alpha plane) keeps the
/// source's tags.
pub fn keeps_source_tags() -> bool {
    let s = st();
    s.codec.as_deref() == Some("prores") || s.alpha_line.is_some()
}

const GREY_NAMES: [&str; 13] = [
    "black",
    "white",
    "gray",
    "grey",
    "silver",
    "darkgray",
    "darkgrey",
    "dimgray",
    "dimgrey",
    "gainsboro",
    "lightgray",
    "lightgrey",
    "whitesmoke",
];

fn yuv8(rgb: (i64, i64, i64), kr: f64, kb: f64) -> (i64, i64, i64) {
    let (r, g, b) = (
        rgb.0 as f64 / 255.0,
        rgb.1 as f64 / 255.0,
        rgb.2 as f64 / 255.0,
    );
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    (
        (16.0 + 219.0 * y + 0.5) as i64,
        (128.0 + 224.0 * (b - y) / (2.0 * (1.0 - kb)) + 0.5) as i64,
        (128.0 + 224.0 * (r - y) / (2.0 * (1.0 - kr)) + 0.5) as i64,
    )
}

fn is_hex(s: &str, lens: &[usize]) -> bool {
    lens.contains(&s.len()) && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// is_neutral_color(): a grey, or a colour whose 8-bit YUV is the same under BT.601 and BT.709.
pub fn is_neutral_color(value: &str) -> bool {
    let v = value.trim().split('@').next().unwrap_or("").to_lowercase();
    if GREY_NAMES.contains(&v.as_str()) {
        return true;
    }
    let v = v
        .strip_prefix('#')
        .or_else(|| v.strip_prefix("0x"))
        .unwrap_or(&v);
    if is_hex(v, &[6, 8]) {
        let c = |i: usize| i64::from_str_radix(&v[i..i + 2], 16).unwrap();
        let rgb = (c(0), c(2), c(4));
        return yuv8(rgb, 0.299, 0.114) == yuv8(rgb, 0.2126, 0.0722);
    }
    false
}

/// The `@alpha` suffix _COLOR_TOKEN_RE takes: 0, 0.d+, 1, 1.0+, .d+ (ASCII digits).
fn alpha_ok(a: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit());
    let zeros = |s: &str| !s.is_empty() && s.chars().all(|c| c == '0');
    if a == "0" || a == "1" {
        return true;
    }
    if let Some(r) = a.strip_prefix("0.") {
        return digits(r);
    }
    if let Some(r) = a.strip_prefix("1.") {
        return zeros(r);
    }
    if let Some(r) = a.strip_prefix('.') {
        return digits(r);
    }
    false
}

/// The colour somebody meant by a name there is none of.
pub fn near_colour(word: &str) -> Option<String> {
    let names: Vec<&str> = colours::names().collect();
    close_match(&word.to_lowercase(), &names)
}

/// validate_color(value, flag): a plain colour token, or die.
pub fn validate_color(value: &str, flag: &str) {
    let bad = || -> ! {
        die(format!(
            "{flag} must be a plain colour (a name, or six or eight hex digits RRGGBB[AA], bare or after 0x or #, optionally @alpha), got '{value}'"
        ))
    };
    let (word, alpha) = match value.split_once('@') {
        Some((w, a)) => (w, Some(a)),
        None => (value, None),
    };
    if let Some(a) = alpha
        && !alpha_ok(a)
    {
        bad();
    }
    let hex_body = word
        .strip_prefix("0x")
        .or_else(|| word.strip_prefix("0X"))
        .or_else(|| word.strip_prefix('#'))
        .unwrap_or(word);
    let is_word = word.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
        && word.chars().all(|c| c.is_ascii_alphanumeric());
    if !(is_hex(hex_body, &[6, 8]) || is_word) {
        bad();
    }
    let first_alpha = word.chars().next().is_some_and(|c| c.is_alphabetic());
    let known = colours::known(word) || ["random", "bikeshed"].contains(&&*word.to_lowercase());
    if first_alpha && !known && !is_hex(word, &[6, 8]) {
        die(format!(
            "{flag} {}: {} is not a colour name ffmpeg knows (`ffmpeg -colors` lists them) nor six or eight hex digits; use a name such as {}, or 0xRRGGBB",
            repr(value),
            repr(word),
            near_colour(word).unwrap_or_else(|| "white".into())
        ));
    }
}

/// bt709_label_filter(): an untagged SDR YUV picture's BT.709 label (tags only), or None.
pub fn bt709_label_filter(meta: &Value) -> Option<String> {
    let v = video(meta);
    let cs = v["color_space"].as_str().filter(|s| !s.is_empty());
    if !truthy(&v["pix_fmt"])
        || truthy(&v["bt2020_or_hdr"])
        || is_rgb(meta)
        || !matches!(cs.unwrap_or("unknown"), "unknown" | "unspecified")
    {
        return None;
    }
    Some(format!(
        "setparams=colorspace=bt709{}",
        if v["color_range"] == "pc" {
            ""
        } else {
            ":range=tv"
        }
    ))
}

/// is_full_range(): a `yuvj` format, or YUV tagged `pc`.
pub fn is_full_range(meta: &Value) -> bool {
    let v = video(meta);
    if is_rgb(meta) || !truthy(&v["pix_fmt"]) {
        return false;
    }
    v["pix_fmt"].as_str().unwrap_or("").starts_with("yuvj") || v["color_range"] == "pc"
}

/// limited_range_filter(): full-range SDR YUV to limited range, or None.
pub fn limited_range_filter(meta: &Value) -> Option<String> {
    let v = video(meta);
    if truthy(&v["bt2020_or_hdr"]) || !is_full_range(meta) {
        return None;
    }
    let pf = v["pix_fmt"].as_str().unwrap_or("");
    Some(format!(
        "scale=out_range=tv{}",
        match pf.strip_prefix("yuvj") {
            Some(rest) => format!(",format=yuv{rest}"),
            None => String::new(),
        }
    ))
}

/// as_limited(meta): the probe as it reads after limited_range_filter().
pub fn as_limited(meta: &Value) -> Value {
    if limited_range_filter(meta).is_none() {
        return meta.clone();
    }
    let mut m = meta.clone();
    let pf = m["video"]["pix_fmt"].as_str().unwrap_or("").to_string();
    let new = match pf.strip_prefix("yuvj") {
        Some(rest) => format!("yuv{rest}"),
        None => pf,
    };
    m["video"]["pix_fmt"] = Value::String(new);
    m["video"]["color_range"] = Value::String("tv".into());
    m
}

fn drawn_stream_format(meta: &Value) -> (String, bool) {
    if is_rgb(meta) {
        return ("yuv444p".into(), false);
    }
    let mut pf = video(meta)["pix_fmt"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("yuv420p")
        .to_string();
    let full = is_full_range(meta);
    if ![
        "yuv420p", "yuv422p", "yuv444p", "yuvj420p", "yuvj422p", "yuvj444p",
    ]
    .contains(&pf.as_str())
    {
        pf = "yuv420p".into();
    }
    (pf, full)
}

/// rgb_island(): `colour_chain` run on an RGB copy, merged back only where it drew.
pub fn rgb_island(
    colour_chain: &str,
    neutral_chain: &str,
    pix_fmt: &str,
    full: bool,
    tag: &str,
) -> String {
    let rng = if full { "pc" } else { "tv" };
    let to_rgb = format!("scale=in_color_matrix=bt709:in_range={rng},format=rgb24");
    let to_yuv = format!("scale=out_color_matrix=bt709:out_range={rng},format={pix_fmt}");
    let keep = "'255*gt(val,0)'";
    let t = format!("_{tag}");
    format!(
        "split=3[{t}p][{t}c][{t}n];[{t}p]format={pix_fmt},{neutral_chain}[{t}p1];\
         [{t}c]{to_rgb},{colour_chain},{to_yuv},split[{t}c1][{t}c2];\
         [{t}n]{to_rgb},{neutral_chain},{to_yuv}[{t}n1];\
         [{t}c1][{t}n1]blend=all_mode=difference,lut=c0={keep}:c1={keep}:c2={keep}[{t}m];\
         [{t}p1][{t}c2][{t}m]maskedmerge"
    )
}

/// label_chain(meta, line_meta)
pub fn label_chain(meta: &Value, line: &Value) -> String {
    if keeps_source_tags() || truthy(&video(line)["bt2020_or_hdr"]) {
        return String::new();
    }
    bt709_label_filter(meta)
        .map(|f| f + ",")
        .unwrap_or_default()
}

/// range_chain(meta, line_meta)
pub fn range_chain(meta: &Value, line: &Value) -> String {
    if keeps_source_tags() || truthy(&video(line)["bt2020_or_hdr"]) {
        return String::new();
    }
    limited_range_filter(meta)
        .map(|f| f + ",")
        .unwrap_or_default()
}

/// draws_chroma(colours, line_meta)
pub fn draws_chroma(colours: &[&str], line: &Value) -> bool {
    !colours.iter().all(|c| is_neutral_color(c))
        && !keeps_source_tags()
        && !truthy(&video(line)["bt2020_or_hdr"])
}

/// drawn_chain(colour_chain, meta, colours, neutral_chain) with line_meta = meta, tag "d".
pub fn drawn_chain(
    colour_chain: &str,
    meta: &Value,
    colours: &[&str],
    neutral_chain: &str,
) -> String {
    drawn_chain_full(colour_chain, meta, colours, neutral_chain, meta, "d", false)
}

/// drawn_chain(colour_chain, meta, colours, neutral_chain, line_meta, tag, labelled).
pub fn drawn_chain_full(
    colour_chain: &str,
    meta: &Value,
    colours: &[&str],
    neutral_chain: &str,
    line: &Value,
    tag: &str,
    labelled: bool,
) -> String {
    let mut pre = String::new();
    if ffmpeg_version() < (7, 1)
        && !video(meta)["pix_fmt"]
            .as_str()
            .unwrap_or("")
            .starts_with("yuvj")
    {
        pre = range_chain(meta, line);
    }
    if !draws_chroma(colours, line) {
        return pre + colour_chain;
    }
    if ffmpeg_version() >= (7, 1) {
        let label = if labelled {
            String::new()
        } else {
            label_chain(meta, line)
        };
        return label + colour_chain;
    }
    let (pix_fmt, full) = drawn_stream_format(&if pre.is_empty() {
        meta.clone()
    } else {
        as_limited(meta)
    });
    pre + &rgb_island(colour_chain, neutral_chain, &pix_fmt, full, tag)
}

/// mix_color_chains(metas, None, draws_colour): each mixed input's matrix and range chain.
pub fn mix_color_chains(metas: &[Value], draws_colour: bool) -> Vec<String> {
    let mut matrices: Vec<String> = metas.iter().map(crate::decision::matrix_chain).collect();
    if draws_colour
        || matrices.iter().any(|m| !m.is_empty())
        || metas.iter().any(|m| video(m)["color_space"] == "bt709")
    {
        matrices = matrices
            .into_iter()
            .zip(metas)
            .map(|(c, m)| {
                if c.is_empty() {
                    label_chain(m, &Value::Null)
                } else {
                    c
                }
            })
            .collect();
    }
    matrices
        .into_iter()
        .zip(metas)
        .map(|(c, m)| c + &range_chain(m, &Value::Null))
        .collect()
}

/// rgb_chain_to_bt709(line_meta, pix_fmt)
pub fn rgb_chain_to_bt709(line: &Value, pix_fmt: &str) -> String {
    let v = video(line);
    let v_truthy = truthy(v);
    if st().alpha_line.is_some() {
        // such a line keeps the source's tags: on a picture that is BT.709 a drawn layer is made so too
        let is_709 = v["color_space"] == "bt709" || crate::alpha::rgb_to_bt709_line(line, None);
        return match is_709 && !truthy(&v["bt2020_or_hdr"]) {
            true => format!(",{}", rgb_to_bt709_filter("yuva444p")),
            false => String::new(),
        };
    }
    if st().codec.as_deref() == Some("prores")
        && v_truthy
        && !truthy(&v["bt2020_or_hdr"])
        && !is_rgb(line)
    {
        let r = if v["color_range"] == "pc" { "pc" } else { "tv" };
        let m = crate::decision::sws_out_matrix(v["color_space"].as_str().unwrap_or(""))
            .unwrap_or("bt709");
        return format!(",scale=out_color_matrix={m}:out_range={r},format={pix_fmt}");
    }
    if keeps_source_tags() || truthy(&v["bt2020_or_hdr"]) {
        return String::new();
    }
    format!(",{}", rgb_to_bt709_filter(pix_fmt))
}

/// is_bt2020_sdr(v): BT.2020 primaries on a non-HDR transfer and no Dolby Vision.
pub fn is_bt2020_sdr(v: &Value) -> bool {
    let trc = v["color_transfer"].as_str().unwrap_or("");
    truthy(&v["bt2020_or_hdr"])
        && !truthy(&v["hdr"])
        && !truthy(&v["dolby_vision"])
        && trc != "smpte2084"
        && trc != "arib-std-b67"
}

fn tag<'a>(v: &'a Value, key: &str, default: &'a str) -> &'a str {
    v[key].as_str().filter(|s| !s.is_empty()).unwrap_or(default)
}

/// carried_tag(): one colour tag of a source, `flag` being the option it is written with. None for what
/// says nothing, and for `gbr`: that the samples are RGB is the pixel format's to say. `as_option`: the
/// options spell two of the transfers in their own way, a filter's `setparams` does not.
pub fn carried_tag(flag: &str, name: Option<&str>, as_option: bool) -> Option<String> {
    let value = match name.unwrap_or("") {
        "" | "unknown" | "unspecified" | "reserved" => return None,
        "gbr" | "rgb" if flag == "-colorspace" => return None,
        "bt470m" if as_option && flag == "-color_trc" => "gamma22",
        "bt470bg" if as_option && flag == "-color_trc" => "gamma28",
        other => other,
    };
    Some(value.to_string())
}

/// carried_tag_args(): a source's colour tags as output options.
pub fn carried_tags(tags: &[(&str, Option<&str>)]) -> Vec<String> {
    let kept = tags
        .iter()
        .filter_map(|(flag, name)| Some([flag.to_string(), carried_tag(flag, *name, true)?]));
    kept.flatten().collect()
}

/// hdr_to_sdr_chain(meta, tonemap, peak=1000, desat=0): PQ / HLG to BT.709 SDR.
pub fn hdr_to_sdr_chain(v: &Value, tonemap: &str, peak: f64, desat: f64) -> String {
    let trc = tag(v, "color_transfer", "smpte2084");
    let prim = tag(v, "color_primaries", "bt2020");
    let space = tag(v, "color_space", "bt2020nc");
    let source_peak = if trc == "arib-std-b67" { 1000.0 } else { peak };
    let missing = !(truthy(&v["color_transfer"])
        && truthy(&v["color_primaries"])
        && truthy(&v["color_space"]));
    let mut chain: Vec<String> = vec![];
    if missing {
        chain.push(format!(
            "setparams=color_primaries={prim}:color_trc={trc}:colorspace={space}"
        ));
    }
    chain.push(format!(
        "zscale=tin={trc}:pin={prim}:min={space}:rin={}:t=linear:npl=100",
        tag(v, "color_range", "tv")
    ));
    chain.push("format=gbrpf32le".into());
    chain.push("zscale=p=bt709".into());
    chain.push(format!(
        "tonemap=tonemap={tonemap}:desat={}:peak={}",
        crate::py::g(desat),
        crate::py::g(source_peak / 100.0)
    ));
    chain.push("zscale=t=bt709:m=bt709:r=tv".into());
    chain.push("format=yuv420p".into());
    chain.join(",")
}

/// bt2020_sdr_to_bt709_chain(meta): the gamut conversion only.
pub fn bt2020_sdr_to_bt709_chain(v: &Value) -> String {
    let space = tag(v, "color_space", "bt2020nc");
    // zscale finds no way from a picture that does not say its primaries, whatever `pin` says.
    let said = if truthy(&v["color_primaries"]) && truthy(&v["color_space"]) {
        String::new()
    } else {
        format!("setparams=color_primaries=bt2020:colorspace={space},")
    };
    let chain = [
        format!(
            "zscale=tin={}:pin=bt2020:min={}:rin={}:t=linear",
            tag(v, "color_transfer", "bt709"),
            space,
            tag(v, "color_range", "tv")
        ),
        "format=gbrpf32le".into(),
        "zscale=p=bt709".into(),
        "zscale=t=bt709:m=bt709:r=tv".into(),
        "format=yuv420p".into(),
    ]
    .join(",");
    said + &chain
}

/// mix_color_chains(metas, line_meta, draws_colour): each mixed input's matrix and range chain on
/// the line video_args(line_meta, convert_matrix=False) encodes.
pub fn mix_color_chains_line(metas: &[Value], line: &Value, draws_colour: bool) -> Vec<String> {
    let mut matrices: Vec<String> = metas
        .iter()
        .map(|m| crate::decision::matrix_chain_line(m, line))
        .collect();
    if draws_colour
        || matrices.iter().any(|m| !m.is_empty())
        || metas.iter().any(|m| video(m)["color_space"] == "bt709")
    {
        matrices = matrices
            .into_iter()
            .zip(metas)
            .map(|(c, m)| {
                if c.is_empty() {
                    label_chain(m, line)
                } else {
                    c
                }
            })
            .collect();
    }
    matrices
        .into_iter()
        .zip(metas)
        .map(|(c, m)| c + &range_chain(m, line))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn neutral() {
        assert!(is_neutral_color("black"));
        assert!(is_neutral_color("0x101010"));
        assert!(!is_neutral_color("red"));
        assert!(!is_neutral_color("0xff0000"));
        assert!(is_neutral_color("#FFFFFF@0.5"));
    }
}
