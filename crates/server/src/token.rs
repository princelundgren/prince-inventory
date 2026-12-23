//! The secrets that sessions, API keys and first-run setup are known by.

use sha2::{Digest, Sha256};

/// 32 random bytes as 64 lowercase hex characters.
pub(crate) fn new_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)?;
    Ok(hex(&bytes))
}

/// The SHA-256 of a token in lowercase hex, which is all that is stored of it.
pub(crate) fn digest(token: &str) -> String {
    hex(&Sha256::digest(token))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
