//! RubyStore's engine. The app (or the test server) starts it, answers what it asks for, and shows what it pushes.
#![allow(clippy::too_many_arguments, clippy::type_complexity)]
#[macro_use] pub mod util;
pub mod cert; pub mod engine; pub mod gsa; pub mod host; pub mod ipa; pub mod link; pub mod macho; pub mod model; pub mod ota; pub mod p12; pub mod pair; pub mod portal; pub mod sign; pub mod sources; pub mod work;
mod ffi;
#[cfg(feature = "dev")]
pub mod ffi_dev { pub use crate::ffi::{boot, call}; }
