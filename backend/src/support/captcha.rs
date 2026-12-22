use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Mutex;

#[derive(Default)]
pub struct CaptchaStore {
    values: Mutex<HashMap<String, String>>,
}

impl CaptchaStore {
    pub fn insert(&self, token: String, answer: String) -> bool {
        let mut values = self.values.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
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

const WIDTH: u32 = 150;
const HEIGHT: u32 = 50;
const CAPTCHA_LENGTH: usize = 5;
const SCALE: u32 = 4;

/// 5x7 bitmap glyphs for 0-9, one row per string.
const DIGITS: [&[&str]; 10] = [
    &["01110", "10001", "10011", "10101", "11001", "10001", "01110"],
    &["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    &["01110", "10001", "00001", "00010", "00100", "01000", "11111"],
    &["11110", "00001", "00001", "01110", "00001", "00001", "11110"],
    &["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    &["11111", "10000", "10000", "11110", "00001", "00001", "11110"],
    &["01110", "10000", "10000", "11110", "10001", "10001", "01110"],
    &["11111", "00001", "00010", "00100", "01000", "01000", "01000"],
    &["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    &["01110", "10001", "10001", "01111", "00001", "00001", "01110"],
];

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the operating system couldn't provide random bytes");
    bytes
}

fn put_pixel(pixels: &mut [u8], x: u32, y: u32, color: [u8; 3]) {
    if x >= WIDTH || y >= HEIGHT {
        return;
    }
    let index = ((y * WIDTH + x) * 3) as usize;
    pixels[index..index + 3].copy_from_slice(&color);
}

/// Generate a random, server-side captcha answer and a PNG rendering of it.
/// The answer is never derived from the PNG bytes and is only available to the
/// server through `CaptchaStore`.
pub fn generate_captcha() -> (String, Vec<u8>) {
    let digits: Vec<u8> = {
        let mut bytes = Vec::with_capacity(CAPTCHA_LENGTH);
        while bytes.len() < CAPTCHA_LENGTH {
            for byte in random_bytes::<16>() {
                if byte < 250 {
                    bytes.push(byte % 10);
                    if bytes.len() == CAPTCHA_LENGTH {
                        break;
                    }
                }
            }
        }
        bytes
    };
    let answer: String = digits.iter().map(|digit| (b'0' + digit) as char).collect();

    let seed = random_bytes::<192>();
    let mut pixels = vec![0u8; (WIDTH * HEIGHT * 3) as usize];
    for (index, pixel) in pixels.chunks_mut(3).enumerate() {
        let a = seed[(index * 3) % seed.len()];
        let b = seed[(index * 3 + 1) % seed.len()];
        let c = seed[(index * 3 + 2) % seed.len()];
        // Light, noisy background.
        pixel[0] = 225u8.saturating_add(a / 16);
        pixel[1] = 225u8.saturating_add(b / 16);
        pixel[2] = 225u8.saturating_add(c / 16);
    }

    let glyph_width = 5 * SCALE;
    let gap = 4;
    let total_width = CAPTCHA_LENGTH as u32 * glyph_width + (CAPTCHA_LENGTH as u32 - 1) * gap;
    let start_x = (WIDTH.saturating_sub(total_width)) / 2;
    let base_y = (HEIGHT.saturating_sub(7 * SCALE)) / 2;

    for (index, digit) in digits.iter().enumerate() {
        let jitter_y = (seed[index % seed.len()] % 5) as i32 - 2;
        let glyph = DIGITS[*digit as usize];
        let color = [
            15u8.saturating_add(seed[(index * 7) % seed.len()] % 70),
            15u8.saturating_add(seed[(index * 11 + 3) % seed.len()] % 70),
            15u8.saturating_add(seed[(index * 13 + 5) % seed.len()] % 70),
        ];
        let origin_x = start_x + index as u32 * (glyph_width + gap);
        for (row, line) in glyph.iter().enumerate() {
            for (col, cell) in line.bytes().enumerate() {
                if cell != b'1' {
                    continue;
                }
                for dy in 0..SCALE {
                    for dx in 0..SCALE {
                        let x = origin_x + col as u32 * SCALE + dx;
                        let y = (base_y as i32 + jitter_y + row as i32 * SCALE as i32 + dy as i32).max(0) as u32;
                        put_pixel(&mut pixels, x, y, color);
                    }
                }
            }
        }
    }

    // A sprinkling of noise speckles, mostly around the glyphs.
    for index in (0..96).step_by(3) {
        let x = (seed[index % seed.len()] as u32 * 31 + 7) % WIDTH;
        let y = (seed[(index + 1) % seed.len()] as u32 * 17 + 3) % HEIGHT;
        let color = [
            80u8.saturating_add(seed[(index + 2) % seed.len()] % 120),
            80u8.saturating_add(seed[(index + 4) % seed.len()] % 120),
            80u8.saturating_add(seed[(index + 6) % seed.len()] % 120),
        ];
        put_pixel(&mut pixels, x, y, color);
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

    (answer, png_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_captcha_is_server_side_random() {
        let (answer, png) = generate_captcha();
        assert_eq!(answer.len(), CAPTCHA_LENGTH);
        assert!(answer.bytes().all(|byte| byte.is_ascii_digit()));
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let second = generate_captcha();
        assert_ne!(answer, second.0);
    }
}
