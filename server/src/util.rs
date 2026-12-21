use argon2::{Algorithm, Argon2, Params, Version};
use sha2::{Digest, Sha256};
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub fn random_bytes(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    getrandom::fill(&mut buf).expect("the operating system random generator failed");
    buf
}

pub fn random_hex(len: usize) -> String {
    hex::encode(random_bytes(len))
}

pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", random_hex(12))
}

pub fn hash_token(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

// Argon2id with the OWASP-recommended minimum cost (19 MiB, 2 passes, 1 lane).
const M_COST: u32 = 19_456;
const T_COST: u32 = 2;
const P_COST: u32 = 1;

fn argon(m: u32, t: u32, p: u32) -> Option<Argon2<'static>> {
    let params = Params::new(m, t, p, Some(32)).ok()?;
    Some(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

/// Format: `argon2id$<m>$<t>$<p>$<salt hex>$<hash hex>`.
pub fn hash_password(password: &str) -> String {
    let salt = random_bytes(16);
    let mut out = [0u8; 32];
    argon(M_COST, T_COST, P_COST)
        .expect("valid argon2 parameters")
        .hash_password_into(password.as_bytes(), &salt, &mut out)
        .expect("argon2 hashing failed");
    format!(
        "argon2id${M_COST}${T_COST}${P_COST}${}${}",
        hex::encode(salt),
        hex::encode(out)
    )
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 6 || parts[0] != "argon2id" {
        return false;
    }
    let (Ok(m), Ok(t), Ok(p)) = (parts[1].parse(), parts[2].parse(), parts[3].parse()) else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (hex::decode(parts[4]), hex::decode(parts[5])) else {
        return false;
    };
    let Some(argon) = argon(m, t, p) else {
        return false;
    };
    let mut out = vec![0u8; expected.len()];
    if argon
        .hash_password_into(password.as_bytes(), &salt, &mut out)
        .is_err()
    {
        return false;
    }
    // Constant-time comparison.
    out.len() == expected.len()
        && out
            .iter()
            .zip(expected.iter())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0
}

pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Keep only a safe file name: no path parts, no control characters.
pub fn clean_filename(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("file");
    let cleaned: String = base.chars().filter(|c| !c.is_control()).take(120).collect();
    let cleaned = cleaned.trim().to_owned();
    if cleaned.is_empty() {
        "file".to_owned()
    } else {
        cleaned
    }
}

pub fn clean_mime(mime: &str) -> String {
    // Recorders report e.g. "audio/webm;codecs=opus": keep only the type.
    let mime = mime.split(';').next().unwrap_or("").trim();
    let ok = !mime.is_empty()
        && mime.len() <= 100
        && mime.contains('/')
        && mime
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '+' | '-'));
    if ok {
        mime.to_ascii_lowercase()
    } else {
        "application/octet-stream".to_owned()
    }
}
