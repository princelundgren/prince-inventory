//! The random values that sessions, API keys, first-run setup and labels are known by.

use prince_inventory_core::LabelCode;
use sha2::{Digest, Sha256};

/// 32 random bytes as 64 lowercase hex characters.
pub(crate) fn new_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(hex(&bytes))
}

/// A label code from 50 random bits.
pub(crate) fn new_label_code() -> Result<LabelCode, getrandom::Error> {
    let mut bytes = [0; 10];
    getrandom::fill(&mut bytes)?;
    Ok(LabelCode::from_random(bytes))
}

/// The SHA-256 of a token in lowercase hex, which is all that is stored of it.
pub(crate) fn digest(token: &str) -> String {
    hex(&Sha256::digest(token))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
