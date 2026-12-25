use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use crate::http::handlers::{admin, alarms, assets, auth, devices, push, push_server, sockets, timers, users};
use crate::http::middleware::{require_admin, require_owner, require_session};
use crate::http::response::message;

pub async fn not_found() -> Response {
    message(404, "Not found")
}

pub fn routes(route: &mut Router) {
    for path in [
        "/",
        "/login",
        "/alarms",
        "/stopwatch",
        "/timers",
        "/admin",
        "/owner",
        "/reset-password",
        "/activate",
        "/register",
        "/welcome",
        "/clueless",
        "/play-alarm",
    ] {
        route.get(path, assets::index);
    }
    route.get("/ping", assets::ping);
    route.get("/assets/emoji-data.cbor", assets::emoji_data_cbor);

    route
        .post("/login", auth::login)
        .middleware(Throttle::per_minute(20).bucket("login"));
    route.post("/logout", auth::logout);
    route
        .post("/register", auth::register)
        .middleware(Throttle::per_minute(10).bucket("register"));
    route
        .post("/api/activate-account", auth::activate_account)
        .middleware(Throttle::per_minute(20).bucket("activate-account"));
    route
        .put("/resend-activation/{email}", auth::resend_activation)
        .middleware(Throttle::per_minute(5).bucket("resend-activation"));
    route
        .get("/api/activation-captcha", auth::activation_captcha)
        .middleware(Throttle::per_minute(20).bucket("activation-captcha"));
    route
        .put("/forgot-password/{email}", auth::forgot_password)
        .middleware(Throttle::per_minute(5).bucket("forgot-password"));
    route
        .post("/reset-password", auth::reset_password)
        .middleware(Throttle::per_minute(10).bucket("reset-password"));
    route
        .post("/qr-login", auth::qr_login)
        .middleware(Throttle::per_minute(30).bucket("qr-login"));

    route.get("/register-check", sockets::register_check);
    route.get("/action/{token}", sockets::action);

    route
        .post("/v1/fcm/{app_id}/registration", push_server::register)
        .middleware(Throttle::per_minute(30).bucket("fcm-register"));
    route
        .put("/v1/fcm/{app_id}/registration/{uaid}", push_server::update_token)
        .middleware(Throttle::per_minute(120).bucket("fcm-update-token"));
    route
        .get("/v1/fcm/{app_id}/registration/{uaid}", push_server::keepalive)
        .middleware(Throttle::per_minute(120).bucket("fcm-keepalive"));
    route
        .delete("/v1/fcm/{app_id}/registration/{uaid}", push_server::unregister)
        .middleware(Throttle::per_minute(120).bucket("fcm-unregister"));

    route.middleware(require_session).group(|route| {
        route.get("/api/qr-token", auth::get_qr_token);
        route.get("/api/devices", devices::index);
        route.post("/api/device", devices::store);
        route.put("/api/device/{id}", devices::update);
        route.delete("/api/device/{id}", devices::destroy);
        route.get("/api/alarms", alarms::index);
        route.post("/api/alarm", alarms::store);
        route.put("/api/alarm/{id}", alarms::update);
        route.delete("/api/alarm/{id}", alarms::destroy);
        route.get("/api/timers", timers::index);
        route.post("/api/timer", timers::store);
        route.put("/api/timer/{id}", timers::update);
        route.delete("/api/timer/{id}", timers::destroy);
        route.get("/api/stopwatch/export.xlsx", timers::export_stopwatch_xlsx);
        route.get("/api/is-session-valid", users::is_session_valid);
        route.get("/api/user", users::get_user);
        route.get("/api/web-colors", users::get_web_colors);
        route.post("/api/web-colors", users::set_web_colors);
        route.get("/api/update", users::get_update);
        route.get("/api/refresh-token", users::refresh_token);
        route.get("/api/ws-token", users::update_ws_token);
        route.get("/api/push/config", push::get_config);
        route.post("/api/push/subscription", push::subscribe);
        route.delete("/api/push/subscription", push::unsubscribe);
        route
            .put("/api/edit-user/{email}", users::edit_user)
            .middleware(Throttle::per_minute(10).bucket("edit-user"));
        route.get("/audio-resources/resource_list.json", assets::audio_resource_list);
        route.get("/audio-resources/{filename}", assets::audio_resource);
        route
            .post("/api/admin", admin::login)
            .middleware(Throttle::per_minute(10).bucket("admin-login"));
    });

    route.middleware(require_admin).group(|route| {
        route.get("/admin/users", admin::get_users);
        route.put("/admin/user/{id}", admin::edit_user_state);
        route.delete("/admin/user/{id}", admin::remove_user);
        route.get("/admin/quotas", admin::get_quotas);
        route.post("/admin/quotas", admin::set_quotas);
    });

    route.middleware(require_owner).group(|route| {
        route.get("/admin/owner-settings", admin::get_owner_settings);
        route.post("/admin/owner-settings", admin::set_owner_settings);
        route.get("/admin/push-status", admin::push_status);
        route.get("/admin/reliability-status", admin::reliability_status);
    });

    route.fallback(not_found);
}
