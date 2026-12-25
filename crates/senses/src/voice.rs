//! Whether somebody is speaking, 31 times a second. The model (Silero VAD, `assets/voice`) knows a
//! voice from music, traffic or a fan, which a loudness threshold cannot.

use rten::{Model, ValueOrView};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

pub use editing::speaking::{STEP, spans, sure};

static MODEL: &[u8] = include_bytes!("../assets/voice/silero-vad-6.3-16k.onnx");
/// The end of the block before, which the model also hears.
const BEFORE: usize = 64;
/// Blocks given to the model at once.
const AT_ONCE: usize = 2000;

/// The chance that each 32 ms of `pcm` (16 kHz, one channel) holds a voice.
pub fn chances(pcm: &[f32]) -> Vec<f32> {
    let model = Model::load_static_slice(MODEL).expect("the voice model is part of the program");
    let id = |n: &str| model.node_id(n).expect("a name in the voice model");
    let (input, h_in, c_in) = (id("input"), id("h"), id("c"));
    let wanted = [id("speech_probs"), id("hn"), id("cn")];
    let blocks = pcm.len().div_ceil(STEP);
    let sample = |i: isize| -> f32 {
        if i < 0 {
            0.0
        } else {
            pcm.get(i as usize).copied().unwrap_or(0.0)
        }
    };
    let mut h = NdTensor::<f32, 3>::zeros([1, 1, 128]);
    let mut c = NdTensor::<f32, 3>::zeros([1, 1, 128]);
    let mut out = Vec::with_capacity(blocks);
    for from in (0..blocks).step_by(AT_ONCE) {
        let n = AT_ONCE.min(blocks - from);
        let mut data = Vec::with_capacity(n * (STEP + BEFORE));
        for b in from..from + n {
            let start = (b * STEP) as isize - BEFORE as isize;
            data.extend((0..(STEP + BEFORE) as isize).map(|k| sample(start + k)));
        }
        let x = NdTensor::from_data([n, STEP + BEFORE], data);
        let inputs: Vec<(_, ValueOrView)> = vec![
            (input, x.view().into()),
            (h_in, h.view().into()),
            (c_in, c.view().into()),
        ];
        let Ok([p, hn, cn]) = model.run_n(inputs, wanted, None) else {
            // without an answer nothing is called silence
            out.resize(blocks, 1.0);
            return out;
        };
        let p: Result<rten_tensor::Tensor<f32>, _> = p.try_into();
        out.extend(p.map(|t| t.to_vec()).unwrap_or_else(|_| vec![1.0; n]));
        if let (Ok(hn), Ok(cn)) = (hn.try_into(), cn.try_into()) {
            (h, c) = (hn, cn);
        }
    }
    out.truncate(blocks);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_and_a_tone_hold_no_voice() {
        let mut pcm = vec![0f32; 32000];
        pcm.extend((0..32000).map(|i| (i as f32 * 0.17).sin() * 0.3));
        let c = chances(&pcm);
        assert_eq!(c.len(), 125);
        assert!(spans(&c, 0.1, 0.1).is_empty(), "{:?}", spans(&c, 0.1, 0.1));
    }
}
