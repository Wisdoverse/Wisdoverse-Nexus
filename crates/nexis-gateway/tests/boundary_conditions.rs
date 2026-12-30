#[path = "common/http.rs"]
mod http;
#[path = "common/rooms.rs"]
pub mod rooms;

#[cfg(not(feature = "multi-tenant"))]
use std::collections::HashSet;
use std::sync::Arc;

use http::{auth_header, json_body, send};
use nexis_gateway::{
    build_routes, router::build_routes_with_search, search::SearchError, SearchRequest,
    SearchResponse, SearchService,
};
use rooms::json_request;
#[cfg(not(feature = "multi-tenant"))]
use rooms::{create_room, get_room, send_message};
use serde_json::json;
use uuid::Uuid;

const SUBJECT: &str = "boundary-user";
#[cfg(not(feature = "multi-tenant"))]
const TOPIC: &str = "boundary-tests";

struct TestSearch;

#[async_trait::async_trait]
impl SearchService for TestSearch {
    async fn search(&self, req: SearchRequest) -> Result<SearchResponse, SearchError> {
        assert_eq!(req.limit, Some(10));
        match req.query.as_str() {
            "invalid" => Err(SearchError::InvalidQuery(req.query)),
            "embedding" => Err(SearchError::EmbeddingError(req.query)),
            "vector" => Err(SearchError::VectorError(req.query)),
            _ => Ok(SearchResponse::new(req.query, vec![])),
        }
    }

    async fn search_in_room(
        &self,
        _: &str,
        _: Uuid,
        _: usize,
    ) -> Result<SearchResponse, SearchError> {
        unreachable!()
    }
}

#[tokio::test]
async fn search_get_and_post_preserve_their_http_contracts() {
    let auth = auth_header(SUBJECT);
    let configured = build_routes_with_search(Arc::new(TestSearch));
    let disabled = build_routes();
    let internal = "An internal error occurred. Please try again later.";
    for (query, status, code, error) in [
        ("synthetic", 200, "", ""),
        ("", 400, "INVALID_QUERY", "Query cannot be empty"),
        ("invalid", 400, "INVALID_QUERY", "Invalid search query"),
        ("embedding", 500, "INTERNAL_ERROR", internal),
        ("vector", 500, "INTERNAL_ERROR", internal),
    ] {
        for method in ["GET", "POST"] {
            let request = || match method {
                "GET" => json_request(method, &format!("/v1/search?q={query}"), &auth, ""),
                _ => json_request(
                    method,
                    "/v1/search",
                    &auth,
                    json!({"query":query}).to_string(),
                ),
            };
            let expected = match (method, query) {
                (_, "synthetic") => json!({"query":query, "results":[], "total":0}),
                ("GET", "") => json!({"error":"Query parameter 'q' is required", "code":code}),
                _ => json!({"error":error, "code":code}),
            };
            assert_eq!(
                json_body(send(&configured, request(), status).await).await,
                expected
            );
            assert_eq!(
                json_body(send(&disabled, request(), 503).await).await,
                json!({"error":"Search service not configured", "code":"SEARCH_UNAVAILABLE"})
            );
        }
    }
}

#[cfg(not(feature = "multi-tenant"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_room_creates_return_distinct_ids() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let requests = (0..10)
        .map(|index| {
            let (app, auth) = (app.clone(), auth.clone());
            tokio::spawn(async move {
                create_room(&app, &auth, &format!("boundary-room-{index}"), TOPIC).await
            })
        })
        .collect::<Vec<_>>();

    let mut ids = HashSet::new();
    for request in requests {
        assert!(ids.insert(request.await.expect("room creation task")));
    }
    assert_eq!(ids.len(), 10);
}

#[cfg(not(feature = "multi-tenant"))]
#[tokio::test]
async fn rejects_oversized_messages() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    let oversized_text = "x".repeat(32 * 1024 + 1);
    send_message(&app, &auth, &room_id, SUBJECT, &oversized_text, 400).await;
}

#[cfg(not(feature = "multi-tenant"))]
#[tokio::test]
async fn supports_concurrent_message_writes() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    let workers = (0..64usize)
        .map(|idx| {
            let (app, auth, room_id) = (app.clone(), auth.clone(), room_id.clone());
            tokio::spawn(async move {
                send_message(
                    &app,
                    &auth,
                    &room_id,
                    &format!("sender-{idx}"),
                    &format!("msg-{idx}"),
                    201,
                )
                .await;
            })
        })
        .collect::<Vec<_>>();

    for worker in workers {
        worker.await.expect("worker should join");
    }

    let room_payload = get_room(&app, &auth, &room_id).await;
    assert_eq!(
        room_payload["messages"].as_array().map(|v| v.len()),
        Some(64)
    );
}

#[cfg(not(feature = "multi-tenant"))]
#[tokio::test]
async fn recovers_after_bad_request_and_accepts_next_message() {
    let app = build_routes();
    let auth = auth_header(SUBJECT);
    let room_id = create_room(&app, &auth, "boundary-room", TOPIC).await;

    send_message(&app, &auth, &room_id, SUBJECT, "", 400).await;
    send_message(&app, &auth, &room_id, SUBJECT, "after-error", 201).await;
}
