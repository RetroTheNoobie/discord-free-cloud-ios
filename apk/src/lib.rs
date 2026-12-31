//! Discord Free Cloud for phones. Everything the app does and draws is decided here; a thin shell (Java on Android,
//! Swift on iOS) only lends it a window, text boxes, the file picker, HTTPS and AES. The two talk through one byte-array call each way.
pub mod app;
pub mod icons;
pub mod store;
pub mod util;

#[cfg(not(any(target_os = "ios", feature = "c")))]
#[path = "jni.rs"]
mod bridge;
#[cfg(any(target_os = "ios", feature = "c"))]
#[path = "c.rs"]
mod bridge;
pub use bridge::*;
