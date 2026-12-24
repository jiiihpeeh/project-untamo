use laravel::Application;
use laravel::config::app::Environment;
use laravel::config::database::Source;
use laravel::foundation::ApplicationBuilder;

use crate::config::{Autopush, Untamo};
use crate::services::captcha_store::CaptchaStore;
use crate::services::push::PushService;
use crate::services::settings::{Settings, settings_path};
use crate::services::ws_hub::WsHub;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_config(|config, env| {
            apply_turso_config(config, env);
        })
        .with_services(|app| {
            app.singleton(async |app| {
                let config = app.config();
                let untamo = config.section::<Untamo>().clone();
                let database_url = config
                    .database
                    .connections
                    .get(&config.database.default)
                    .map(|connection| match &connection.source {
                        Source::Url(url) => url.clone(),
                        Source::Sqlite(options) => options.filename.to_string_lossy().into_owned(),
                        #[allow(unreachable_patterns)]
                        _ => String::new(),
                    })
                    .unwrap_or_default();
                let path = if matches!(config.app.env, Environment::Testing) {
                    None
                } else {
                    settings_path(&config.app.base_path)
                };

                Ok(Settings::load(&untamo, &database_url, &config.database.default, path))
            });
            app.instance(CaptchaStore::default());
            app.instance(WsHub::default());
            app.singleton(async |app| {
                let autopush = app.config().section::<Autopush>().clone();
                Ok(PushService::new(autopush))
            });
        })
        .with_middleware(|middleware, config| {
            let proxies = config.section::<Untamo>().trusted_proxies.clone();
            let trusted: Vec<&str> = proxies
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .collect();
            if !trusted.is_empty()
                && let Err(error) = middleware.try_trust_proxies(trusted)
            {
                tracing::error!(%error, "invalid UNTAMO_TRUSTED_PROXIES; trusting no proxies");
            }
            middleware.append(crate::http::wire::Negotiate);
        })
        .with_routing(|routing, _| {
            routing.routes(crate::routes::untamo::routes).health("/up");
        })
        .with_ticks(crate::tasks::register)
        .booted(|_| async move {
            let config = laravel::config();
            if !matches!(&config.app.env, Environment::Testing) {
                laravel::db::migrate().await?;
            }
            Ok(())
        })
}

pub fn create() -> Application {
    configure().create()
}

fn apply_turso_config(config: &mut laravel::config::Config, env: &laravel::config::Env) {
    let turso_url = env.get::<String>("TURSO_DATABASE_URL");
    let turso_token = env.get::<String>("TURSO_AUTH_TOKEN");

    if let Some(url) = turso_url {
        let default = config.database.default.clone();
        if let Some(connection) = config.database.connections.get_mut(&default) {
            connection.source = Source::Url(url);
        } else {
            config
                .database
                .add_connection(default, laravel::config::database::ConnectionConfig::new(url));
        }
    }

    let Some(token) = turso_token else {
        return;
    };
    let Some(connection) = config.database.connections.get_mut(&config.database.default) else {
        return;
    };
    let Source::Url(url) = &mut connection.source else {
        return;
    };
    if is_network_database_url(url) {
        *url = append_auth_token(url, &token);
    }
}

fn is_network_database_url(url: &str) -> bool {
    url.starts_with("libsql://") || url.starts_with("https://") || url.starts_with("http://")
}

fn append_auth_token(url: &str, token: &str) -> String {
    if token.is_empty() {
        return url.to_owned();
    }
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_owned();
    };
    let has_token = parsed
        .query_pairs()
        .any(|(key, _)| matches!(key.as_ref(), "auth_token" | "authToken" | "token"));
    if !has_token {
        parsed.query_pairs_mut().append_pair("auth_token", token);
    }
    parsed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auth_token_is_appended_once_to_remote_urls() {
        let url = append_auth_token("libsql://demo.turso.io", "secret-token");
        assert_eq!(url, "libsql://demo.turso.io?auth_token=secret-token");
        assert_eq!(append_auth_token(&url, "other-token"), url);
        assert_eq!(
            append_auth_token("https://demo.turso.io?authToken=existing", "secret-token"),
            "https://demo.turso.io/?authToken=existing"
        );
    }

    #[test]
    fn network_urls_are_detected() {
        assert!(is_network_database_url("libsql://demo.turso.io"));
        assert!(is_network_database_url("https://demo.turso.io"));
        assert!(is_network_database_url("http://127.0.0.1:8080"));
        assert!(!is_network_database_url("sqlite://storage/app/untamo.db"));
        assert!(!is_network_database_url("file:local.db"));
    }
}
