use std::time::{SystemTime, UNIX_EPOCH};

pub const TOKEN_STRING_LENGTH: u16 = 64;
pub const WS_TOKEN_STRING_LENGTH: u16 = 66;
pub const WS_PAIR_LENGTH: u16 = 16;
/// Short-lived QR login tokens only need enough entropy to be unguessable for
/// their 25 second lifetime; a compact token keeps pairing QR codes scannable.
pub const QR_TOKEN_LENGTH: usize = 32;

const BASE36: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

fn base36(mut value: u128) -> String {
    if value == 0 {
        return "0".to_owned();
    }

    let mut digits = Vec::new();
    while value > 0 {
        digits.push(BASE36[(value % 36) as usize] as char);
        value /= 36;
    }
    digits.iter().rev().collect()
}

fn now_nanos() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default()
}

fn base64_len(bytes: u16) -> usize {
    let n = bytes as usize;
    n.div_ceil(3) * 4 - ((3 - n % 3) % 3)
}

pub fn generate_token(bytes: u16) -> String {
    let random = laravel::str::random(base64_len(bytes));
    format!("{random}{}", base36(now_nanos()))
}

pub fn new_ulid() -> String {
    laravel::str::ulid().to_string().to_uppercase()
}

pub fn generate_qr_token() -> String {
    laravel::str::random(QR_TOKEN_LENGTH)
}
