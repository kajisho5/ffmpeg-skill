//! The picture of what is made, as one graph: every input's used frames, framed, one after the other,
//! and over them what is written or laid on top.

use super::behind;
use super::letters::{self, Over, Said};
use super::out::{self, Kind};
use super::wish::Wish;
use super::work::{Part, Shown, Sight, Work};
use crate::make::graph::{chosen, colours, dimmed, even, framed, scaled, squared, sum};
use crate::make::source::by_clock;

/// What ffmpeg is started with: its inputs, the graph, and the label the picture has at its end.
#[derive(Default)]
pub struct Graph {
    pub inputs: Vec<String>,
    /// How many of them there are.
    pub count: usize,
    pub text: String,
    pub last: String,
    pub did: Vec<String>,
}

impl Graph {
    pub fn input(&mut self, args: &[String]) -> usize {
        self.inputs.extend(args.iter().cloned());
        self.count += 1;
        self.count - 1
    }
    fn say(&mut self, chain: String) {
        if !self.text.is_empty() {
            self.text.push(';');
        }
        self.text.push_str(&chain);
    }
}

fn rate(r: (u32, u32)) -> String {
    if r.1 == 1 {
        r.0.to_string()
    } else {
        format!("{}/{}", r.0, r.1)
    }
}

/// Another brightness, contrast and colour. Black stays black and white stays white: brighter lifts
/// what is between them, and more contrast bends it into an S, so nothing is cut off at the ends.
fn lit(w: &Wish) -> String {
    let mut y = String::from("(clipval-minval)/(maxval-minval)");
    if w.brightness != 0.0 {
        // the middle goes up or down by so much
        let middle = (0.5 + w.brightness).clamp(0.02, 0.98);
        y = format!("pow({y},{:.5})", middle.ln() / 0.5f64.ln());
    }
    let more = w.contrast - 1.0;
    if more > 0.0 && more <= 1.0 {
        y = format!("({y}-{more:.4}*sin(2*PI*{y})/(2*PI))");
    } else if more != 0.0 {
        y = format!("(0.5+{:.4}*({y}-0.5))", w.contrast.max(0.0));
    }
    let middle = "(minval+maxval)/2";
    let colour = format!("{middle}+{:.4}*(val-{middle})", w.saturation.max(0.0));
    format!(",lutyuv=y='minval+(maxval-minval)*{y}':u='{colour}':v='{colour}'")
}

/// One input's part of the picture, as `[vI]`.
fn part(w: &Wish, work: &Work, i: usize, p: &Part, g: &mut Graph) {
    let (src, f) = (&p.src, &work.frame);
    let turn = match w.turn {
        90 => "transpose=1,",
        180 => "hflip,vflip,",
        270 => "transpose=2,",
        _ => "",
    };
    let clock = work.parts.iter().any(|p| by_clock(&p.src.meta));
    let head = if src.still {
        let last = p.pieces[p.pieces.len() - 1].1;
        let long = format!("{:.4}", src.time(last) + 0.5);
        let input = g.input(&[
            "-loop".into(),
            "1".into(),
            "-framerate".into(),
            rate(src.rate),
            "-t".into(),
            long,
            "-i".into(),
            src.path.clone(),
        ]);
        let first = p.pieces[0].0;
        let choose = sum(p
            .pieces
            .iter()
            .map(|(a, b)| format!("between(n,{},{})", a - first, b - 1 - first)));
        format!(
            "[{input}:V:0]{}{turn}fps={}:start_time=0,select='{choose}',setpts=round(N*{}/({}*TB))",
            squared(src),
            rate(src.rate),
            src.rate.1,
            src.rate.0
        )
    } else {
        chosen(src, &p.pieces, clock, turn, &format!("s{i}"), |args| {
            g.input(&args)
        })
    };
    // on a clock that knows the moments in between: on one that ticks once a picture two would share a tick,
    // and the motion would limp. Two millionths early, so that what lies half-way between two pictures of the
    // output always goes to the same side
    let slower = if w.speed == 1.0 {
        String::new()
    } else {
        format!(",settb=AVTB,setpts=PTS/{}-2", w.speed)
    };
    // `pass`: the last picture is kept, however short it is. Also where nothing changes: FFmpeg 7.1 forgets the rate at `setpts`, and `tpad` then holds no picture
    let pace = format!("fps={}:start_time=0:eof_action=pass,", rate(f.rate));
    // the last picture stays for as long as the sound goes on after it
    let shown = ffskill::analysis::own_length(&src.meta["video"]);
    let held = shown
        .map_or(2., |d| (src.clip.seconds - d) / w.speed + 2.)
        .max(2.);
    let head = format!(
        "{head}{slower},{pace}tpad=stop_mode=clone:stop_duration={held:.3},trim=end_frame={},",
        p.frames
    );
    let (fw, fh) = (f.width, f.height);
    let (flags, colours) = colours(src);
    let (shown, bars) = (
        if w.turn % 180 == 90 {
            (src.shown.1, src.shown.0)
        } else {
            src.shown
        },
        format!(
            "scale={fw}:{fh}:force_original_aspect_ratio=decrease:force_divisible_by=2:flags={flags}"
        ),
    );
    let shape = |shown_as: &Shown, i: &str| match shown_as {
        Shown::Window(Some(win)) => framed(shown, win, (fw, fh), src),
        Shown::Window(None) | Shown::All => scaled(fw, fh, src),
        Shown::Bars => format!("{bars}{colours},pad={fw}:{fh}:(ow-iw)/2:(oh-ih)/2:color=black"),
        Shown::Blur => {
            // blurred small and made large again: the same to the eye, and quick
            let (sw, sh) = (even(fw as f64 / 8.0), even(fh as f64 / 8.0));
            format!(
                "split[a{i}][b{i}];[a{i}]scale={sw}:{sh}:force_original_aspect_ratio=increase{colours},crop={sw}:{sh},gblur=sigma=6,scale={fw}:{fh}:flags=bicubic,eq=brightness=-0.08[c{i}];\
                 [b{i}]{bars}{colours}[d{i}];[c{i}][d{i}]overlay=(W-w)/2:(H-h)/2"
            )
        }
    };
    let shape = match &p.views[..] {
        [one] => shape(&one.shown, &i.to_string()),
        // read once, and each stretch of it framed its own way
        several => {
            let n = several.len();
            let name = |k: usize, l: &str| format!("{l}{i}x{k}");
            let from: String = (0..n).map(|k| format!("[{}]", name(k, "h"))).collect();
            let to: String = (0..n).map(|k| format!("[{}]", name(k, "j"))).collect();
            let one = |(k, v): (usize, &Sight)| {
                format!(
                    "[{}]trim=start_frame={}:end_frame={},setpts=PTS-STARTPTS,{},setsar=1,format=yuv420p[{}]",
                    name(k, "h"),
                    v.from,
                    v.to,
                    shape(&v.shown, &format!("{i}x{k}")),
                    name(k, "j")
                )
            };
            let all: Vec<String> = several.iter().enumerate().map(one).collect();
            format!("split={n}{from};{};{to}concat=n={n}:v=1:a=0", all.join(";"))
        }
    };
    let mut tail = dimmed(src);
    if let Some(path) = &w.behind {
        let k = behind::key(p);
        let (input, chain) = behind::backdrop(path, work, p.frames);
        let input = g.input(&input);
        g.say(format!("[{input}:V:0]{chain}[r{i}]"));
        tail += &format!(
            ",{}[w{i}];[r{i}][w{i}]overlay=0:0:eof_action=pass:format=yuv420",
            behind::out(&k)
        );
        let did = behind::told(&k, path);
        if !g.did.contains(&did) {
            g.did.push(did);
        }
    }
    if w.lit() {
        tail.push_str(&lit(w));
    }
    for (on, f) in [
        (w.mirror.0, ",hflip"),
        (w.mirror.1, ",vflip"),
        (w.gray, ",hue=s=0"),
    ] {
        if on {
            tail.push_str(f);
        }
    }
    // what melts into the next has to be counted alike
    let even = if work.overlap > 0 {
        format!(",fps={}:start_time=0", rate(f.rate))
    } else {
        String::new()
    };
    g.say(format!(
        "{head}{shape}{tail},setsar=1,format=yuv420p{even}[v{i}]"
    ));
}

/// The parts one after the other, or each melting into the next.
fn joined(work: &Work, g: &mut Graph) -> String {
    let n = work.parts.len();
    if n == 1 {
        return "v0".into();
    }
    if work.overlap == 0 {
        let all: String = (0..n).map(|i| format!("[v{i}]")).collect();
        g.say(format!("{all}concat=n={n}:v=1:a=0[p]"));
        return "p".into();
    }
    let long = work.frame.seconds(work.overlap);
    let mut last = String::from("v0");
    for i in 1..n {
        let at = work.frame.seconds(work.begins(i));
        g.say(format!(
            "[{last}][v{i}]xfade=transition=fade:duration={long:.6}:offset={at:.6}[m{i}]"
        ));
        last = format!("m{i}");
    }
    last
}

/// The largest a logo may be, and how far from the edges it stands, in pixels: a box about an eighth as high as the
/// frame is, and twice as wide.
pub(super) fn logo_box(w: &Wish, work: &Work) -> (f64, f64, f64) {
    let f = &work.frame;
    let least = f.width.min(f.height) as f64;
    let edge = (least * 0.03).round();
    if let Some(part) = w.logo_size {
        // in a corner it stands off both sides
        let off = if w.logo_at == "center" {
            0.0
        } else {
            2.0 * edge
        };
        let wide = (f.width as f64 * part).min(f.width as f64 - off);
        let most = f.height as f64 - 2.0 * edge;
        // its own height, so that what stands beside it knows how much room is taken
        let its = w
            .logo
            .as_deref()
            .map(|p| ffskill::probe::probe(p, ffskill::probe::Role::Input));
        let side = |k: &str| its.as_ref().and_then(|v| v["video"][k].as_f64());
        let tall = match side("width").zip(side("height")) {
            Some((x, y)) if x > 0.0 => (wide * y / x).min(most).max(2.0),
            _ => most,
        };
        return (even(wide), (tall / 2.0).ceil() * 2.0, edge);
    }
    let short = least * if w.logo_at == "center" { 2.8 } else { 1.0 };
    (even(short * 0.26), even(short * 0.12), edge)
}

fn logo(w: &Wish, work: &Work, path: &str, g: &mut Graph) -> Over {
    let input = g.input(&["-i".into(), path.into()]);
    let (wide, tall, edge) = logo_box(w, work);
    let (x, y) = match w.logo_at.as_str() {
        "top-left" => (format!("{edge}"), format!("{edge}")),
        "bottom-left" => (format!("{edge}"), format!("H-h-{edge}")),
        "bottom-right" => (format!("W-w-{edge}"), format!("H-h-{edge}")),
        "center" => ("(W-w)/2".into(), "(H-h)/2".into()),
        _ => (format!("W-w-{edge}"), format!("{edge}")),
    };
    g.did
        .push(format!("{path} at the {}", w.logo_at.replace('-', " ")));
    Over {
        input,
        before: format!("scale={wide}:{tall}:force_original_aspect_ratio=decrease:flags=lanczos,"),
        at: format!("{x}:{y}"),
        stays: true,
    }
}

pub fn graph(w: &Wish, work: &Work, dir: &str, said: Option<&mut Said>) -> Graph {
    let mut g = Graph::default();
    for (i, p) in work.parts.iter().enumerate() {
        part(w, work, i, p, &mut g);
    }
    g.last = joined(work, &mut g);
    let mut over = letters::over(w, work, dir, said, &mut g);
    if let Some(path) = &w.logo {
        over.push(logo(w, work, path, &mut g));
    }
    for (n, o) in over.iter().enumerate() {
        g.say(format!(
            "[{}:v:0]{}scale=out_color_matrix=bt709:out_range=tv,format=yuva420p[o{n}]",
            o.input, o.before
        ));
        let (last, at) = (g.last.clone(), &o.at);
        let end = if o.stays { "repeat" } else { "pass" };
        g.say(format!(
            "[{last}][o{n}]overlay={at}:eof_action={end}:format=yuv420[q{n}]"
        ));
        g.last = format!("q{n}");
    }
    // Copied audio must run to EOF. Bound overlay repeats in the video
    // graph itself, without applying a frame limit to the whole muxer.
    if work.keep_sound && !over.is_empty() {
        g.say(format!(
            "[{}]trim=end_frame={}[capped]",
            g.last, work.frame.frames
        ));
        g.last = "capped".into();
    }
    let (rise, fall) = w.fade;
    let mut end = vec![];
    if rise > 0.0 {
        end.push(format!("fade=t=in:st=0:d={rise}"));
    }
    if fall > 0.0 {
        end.push(format!(
            "fade=t=out:st={:.4}:d={fall}",
            (work.seconds() - fall).max(0.0)
        ));
    }
    // a picture that is no video has colours of its own: said here, or FFmpeg guesses them
    let from = "scale=in_color_matrix=bt709:in_range=tv";
    let exact = "flags=accurate_rnd+full_chroma_int+full_chroma_inp";
    match work.kind {
        Kind::Still if matches!(out::ext(&work.output).as_str(), "jpg" | "jpeg") => end.push(
            format!("{from}:out_color_matrix=bt601:out_range=pc:{exact},format=yuvj420p"),
        ),
        Kind::Still | Kind::Gif => end.push(format!("{from}:{exact},format=rgb24")),
        _ => {}
    }
    if work.kind == Kind::Gif {
        end.push("split[g][h];[g]palettegen=stats_mode=diff[i];[h][i]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle".into());
    }
    if !end.is_empty() {
        let last = g.last.clone();
        g.say(format!("[{last}]{}[z]", end.join(",")));
        g.last = "z".into();
    }
    if rise > 0.0 || fall > 0.0 {
        g.did.push(match (rise > 0.0, fall > 0.0) {
            (true, true) => "faded in and out".into(),
            (true, _) => "faded in".to_string(),
            _ => "faded out".into(),
        });
    }
    g
}
