/// A length that cannot carry a four-byte prefix, so the value it measures cannot be encoded.
///
/// Both the table hash and the pin hash prefix every string with its length, and both refuse a length
/// they cannot write. A cast would truncate instead, and a truncated length turns two different
/// artifacts into one encoding, which is the one property a hash must not lose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LengthOverflow {
    pub(crate) limit: usize,
    pub(crate) actual: usize,
}

/// A length as four little-endian bytes.
pub(crate) fn push_len(out: &mut Vec<u8>, value: usize) -> Result<(), LengthOverflow> {
    let width = u32::try_from(value).map_err(|_| LengthOverflow {
        limit: u32::MAX as usize,
        actual: value,
    })?;
    out.extend_from_slice(&width.to_le_bytes());
    Ok(())
}

/// A string as its length and then its bytes.
pub(crate) fn push_str(out: &mut Vec<u8>, value: &str) -> Result<(), LengthOverflow> {
    push_len(out, value.len())?;
    out.extend_from_slice(value.as_bytes());
    Ok(())
}
