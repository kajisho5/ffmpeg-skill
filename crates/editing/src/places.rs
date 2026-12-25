//! Where clips go: the frame each place wants, how long one may be there, and what its app draws over
//! the picture.

/// The parts of the frame's height (top, bottom) and width (left, right) an app's own buttons and
/// texts lie on.
#[derive(Clone, Copy, Debug)]
pub struct Safe {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub right: f64,
}

impl Safe {
    pub const fn all(v: f64) -> Safe {
        Safe {
            top: v,
            bottom: v,
            left: v,
            right: v,
        }
    }
}

pub const TIKTOK: Safe = Safe {
    top: 0.125,
    bottom: 0.22,
    left: 0.06,
    right: 0.17,
};
pub const REELS: Safe = Safe {
    top: 0.13,
    bottom: 0.22,
    left: 0.06,
    right: 0.17,
};
pub const SHORTS: Safe = Safe {
    top: 0.15,
    bottom: 0.22,
    left: 0.05,
    right: 0.15,
};

/// For an app nobody has measured: the widest edges of the others.
pub const WIDEST: Safe = Safe {
    top: 0.15,
    bottom: 0.22,
    left: 0.06,
    right: 0.17,
};

/// A frame, by the shape people call it.
pub const FRAMES: &[(&str, (u32, u32))] = &[
    ("9:16", (1080, 1920)),
    ("4:5", (1080, 1350)),
    ("1:1", (1080, 1080)),
    ("16:9", (1920, 1080)),
];

#[derive(Debug)]
pub struct Place {
    pub name: &'static str,
    /// The frame a clip has there unless another is asked for.
    pub frame: &'static str,
    /// The most seconds a clip may have there.
    pub most: f64,
    /// What the app covers of an upright picture that fills the phone.
    pub covers: Safe,
}

pub const PLACES: &[Place] = &[
    Place {
        name: "shorts",
        frame: "9:16",
        most: 180.0,
        covers: SHORTS,
    },
    Place {
        name: "reels",
        frame: "9:16",
        most: 180.0,
        covers: REELS,
    },
    Place {
        name: "tiktok",
        frame: "9:16",
        most: 600.0,
        covers: TIKTOK,
    },
    Place {
        name: "x",
        frame: "1:1",
        most: 140.0,
        covers: WIDEST,
    },
    Place {
        name: "linkedin",
        frame: "1:1",
        most: 600.0,
        covers: WIDEST,
    },
    Place {
        name: "youtube",
        frame: "16:9",
        most: 43200.0,
        covers: WIDEST,
    },
];

pub fn place(name: &str) -> Option<&'static Place> {
    PLACES.iter().find(|p| p.name == name)
}
