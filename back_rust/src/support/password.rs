use argon2::password_hash::{PasswordHash as PhcHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::{Algorithm, Argon2, Params, Version};

fn random_salt() -> SaltString {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the operating system couldn't provide random bytes");
    SaltString::encode_b64(&bytes).expect("16 random bytes encode as a salt")
}
use laravel::hash::PasswordHash;

const MEMORY_KIB: u32 = 96 * 1024;
const ITERATIONS: u32 = 4;
const PARALLELISM: u32 = 4;
const KEY_LENGTH: usize = 32;

fn argon2() -> laravel::Result<Argon2<'static>> {
    let params = Params::new(MEMORY_KIB, ITERATIONS, PARALLELISM, Some(KEY_LENGTH))
        .map_err(|error| laravel::Error::msg(format!("invalid Argon2 parameters: {error}")))?;

    Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
}

pub async fn hash_password(password: &str) -> laravel::Result<PasswordHash> {
    let password = password.to_owned();

    let encoded = tokio::task::spawn_blocking(move || -> laravel::Result<String> {
        let argon2 = argon2()?;
        let salt = random_salt();
        let hash = argon2
            .hash_password(password.as_bytes(), &salt)
            .map_err(|error| laravel::Error::msg(format!("failed to hash password: {error}")))?;

        Ok(hash.to_string())
    })
    .await
    .map_err(|error| laravel::Error::msg(format!("failed to hash password: {error}")))??;

    Ok(PasswordHash::from(encoded))
}

pub async fn verify_password(password: &str, encoded: &str) -> bool {
    if encoded.is_empty() {
        return false;
    }

    let password = password.to_owned();
    let encoded = encoded.to_owned();

    tokio::task::spawn_blocking(move || {
        let Ok(parsed) = PhcHash::new(&encoded) else {
            return false;
        };
        let Ok(argon2) = argon2() else {
            return false;
        };

        argon2.verify_password(password.as_bytes(), &parsed).is_ok()
    })
    .await
    .unwrap_or(false)
}
