//! The eyes, ears and handwriting of ffmpeg-skill, with nothing to install beside the program:
//! faces in a picture, speech in a sound, and text drawn the way a reader expects it. Everything
//! here works on pixels and samples in memory; the program feeds them from ffmpeg. What is done with
//! what they find is decided in the `editing` crate.

pub mod apart;
pub mod column;
pub mod double;
pub mod faces;
pub mod film;
pub mod letters;
pub mod loss;
pub mod mel;
pub mod murmur;
pub mod open;
pub mod splice;
pub mod sung;
pub mod voice;
pub mod whisper;
pub mod written;
