//! Speech to text (`stt`), ported from `worker/main.py`: the decode, the VAD, the glue of faster-whisper and, with the engine
//! (feature `ct2`), the operation.

pub mod decode;
pub mod diarize;
pub mod glue;
#[cfg(any(feature = "ct2", test))]
pub mod hear;
#[cfg(any(feature = "ct2", test))]
pub mod join;
#[cfg(any(feature = "ct2", test))]
mod numbers;
#[cfg(feature = "ct2")]
mod op;
pub mod vad;

#[cfg(feature = "ct2")]
pub use op::{stt, Checker};
