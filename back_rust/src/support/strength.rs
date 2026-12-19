const MINIMUM_GUESSES: f64 = 1_000_000_000.0;
const MAX_PASSWORD_SIMILARITY: f64 = 0.8;

#[derive(Debug, Clone, Copy)]
pub struct StrengthEstimate {
    pub guesses: f64,
    pub score: u8,
}

pub fn estimate(password: &str) -> StrengthEstimate {
    let entropy = zxcvbn::zxcvbn(password, &[]);

    StrengthEstimate {
        guesses: entropy.guesses() as f64,
        score: u8::from(entropy.score()),
    }
}

pub fn check_password_strength(password: &str) -> Result<(), &'static str> {
    let estimate = estimate(password);
    if estimate.score < 3 || estimate.guesses < MINIMUM_GUESSES {
        return Err("Password is not strong enough");
    }
    Ok(())
}

pub fn leet_speak(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            '0' => 'o',
            '1' => 'i',
            '3' => 'e',
            '4' => 'a',
            '5' => 's',
            '7' => 't',
            '8' => 'b',
            '9' => 'g',
            other => other,
        })
        .collect()
}

fn levenshtein_distance(left: &str, right: &str) -> usize {
    let right_chars: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right_chars.len()).collect();
    let mut current = vec![0; right_chars.len() + 1];

    for (i, left_char) in left.chars().enumerate() {
        current[0] = i + 1;
        for (j, right_char) in right_chars.iter().enumerate() {
            let cost = usize::from(left_char != *right_char);
            current[j + 1] = (current[j] + 1).min(previous[j + 1] + 1).min(previous[j] + cost);
        }
        std::mem::swap(&mut previous, &mut current);
    }

    previous[right_chars.len()]
}

fn similarity(left: &str, right: &str) -> f64 {
    let longest = left.chars().count().max(right.chars().count());
    if longest == 0 {
        return 1.0;
    }

    1.0 - (levenshtein_distance(left, right) as f64 / longest as f64)
}

pub fn is_redundant_password(password: &str, fields: &[String]) -> bool {
    let password = password.to_lowercase();
    let password_leet = leet_speak(&password);

    fields.iter().any(|field| {
        similarity(&password, field) > MAX_PASSWORD_SIMILARITY
            || similarity(&password_leet, field) > MAX_PASSWORD_SIMILARITY
    })
}

fn lowercase_fields(email: &str, first_name: &str, last_name: &str, extra: Option<&str>) -> Vec<String> {
    let email = email.to_lowercase();
    let first_name = first_name.to_lowercase();
    let last_name = last_name.to_lowercase();
    let local_part = email.split('@').next().unwrap_or_default().to_owned();

    let mut fields = vec![
        email,
        first_name.clone(),
        last_name.clone(),
        local_part,
        format!("{first_name}{last_name}"),
        format!("{last_name} {first_name}"),
    ];
    if let Some(extra) = extra {
        fields.push(extra.to_lowercase());
    }
    fields
}

pub fn check_registration_password(password: &str, email: &str, first_name: &str, last_name: &str) -> bool {
    let fields = lowercase_fields(email, first_name, last_name, None);
    !is_redundant_password(password, &fields)
}

pub fn check_edit_password(password: &str, email: &str, first_name: &str, last_name: &str, screen_name: &str) -> bool {
    let fields = lowercase_fields(email, first_name, last_name, Some(screen_name));
    !is_redundant_password(password, &fields)
}
