//! What ffmpeg-skill knows about editing somebody who talks, as plain logic: from the words, the
//! faces and one small edit to every frame of the finished clip. Nothing here reads a file, starts a
//! program or draws a letter, so the same code plans a clip in the program and in the review page's
//! browser.

pub mod breaks;
pub mod camera;
pub mod captions;
pub mod clock;
pub mod colours;
pub mod cut;
pub mod edit;
pub mod facts;
pub mod near;
pub mod pace;
pub mod page;
pub mod pages;
pub mod parts;
pub mod placement;
pub mod places;
pub mod plan;
pub mod ripple;
pub mod sentences;
pub mod speaking;
pub mod style;
