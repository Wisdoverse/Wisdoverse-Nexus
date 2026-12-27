//! API Handlers for Wisdoverse Nexus Gateway

use axum::{
    http::StatusCode,
    response::{IntoResponse, Response},
    Json,
};

pub mod ai;
pub mod gdpr;

pub(crate) fn error_response(status: StatusCode, code: &str, error: &str) -> Response {
    #[derive(serde::Serialize)]
    struct ErrorBody<'a> {
        error: &'a str,
        code: &'a str,
    }

    (status, Json(ErrorBody { error, code })).into_response()
}
