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
        .with_middleware(|middleware, _| {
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
