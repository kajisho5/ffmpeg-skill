//! A text that is known, laid over the sound it is said or sung in. The model is not asked what it hears: it
//! is given the words, and where it looks for each of them is where it is.

use super::*;

/// One letter of the text, or a word's where the letters of a language are not sung one by one.
#[derive(Clone, Debug)]
pub struct Sung {
    pub text: char,
    pub start: f64,
    pub end: f64,
    /// How sure the model is that this comes here.
    pub sure: f32,
}

/// Quieter than the loud parts by this much is nobody singing.
const QUIET: f32 = 0.03;

/// Whether somebody sings in each 20 ms of a voice that stands alone.
fn sings(pcm: &[f32], columns: usize) -> Vec<bool> {
    let wide = 2 * HOP;
    let loud: Vec<f32> = (0..columns)
        .map(|c| {
            let part = &pcm[(c * wide).min(pcm.len())..((c + 1) * wide).min(pcm.len())];
            (part.iter().map(|x| x * x).sum::<f32>() / part.len().max(1) as f32).sqrt()
        })
        .collect();
    let mut by = loud.clone();
    by.sort_by(f32::total_cmp);
    let top = by.get(by.len() * 9 / 10).copied().unwrap_or(0.0);
    loud.iter().map(|l| *l > top * QUIET).collect()
}

impl Listener {
    /// Where each letter of `text` is in `pcm` (16 kHz, one channel, no longer than [`LONGEST`]), which holds
    /// all of the text and nothing else. None when the text is too long for the model.
    pub fn follow(
        &self,
        pcm: &[f32],
        language: &str,
        text: &str,
        on: &RunOptions,
    ) -> Result<Option<Vec<Sung>>, String> {
        let code = self.languages.iter().find(|(k, _)| k == language);
        let code = code.ok_or_else(|| format!("this model does not know {language:?}"))?.1;
        let ids: Vec<i32> = match breaks::unspaced(language) {
            // each letter on its own, so each has a place of its own
            true => text
                .chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(|c| in_pieces(c.encode_utf8(&mut [0; 4]), &self.pieces))
                .collect(),
            false => text
                .split_whitespace()
                .flat_map(|w| in_pieces(&format!(" {w}"), &self.pieces))
                .collect(),
        };
        if ids.is_empty() || ids.len() > 2 * MOST_TOKENS - 8 {
            return Ok(None);
        }
        let seconds = pcm.len() as f64 / RATE;
        let sound = self.encode(log_mel(pcm, self.bands), seconds, on)?;
        let columns = (pcm.len() / HOP / 2).clamp(1, COLUMNS / 2);
        let mut layers: Vec<usize> = self.align.iter().map(|a| a.0).collect();
        layers.sort_unstable();
        layers.dedup();
        let id = |n: &str| self.decoder.node_id(n).map_err(|e| format!("{n}: {e}"));
        let mut wanted = vec![id("logits")?];
        for l in &layers {
            wanted.push(id(&format!("cross_attentions.{l}"))?);
        }
        let mut say = vec![self.start, code, self.transcribe, self.no_times];
        // the row that says what comes after the last of these is the first letter's
        let first = say.len() - 1;
        say.extend(&ids);
        let mut out = self.turn(&say, &sound, None, &wanted, on)?.into_iter();
        let told: NdTensor<f32, 3> = (out.next().ok_or("no logits")?)
            .try_into()
            .map_err(|e| format!("logits: {e}"))?;
        let [_, _, width] = told.shape();
        let told = told.to_vec();
        let sure = ids.iter().enumerate().map(|(i, t)| {
            let row = &told[(first + i) * width..][..width];
            chance(row, *t as usize)
        });
        let sure: Vec<f32> = sure.collect();
        let mut seen: Vec<NdTensor<f32, 4>> = vec![];
        for v in out {
            seen.push(v.try_into().map_err(|e| format!("attention: {e}"))?);
        }
        let rows = ids.len() + 1;
        let follow: Vec<Vec<f32>> = self
            .align
            .iter()
            .map(|(layer, head)| {
                let t = &seen[layers.iter().position(|l| l == layer).unwrap_or(0)];
                (0..rows)
                    .flat_map(|r| (0..columns).map(move |c| (r, c)))
                    .map(|(r, c)| t[[0, *head, first + r, c]])
                    .collect()
            })
            .collect();
        let spans = place(&self.together(&follow, rows, columns), rows, &sings(pcm, columns));
        let at = |c: usize| c as f64 * 2.0 * HOP as f64 / RATE;
        let tokens = Tokens {
            spans: spans[..ids.len()].iter().map(|(a, b)| (at(*a), at(*b))).collect(),
            ids,
            sure,
        };
        Ok(Some(self.letters(&tokens)))
    }
}
