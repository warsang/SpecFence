#![forbid(unsafe_code)]

pub mod catalog;
mod canonical;
pub mod spec;

/// Lowercase hex, the one place bytes become a name. Every digest in this crate goes through here, so a
/// hash written one way in the table and another way in the catalog cannot drift apart.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

