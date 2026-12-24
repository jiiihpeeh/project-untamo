use laravel::Application;
use laravel::foundation::ApplicationBuilder;

pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SESSION_DRIVER", "memory"),
            ("UNTAMO_TRUSTED_PROXIES", "127.0.0.1,::1"),
        ])
        .with_env("DATABASE_URL", "sqlite://storage/app/untamo_test.sqlite?mode=rwc")
        .refresh_database()
}

pub const TEST_AUTOPUSH_VAPID_PUBLIC_KEY: &str =
    "BFEJ__6DS3QVP0wL6T3uU0fdaM8WUCBVEN2eaeSalq7VSF92SAcdhNzEFvTQzBkuYYOa-ntDeyRVdhJgMHHMOAo";
pub const TEST_AUTOPUSH_VAPID_PRIVATE_KEY: &str = "NW4c6KR9L05fZI3uBEYQwKW891lSHujXXCat3WgWa3E";

pub fn configure_push() -> ApplicationBuilder {
    let fcm_credentials = test_fcm_service_account_json();
    configure().with_envs([
        ("AUTOPUSH_ENABLED", "true"),
        ("AUTOPUSH_ENDPOINT_URL", "https://push.example.com"),
        ("AUTOPUSH_APP_ID", "untamo"),
        ("AUTOPUSH_VAPID_PUBLIC_KEY", TEST_AUTOPUSH_VAPID_PUBLIC_KEY),
        ("AUTOPUSH_VAPID_PRIVATE_KEY", TEST_AUTOPUSH_VAPID_PRIVATE_KEY),
        ("AUTOPUSH_VAPID_SUBJECT", "mailto:admin@example.com"),
        ("AUTOPUSH_PUSH_TTL_SECONDS", "300"),
        ("AUTOPUSH_FCM_CREDENTIALS", fcm_credentials.as_str()),
        ("AUTOPUSH_FCM_BASE_URL", "https://fcm.googleapis.com"),
        ("AUTOPUSH_FCM_REGISTRATION_TTL_DAYS", "60"),
    ])
}

pub fn create_push() -> Application {
    configure_push().create()
}

pub const TEST_FCM_PRIVATE_KEY_PEM: &str = r#"-----BEGIN PRIVATE KEY-----
MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQDENvrXViR1fL0K
xgbff5bPLeGakd/igF5QSL7REpK0R/6g1+wg8Z6/qhJwSntN12SpvY91PV3V3+DH
Oa3DyOchJu8ijnbaaj0P3Nqnwg/WotF0HYbOF7ikPG9bOjwZC6S7jxEwJUMRb9AK
78qWtOhhfC9mAgdhFE4HN8NgDf1elCWOo+qQxi9XXlfKdO/kNSFrj4H/j0cS7M1N
FGtgLBKzBlgetjI1Fg6WEL7CHIdccv1AdM3JmZOGqAFS2iduBH5HlQdiPT+Dov0O
GjQUEqmDS/v9l2JIp8yYTRQGzzBh8fuudJPUposAhiWizPNF7vq8QPa4vST5oEv7
K6ST+F5XAgMBAAECggEAL/k/UFn79QvIDrPHJ2sDHOmbYNbstezr4lY+7VBMtS5r
F7ljPtTEmxkChBj519jjgErcIe6cnDeuNheooBdlR2pFCp5pedKC1neJsH2WsMRD
UNANTyNmniU2lsgAvKDnqIH80lgx8zfy1lG1py5ZKMibsCWr1zUHNOWR69DP04kY
aLZtmgjv59EKVp4ehFb24u1cnWXQr+mKTHob2+jIZJ9zhBlZXUvT1vo53NTAyKrR
wtF5d0M5v/0v1tMrlP5yZQMhTrZHSuYTWqTkGv5g3+JqpcIQVpCzDjkkZ2diVyg2
K5Klpk5dgnPTQAScveJsI2++aEC1RhXYvL6JNXlLlQKBgQDvEWygGw2J3ruIotdK
rhHFuINk2rFiKBDsIy3Pl+uph09uZEdADEVeW1AnZo7ZNdZOiuP2PAAiUuKmT1nw
MtoOS8zi4ykRAqG4p6/1ehvmm2pdZBfO5QQM1N916Bp5A76kRfWFuFducbPCvdYY
fLcz/eGus4bmWrNo4LnWD2PRDQKBgQDSHJOXG5ztk8ftnpXzVFN51TeX4zhmYS97
O60ahhcrqaDIhS2BssLyR5SWIGP2taPrxPSWQt/DQRiq++luQnl9uVfOcwXuNiYl
HU9618Df5iSqH7a9va7Lf9gjoIro5w4BzSbB2vb63cXC+McCPXfwD6uxDNa+lIXP
MfERjBrr8wKBgHN3AfTuPAK73e2nYL5EBndtn6CFc6kJ2uqCLy0Vng+6N6YErtkD
VDm3dqYhBZtpQkGbGXEjF5l8WNWke7bkiKbg+2sV9g6uK7fI3dZ9DJ67r4q9vjYC
LIuaAPesi6SpJ1mmJGhaWXgRWJYVJCOdkMp+s5KySNRXOFHOQFNgCYC9AoGAFMPo
Pj3nY3+AedZ7gWHrIhZVeThmoY+nTqmWMRHhhlosXsTyu2e8Zo92euPWnVJUUf/U
IGmZjcWIN5XP+yqssSU5LVkm0+UcHfzolv5tvHMVWo7p05TEiq4m4VaDhAMZ2km5
M919HUv/uIY3vNvwV5Rk5ombS5iIJPMNnStYmcsCgYAg4MMLT62kihFOuGUYMR+r
U6Kz+3OIjFKTWRUDRgOih7xCbOzXXkLDAedK29SVsiRbQw2vxyetlQZd63+mSyMw
Fb6dXCVISTC6MNzqElHoKuSl0xCuB22WoKZPHHlPo7vj1eDBPUXQMaqzMiALI/lD
VnTl0R+vkI7ue9EQl2qNTQ==
-----END PRIVATE KEY-----"#;

pub fn test_fcm_service_account_json() -> String {
    serde_json::json!({
        "type": "service_account",
        "project_id": "untamo-test",
        "private_key_id": "test-key",
        "private_key": TEST_FCM_PRIVATE_KEY_PEM,
        "client_email": "push@untamo-test.iam.gserviceaccount.com",
        "client_id": "1",
        "auth_uri": "https://accounts.google.com/o/oauth2/auth",
        "token_uri": "https://oauth2.googleapis.com/token",
        "auth_provider_x509_cert_url": "https://www.googleapis.com/oauth2/v1/certs",
        "client_x509_cert_url": "https://www.googleapis.com/robot/v1/metadata/x509/push%40untamo-test.iam.gserviceaccount.com"
    })
    .to_string()
}
