use laravel::config;
use laravel::config::Env;
use laravel::config::cors::{Allowed, Cors, OriginPattern};
use laravel::time::ToSpan;

#[config::section]
fn cors(env: &Env) -> Cors {
    let configured_origins: Vec<String> = env
        .get::<String>("UNTAMO_CORS_ORIGINS")
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty() && *origin != "*")
        .map(str::to_owned)
        .collect();

    Cors {
        paths: vec!["*".to_owned()],
        methods: Allowed::only(["GET", "POST", "PUT", "DELETE", "OPTIONS"]),
        origins: Allowed::only(configured_origins),
        // Local development origins remain allowed; production frontends are
        // served same-origin, and additional origins must be listed explicitly
        // in UNTAMO_CORS_ORIGINS.
        origin_patterns: vec![OriginPattern::new(r"https?://(localhost|127\.0\.0\.1)(:\d+)?")],
        headers: Allowed::only([
            "token",
            "adminToken",
            "content-type",
            "accept",
            "content-encoding",
        ]),
        exposed_headers: Vec::new(),
        max_age: Some(0.seconds().into()),
        credentials: false,
    }
}
