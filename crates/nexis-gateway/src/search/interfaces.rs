//! HTTP interfaces for search use cases.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::auth::AuthenticatedUser;
use crate::handlers::error_response;

use super::application::{
    SearchApplication, SearchApplicationError, SearchMessagesQuery, SearchMessagesResult,
};
use super::service::SearchError;

/// State required by the search HTTP interface.
pub trait SearchInterfaceState: Clone + Send + Sync + 'static {
    fn search_application(&self) -> Option<&SearchApplication>;
}

#[derive(Debug, Clone, Deserialize)]
struct SearchQueryParams {
    q: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    min_score: Option<f32>,
    #[serde(default)]
    room_id: Option<Uuid>,
}

#[derive(Debug, Clone, Deserialize)]
struct SearchApiRequest {
    query: String,
    #[serde(default = "default_limit")]
    limit: usize,
    #[serde(default)]
    min_score: Option<f32>,
    #[serde(default)]
    room_id: Option<Uuid>,
}

fn default_limit() -> usize {
    10
}

#[derive(Debug, Clone, Serialize)]
struct SearchApiResponse {
    query: String,
    results: Vec<SearchResultItem>,
    total: usize,
}

#[derive(Debug, Clone, Serialize)]
struct SearchResultItem {
    id: Uuid,
    score: f32,
    content: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    room_id: Option<Uuid>,
}

const INVALID_QUERY: &str = "INVALID_QUERY";

/// Build search routes.
pub fn routes<S>() -> Router<S>
where
    S: SearchInterfaceState,
{
    Router::new().route(
        "/v1/search",
        get(search_messages_get::<S>).post(search_messages::<S>),
    )
}

fn search_api_response(response: SearchMessagesResult) -> SearchApiResponse {
    let results = response
        .results
        .into_iter()
        .map(|result| SearchResultItem {
            id: result.id,
            score: result.score,
            content: result.content,
            room_id: result.room_id,
        })
        .collect();

    SearchApiResponse {
        query: response.query,
        results,
        total: response.total,
    }
}

#[tracing::instrument(
    name = "gateway.search_messages.post",
    skip(state, _user, payload),
    fields(limit = payload.limit)
)]
async fn search_messages<S>(
    State(state): State<S>,
    _user: AuthenticatedUser,
    Json(payload): Json<SearchApiRequest>,
) -> Response
where
    S: SearchInterfaceState,
{
    execute_search(
        state.search_application(),
        SearchMessagesQuery {
            query: payload.query,
            limit: payload.limit,
            min_score: payload.min_score,
            room_id: payload.room_id,
        },
        "Query cannot be empty",
    )
    .await
}

#[tracing::instrument(
    name = "gateway.search_messages.get",
    skip(state, _user, params),
    fields(limit = params.limit)
)]
async fn search_messages_get<S>(
    State(state): State<S>,
    _user: AuthenticatedUser,
    Query(params): Query<SearchQueryParams>,
) -> Response
where
    S: SearchInterfaceState,
{
    execute_search(
        state.search_application(),
        SearchMessagesQuery {
            query: params.q,
            limit: params.limit,
            min_score: params.min_score,
            room_id: params.room_id,
        },
        "Query parameter 'q' is required",
    )
    .await
}

async fn execute_search(
    application: Option<&SearchApplication>,
    query: SearchMessagesQuery,
    empty_query_message: &str,
) -> Response {
    let Some(application) = application else {
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "SEARCH_UNAVAILABLE",
            "Search service not configured",
        );
    };

    match application.search_messages(query).await {
        Ok(response) => Json(search_api_response(response)).into_response(),
        Err(SearchApplicationError::InvalidQuery) => {
            error_response(StatusCode::BAD_REQUEST, INVALID_QUERY, empty_query_message)
        }
        Err(SearchApplicationError::Search(error)) => {
            tracing::error!("Search error: {}", error);
            match error {
                SearchError::InvalidQuery(_) => error_response(
                    StatusCode::BAD_REQUEST,
                    INVALID_QUERY,
                    "Invalid search query",
                ),
                SearchError::EmbeddingError(_) | SearchError::VectorError(_) => error_response(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "INTERNAL_ERROR",
                    "An internal error occurred. Please try again later.",
                ),
            }
        }
    }
}
