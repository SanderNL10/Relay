//! Everything that talks to Windows directly.

pub mod hash;
pub mod http;
pub mod input;
pub mod pick_overlay;
pub mod shell;
pub mod sounds;
pub mod tray;

/// Null-terminated UTF-16 for Windows calls.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
