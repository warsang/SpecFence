#![forbid(unsafe_code)]

mod canonical;
pub mod catalog;
pub mod compiler;
pub mod flags;
pub mod keys;
pub mod lock;
pub mod monitor;
#[cfg(feature = "pin-emit")]
pub mod pin_emit;
pub mod relock;
pub mod render;
pub mod shadow;
pub mod spec;
pub mod taint;
pub mod verifier;

/// Lowercase hex, the one place bytes become a name. Every digest in this crate goes through here, so a
/// hash written one way in the table and another way in the catalog cannot drift apart.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

