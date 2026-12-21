use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Mutex;

use sha2::{Digest, Sha512};

#[derive(Default)]
pub struct CaptchaStore {
    values: Mutex<HashMap<String, String>>,
}

impl CaptchaStore {
    pub fn insert(&self, token: String, answer: String) -> bool {
        let mut values = self.values.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if values.contains_key(&token) {
            return false;
        }
        values.insert(token, answer);
        true
    }

    pub fn take(&self, token: &str) -> Option<String> {
        self.values
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(token)
    }

    pub fn contains(&self, token: &str) -> bool {
        self.values
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(token)
    }
}

pub fn generate_captcha() -> (String, Vec<u8>) {
    const WIDTH: u32 = 150;
    const HEIGHT: u32 = 50;
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 3) as usize];

    let seed = laravel::str::random(64);
    let bytes = seed.as_bytes();
    for (index, chunk) in pixels.chunks_mut(3).enumerate() {
        let a = bytes[(index * 3) % bytes.len()];
        let b = bytes[(index * 3 + 1) % bytes.len()];
        let c = bytes[(index * 3 + 2) % bytes.len()];
        chunk[0] = a.wrapping_mul(3).wrapping_add(b / 2);
        chunk[1] = b.wrapping_mul(5).wrapping_add(c / 3);
        chunk[2] = c.wrapping_mul(7).wrapping_add(a / 4);
    }

    let mut png_bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(Cursor::new(&mut png_bytes), WIDTH, HEIGHT);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = encoder.write_header() {
            let _ = writer.write_image_data(&pixels);
        }
    }

    let digest = Sha512::digest(&png_bytes);
    let hex = hex::encode(digest);
    let answer = hex[5..9].to_owned();
    (answer, png_bytes)
}
