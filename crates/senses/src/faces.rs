//! Where the faces are in a picture. A small neural model (YuNet, 232 KB, `assets/faces`) looks at
//! it; nothing else has to be installed.
//!
//! Everything is in parts of the picture as it is shown: x 0.0 is its left edge and 1.0 its right
//! one, so a crop or a later scale needs no other number.

use rten::{Model, NodeId, RunOptions, ThreadPool, ValueOrView};
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;
use std::sync::Arc;

pub use editing::facts::Face;

static MODEL: &[u8] = include_bytes!("../assets/faces/yunet-2023mar.onnx");
/// The longer side of the picture the model is given. A face is found from about 1/60 of it.
pub const LONG_SIDE: usize = 640;
/// Below this score the model is guessing (a ball, a clock).
const LEAST_SCORE: f32 = 0.7;
/// Where a face that is missed is worse than a ball that is taken for one.
const KEEN_SCORE: f32 = 0.5;

pub struct Finder {
    model: Model,
    input: NodeId,
    outputs: Vec<NodeId>,
    least: f32,
    /// Pixels of the long side of the picture it is given.
    long: usize,
}

impl Default for Finder {
    fn default() -> Self {
        Self::new()
    }
}

impl Finder {
    pub fn new() -> Finder {
        let model = Model::load_static_slice(MODEL).expect("the face model is part of the program");
        let outputs = ["cls", "obj", "bbox", "kps"]
            .iter()
            .flat_map(|k| [8, 16, 32].map(|s| format!("{k}_{s}")))
            .map(|n| model.node_id(&n).expect("an output of the face model"))
            .collect();
        let input = model.input_ids()[0];
        Finder {
            model,
            input,
            outputs,
            least: LEAST_SCORE,
            long: LONG_SIDE,
        }
    }

    /// One that would rather find too much: for hiding faces.
    pub fn keen() -> Finder {
        Finder {
            least: KEEN_SCORE,
            ..Finder::new()
        }
    }

    /// Whether this one is out to hide what it finds.
    pub fn is_keen(&self) -> bool {
        self.least < LEAST_SCORE
    }

    /// The same with pictures twice as large: faces half as wide are found, for four times the work.
    pub fn keener() -> Finder {
        Finder {
            long: 2 * LONG_SIDE,
            ..Finder::keen()
        }
    }

    /// What a shown picture is scaled and padded to for this one.
    pub fn sizes(&self, w: i64, h: i64) -> ((usize, usize), (usize, usize)) {
        sized(w, h, self.long)
    }

    /// Somebody who looks at one picture after the other. One core is enough for a picture: several of
    /// them, each with a picture of their own, are far quicker than all cores at the same one.
    pub fn eye(&self) -> Eye<'_> {
        let own = Arc::new(ThreadPool::with_num_threads(1));
        Eye {
            finder: self,
            on: RunOptions::default().with_thread_pool(Some(own)),
        }
    }
}

pub struct Eye<'a> {
    finder: &'a Finder,
    on: RunOptions,
}

impl Eye<'_> {
    /// The faces in one BGR picture of `w` x `h` pixels, both multiples of 32.
    pub fn faces(&self, bgr: &[u8], w: usize, h: usize) -> Vec<Face> {
        let n = w * h;
        let mut planes = vec![0f32; 3 * n];
        for (i, px) in bgr.as_chunks::<3>().0.iter().take(n).enumerate() {
            planes[i] = px[0] as f32;
            planes[n + i] = px[1] as f32;
            planes[2 * n + i] = px[2] as f32;
        }
        let picture = NdTensor::from_data([1, 3, h, w], planes);
        let Finder {
            model,
            input,
            outputs,
            least,
            ..
        } = self.finder;
        let shown = vec![(*input, ValueOrView::from(picture.view()))];
        let Ok(out) = model.run(shown, outputs, Some(self.on.clone())) else {
            return vec![];
        };
        let out: Vec<Vec<f32>> = out
            .into_iter()
            .map(|v| {
                let t: Result<NdTensor<f32, 3>, _> = v.try_into();
                t.map(|t| t.to_vec()).unwrap_or_default()
            })
            .collect();
        let mut found = vec![];
        for (level, stride) in [8usize, 16, 32].into_iter().enumerate() {
            let columns = w / stride;
            let s = stride as f32;
            let (class, object, bbox, points) = (
                &out[level],
                &out[3 + level],
                &out[6 + level],
                &out[9 + level],
            );
            for i in 0..class.len().min(object.len()) {
                let score = (class[i].clamp(0.0, 1.0) * object[i].clamp(0.0, 1.0)).sqrt();
                if score < *least {
                    continue;
                }
                let (c, r) = ((i % columns) as f32, (i / columns) as f32);
                let b = &bbox[4 * i..4 * i + 4];
                let (bw, bh) = (b[2].exp() * s, b[3].exp() * s);
                let p = &points[10 * i..10 * i + 10];
                let (fw, fh) = (w as f32, h as f32);
                found.push(Face {
                    score,
                    x: ((c + b[0]) * s - bw / 2.0) / fw,
                    y: ((r + b[1]) * s - bh / 2.0) / fh,
                    w: bw / fw,
                    h: bh / fh,
                    marks: std::array::from_fn(|k| {
                        ((c + p[2 * k]) * s / fw, (r + p[2 * k + 1]) * s / fh)
                    }),
                });
            }
        }
        found.sort_by(|a, b| b.score.total_cmp(&a.score));
        let mut kept: Vec<Face> = vec![];
        for f in found {
            if kept.iter().all(|k| k.overlap(&f) < 0.3) {
                kept.push(f);
            }
        }
        kept
    }
}

/// The size a shown picture of `w` x `h` is scaled to for the model, and the size it is padded to.
fn sized(w: i64, h: i64, long: usize) -> ((usize, usize), (usize, usize)) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    let k = long as f64 / w.max(h);
    let part = |v: f64| ((v * k / 2.0).round() as usize * 2).clamp(2, long);
    let (sw, sh) = (part(w), part(h));
    ((sw, sh), (sw.div_ceil(32) * 32, sh.div_ceil(32) * 32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_scaled_to_the_model_and_padded_to_whole_cells() {
        assert_eq!(sized(1920, 1080, LONG_SIDE), ((640, 360), (640, 384)));
        assert_eq!(sized(1080, 1920, LONG_SIDE), ((360, 640), (384, 640)));
        assert_eq!(sized(640, 640, LONG_SIDE), ((640, 640), (640, 640)));
    }

    #[test]
    fn the_model_loads_and_a_plain_picture_has_no_face() {
        let finder = Finder::new();
        let plain = vec![90; 640 * 384 * 3];
        assert!(finder.eye().faces(&plain, 640, 384).is_empty());
    }
}
