macro_rules! require_session {
    ($request:expr) => {
        match crate::http::middleware::session_context($request) {
            Some(context) => context,
            None => return crate::http::response::message(401, "Unauthorized"),
        }
    };
    ($request:expr, $on_fail:block) => {
        match crate::http::middleware::session_context($request) {
            Some(context) => context,
            None => {
                $on_fail
                return crate::http::response::message(401, "Unauthorized");
            }
        }
    };
}

macro_rules! require_admin {
    ($request:expr) => {
        match crate::http::middleware::admin_context($request) {
            Some(context) => context,
            None => return crate::http::response::message(401, "Unauthorized"),
        }
    };
}

macro_rules! require_owner {
    ($request:expr) => {{
        let context = require_admin!($request);
        if !context.user.owner {
            return crate::http::response::message(401, "Unauthorized");
        }
    }};
}

macro_rules! parse_body_or_400 {
    ($ty:ty, $request:expr) => {
        match crate::http::response::parse_body::<$ty>($request) {
            Ok(value) => value,
            Err(_) => return crate::http::response::message(400, "Bad request"),
        }
    };
    ($ty:ty, $request:expr, $on_fail:block) => {
        match crate::http::response::parse_body::<$ty>($request) {
            Ok(value) => value,
            Err(_) => {
                $on_fail
                return crate::http::response::message(400, "Bad request");
            }
        }
    };
}

pub(super) use parse_body_or_400;
pub(super) use require_admin;
pub(super) use require_owner;
pub(super) use require_session;
