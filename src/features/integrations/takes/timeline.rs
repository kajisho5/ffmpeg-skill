//! One frame per column. The ruler, waveform, speaker and words share
//! the same window. Text is never interpolated into the filter graph.
use super::*;
fn label(track: &mut String, x: i32, y: i32, text: &str) {
    let x = x.min(1438 - 16 * text.chars().count().min(48) as i32);
    let safe = text.replace(['{', '}', '\\', '\r', '\n'], " ");
    track.push_str(&format!(
        "Dialogue: 0,0:00:00.00,0:00:10.00,Label,,0,0,0,,{{\\pos({x},{y})}}{safe}\n"
    ));
}
#[allow(clippy::too_many_arguments)]
pub(super) fn picture(
    dir: &str,
    path: &str,
    m: &Meta,
    start: f64,
    end: f64,
    words: &[Word],
    cut: Option<f64>,
    name: &str,
    count: usize,
) -> Result<String, String> {
    let span = end - start;
    if start < 0. || span < 0.04 || end > m.duration + 0.001 || span > 120. {
        return Err("timeline needs a 0.04–120 second window inside the video".into());
    }
    let x = |t: f64| ((t - start) / span * 1440.).round().clamp(0., 1439.) as i32;
    let mut track=String::from("[Script Info]
ScriptType: v4.00+
PlayResX: 1440
PlayResY: 360
WrapStyle: 2
[V4+ Styles]
Format: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding
Style: Label,Arial,19,&H00FFFFFF,&H00FFFFFF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,1,0,7,0,0,0,1
[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
    let column = (1440 / count) & !1;
    for i in 0..count {
        label(
            &mut track,
            (i * 1440 / count) as i32 + 6,
            106,
            &format!("{:.3}s", start + span * i as f64 / count as f64),
        )
    }
    let mut prev = start;
    let mut previous_speaker = None;
    let mut lane = [0; 3];
    for w in words.iter().filter(|w| w.start < end && w.end > start) {
        let left = x(w.start);
        if w.start - prev >= 0.3 {
            label(
                &mut track,
                x(prev),
                226,
                &format!("+{:.2}s", w.start - prev),
            )
        }
        if let Some(s) = &w.speaker_id
            && previous_speaker != Some(s)
        {
            previous_speaker = Some(s);
            label(
                &mut track,
                left,
                132,
                &format!("S{}", s.trim_start_matches("speaker_")),
            )
        }
        let row = lane.iter().position(|p| *p <= left).unwrap_or(2);
        let text = w.text.chars().take(28).collect::<String>();
        label(&mut track, left, 253 + row as i32 * 32, &text);
        lane[row] = left + text.chars().count() as i32 * 15 + 10;
        prev = prev.max(w.end);
    }
    let (w, h) = m.fit(column as u32, 104);
    // Use the same microsecond clock as the seek. Rounding 8/3 up to
    // 2.666666667 selects the preceding frame at the 1.5 s cut.
    let micros = (span * 1_000_000.).round() as u64;
    let mut graph = format!(
        "[0:V:0]fps={}/{micros}:round=up:start_time=0,scale={w}:{h},setsar=1,pad={column}:104:(ow-iw)/2:(oh-ih)/2,setsar=1,tile={count}x1,scale=1440:104,pad=1440:360:0:0:color=0x141A22,format=rgb24,setpts=PTS-STARTPTS[strip];",
        count * 1_000_000
    );
    if m.audio {
        // showwavespic takes an integer number of samples per pixel. A
        // fractional tail silently crops the right edge and misplaces cuts.
        let channel = m.wave_track;
        let samples = (span * 16000. / 1440.).ceil() as usize * 1440;
        let sample_rate = (samples as f64 / span).round() as u32;
        graph.push_str(&format!("[0:a:{channel}]aresample={sample_rate}:async=1:first_pts=0,apad,atrim=end_sample={samples},showwavespic=s=1440x66:colors=0x6EDEC4:split_channels=0[wave];[strip][wave]overlay=0:156"));
    } else {
        label(&mut track, 6, 174, "No audio");
        graph.push_str("[strip]null");
    }
    if let Some(t) = cut {
        graph.push_str(&format!(
            ",drawbox=x={}:y=0:w=3:h=ih:color=0xFFC432:t=fill",
            x(t)
        ));
        label(&mut track, x(t) + 5, 226, &format!("CUT {t:.3}s"));
    }
    for gap in gaps(words, start, end) {
        let left = x(gap[0]);
        let width = x(gap[1]) - left;
        if width > 1 {
            graph.push_str(&format!(
                ",drawbox=x={left}:y=156:w={width}:h=66:color=0xFFCC66@0.16:t=fill"
            ))
        }
    }
    let labels = format!("{name}.ass");
    write(dir, &labels, &track)?;
    graph.push_str(&format!(",ass={labels}[view]"));
    let output = format!("{name}.png");
    ff(
        dir,
        &[
            "-ss",
            &start.to_string(),
            "-t",
            &span.to_string(),
            "-i",
            path,
            "-filter_complex",
            &graph,
            "-map",
            "[view]",
            "-frames:v",
            "1",
            "-threads",
            "1",
            &output,
        ],
    )?;
    fs::remove_file(join(dir, &labels)).map_err(|e| e.to_string())?;
    let result = join(dir, &output);
    regular(&result)?;
    Ok(result)
}

/// Gaps in the transcript are review candidates. A gap can still contain sound.
pub(super) fn gaps(words: &[Word], start: f64, end: f64) -> Vec<[f64; 2]> {
    if words.is_empty() {
        return vec![];
    }
    // Decimal timestamps such as 0.6 - 0.2 can fall just below 400 ms.
    const GAP: f64 = 0.4 - 1e-9;
    let mut gaps = vec![];
    let mut last = start;
    for w in words.iter().filter(|w| w.start < end && w.end > start) {
        if w.start - last >= GAP {
            gaps.push([last, w.start])
        }
        last = last.max(w.end);
    }
    if end - last >= GAP {
        gaps.push([last, end])
    }
    gaps
}
