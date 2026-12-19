pub fn is_valid_email(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    if local.is_empty() || domain.is_empty() {
        return false;
    }
    if local.contains('@') {
        return false;
    }
    // TS uses `.+@.+..+` which requires at least one character, another
    // character and one more after the '@'. Match the intended email shape.
    let Some((before_dot, after_dot)) = domain.rsplit_once('.') else {
        return false;
    };
    !before_dot.is_empty() && !after_dot.is_empty()
}

pub fn can_login(email: &str, password: &str) -> bool {
    password.chars().count() > 5 && is_valid_email(email)
}

pub fn can_reset_password(
    email: &str,
    password: &str,
    confirm_password: &str,
    token: &str,
) -> bool {
    password.chars().count() > 5
        && password == confirm_password
        && token.chars().count() > 5
        && is_valid_email(email)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_validation_matches_ui_requirements() {
        assert!(is_valid_email("owner@example.com"));
        assert!(!is_valid_email("owner@example"));
        assert!(!is_valid_email("@example.com"));
        assert!(!is_valid_email("owner@.com"));
        assert!(!is_valid_email("not-an-email"));
    }

    #[test]
    fn login_validation() {
        assert!(can_login("a@b.co", "123456"));
        assert!(!can_login("a@b.co", "12345"));
        assert!(!can_login("bad", "123456"));
    }
}
