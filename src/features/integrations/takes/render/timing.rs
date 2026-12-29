//! Renderer-independent timing data. No compositing or model is needed to
//! publish the word clock and the dry dialogue envelope to a local project.
use super::*;
use std::io::{BufReader, Read};

fn envelope(dir: &str, p: &Plan) -> Result<Vec<u16>, String> {
    let mut peaks = Vec::new();
    for shot in &p.shots {
        if !shot.take.meta.audio {
            peaks.extend(std::iter::repeat_n(0, shot.frames as usize));
            continue;
        }
        let file = join(dir, "voice.pcm");
        ff(
            dir,
            &[
                "-xerror",
                "-ss",
                &shot.start.to_string(),
                "-t",
                &shot.duration.to_string(),
                "-i",
                &shot.take.path,
                "-map",
                &format!("0:a:{}", shot.take.track),
                "-vn",
                "-af",
                &shot.audio_filter(),
                "-ac",
                "2",
                "-f",
                "s16le",
                &file,
            ],
        )?;
        let mut reader = BufReader::new(fs::File::open(&file).map_err(|e| e.to_string())?);
        let mut samples = vec![];
        let mut prev = 0;
        for frame in 1..=shot.frames {
            let next = (frame as f64 / p.hz * 48000.).round() as usize;
            samples.resize((next - prev) * 4, 0);
            reader
                .read_exact(&mut samples)
                .map_err(|e| format!("incomplete voice samples at frame {}: {e}", peaks.len()))?;
            peaks.push(
                samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|s| i16::from_le_bytes(*s).unsigned_abs())
                    .max()
                    .ok_or("empty audio window")?,
            );
            prev = next;
        }
        drop(reader);
        fs::remove_file(file).map_err(|e| e.to_string())?;
    }
    Ok(peaks)
}

pub(in crate::features::integrations::takes) fn export(file: &str, with_envelope: bool) -> Answer {
    let edl: Edl = decode(&read(file)?)?;
    let base = os::dirname(&os::abspath(file));
    let takes = load_all(&base, &edl)?;
    let p = plan(&edl, &takes)?;
    // First frame at or after the boundary. The end is exclusive.
    let frame = |s: f64| frame_at(s, p.hz).min(p.frames);
    let words:Vec<_>=p.words.iter().filter(|w|w.kind=="word").enumerate().map(|(i,w)|
        json!({"index":i,"text":w.text,"speaker_id":w.speaker_id,"start":w.start,"end":w.end,"first_frame":frame(w.start),"end_frame":frame(w.end)})).collect();
    work(&base, "timing-", |dir| {
        let mut data = json!({"fps":p.rate,"frames":p.frames,"duration":p.report["duration"],"ranges":p.report["ranges"],"words":words,"overlays":p.report["overlays"],"canvas":edl.canvas});
        if with_envelope {
            data["voice"] =
                json!({"sample_rate":48000,"full_scale":32768,"peak":envelope(dir,&p)?});
        }
        let srt = if p.cues.is_empty() {
            None
        } else {
            write(dir, "words.srt", &captions::srt_text(&p.cues))?;
            Some(join(dir, "words.srt"))
        };
        write(dir, "timing.json", &serde_json::to_string(&data).unwrap())?;
        Ok(
            json!({"timing":join(dir,"timing.json"),"srt":srt,"frames":p.frames,"words":words.len(),"over_budget_s":p.report["over_budget_s"]}),
        )
    })
}
