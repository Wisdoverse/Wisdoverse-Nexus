use axum::{
    body::{to_bytes, Body},
    http::{header, Request},
    response::Response,
    Router,
};
use nexis_gateway::{
    build_routes,
    collaboration::{
        CollaborationRateLimitKey, CollaborationRateLimitPolicy, CollaborationRateLimitScope,
    },
    JwtConfig,
};
use serde_json::{json, Value};
use tower::ServiceExt;

const SUBJECT: &str = "collab-integration-user";
const START: &str = "2026-03-04T10:00:00Z";
const END: &str = "2026-03-04T11:00:00Z";

fn auth_header(subject: &str) -> String {
    let token = JwtConfig::cached()
        .generate_token(subject, "human")
        .unwrap();
    format!("Bearer {token}")
}

fn request(method: &str, path: &str, body: impl Into<Body>) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(format!("/v1/collaboration/{path}"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::AUTHORIZATION, auth_header(SUBJECT))
        .header("x-api-version", "1")
        .body(body.into())
        .unwrap()
}

async fn send(app: &Router, request: Request<Body>, status: u16) -> Response {
    let path = request.uri().clone();
    let response = app.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), status, "{path}");
    response
}

async fn json_body(response: Response) -> Value {
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn post(app: &Router, path: &str, body: Value, status: u16) -> Value {
    json_body(send(app, request("POST", path, body.to_string()), status).await).await
}

fn created_id<'a>(payload: &'a Value, field: &str, prefix: &str) -> &'a str {
    let id = payload[field].as_str().unwrap();
    let suffix = id.strip_prefix(prefix).unwrap();
    assert_eq!(
        suffix,
        uuid::Uuid::parse_str(suffix).unwrap().simple().to_string()
    );
    id
}

#[tokio::test]
async fn collaboration_document_request_response_cycle() {
    let app = build_routes();
    let created = post(
        &app,
        "documents",
        json!({"title": " Integration Doc "}),
        201,
    )
    .await;
    let document_id = created_id(&created, "document_id", "doc_");
    assert_eq!(
        created,
        json!({"document_id": document_id, "title": "Integration Doc"})
    );

    let synced = post(
        &app,
        &format!("documents/{document_id}/sync"),
        json!({"content": " Hello from integration test ", "document_id": "ignored"}),
        200,
    )
    .await;
    assert_eq!(
        synced,
        json!({"document_id": document_id, "content": "Hello from integration test"})
    );

    let mut get = request(
        "GET",
        &format!("documents/{document_id}/content"),
        Body::empty(),
    );
    get.headers_mut().remove(header::CONTENT_TYPE);
    let read = json_body(send(&app, get, 200).await).await;
    assert_eq!(read, json!({"document_id": document_id, "content": ""}));
}

#[tokio::test]
async fn collaboration_creates_meeting_rooms_tasks_and_calendar_events() {
    let app = build_routes();
    let cases = [
        (
            "meetings/rooms",
            json!({"name": " daily-sync ", "extra": true}),
            "room_id",
            "meeting_",
            json!({"name": "daily-sync"}),
        ),
        (
            "tasks",
            json!({"title": " Planning "}),
            "task_id",
            "task_",
            json!({"title": "Planning"}),
        ),
        (
            "calendar/events",
            json!({"title": " Retro ", "starts_at": "2016-12-31T23:59:60Z", "ends_at": "2017-01-01T01:00:00+01:00"}),
            "event_id",
            "event_",
            json!({"title": "Retro"}),
        ),
    ];

    for (path, body, field, prefix, mut expected) in cases {
        let response = post(&app, path, body, 201).await;
        expected[field] = json!(created_id(&response, field, prefix));
        assert_eq!(response, expected, "{path}");
    }
}

#[tokio::test]
async fn collaboration_returns_participant_assignment_completion_and_conflict_results() {
    let app = build_routes();
    let cases = [
        (
            "meetings/rooms/room_123/join",
            json!({"user_id": " user-123 ", "room_id": "ignored"}),
            json!({"room_id": "room_123", "user_id": "user-123"}),
        ),
        (
            "meetings/rooms/room_123/leave",
            json!({"user_id": "user-123"}),
            json!({"room_id": "room_123", "user_id": "user-123"}),
        ),
        (
            "tasks/task_123/assign",
            json!({"assignee_id": " user-123 ", "task_id": "ignored"}),
            json!({"task_id": "task_123", "assignee_id": "user-123"}),
        ),
        (
            "tasks/task_123/complete",
            Value::Null,
            json!({"task_id": "task_123", "status": "completed"}),
        ),
        (
            "calendar/conflicts",
            json!({"starts_at": START, "ends_at": END}),
            json!({"has_conflicts": false}),
        ),
    ];

    for (path, body, expected) in cases {
        assert_eq!(post(&app, path, body, 200).await, expected, "{path}");
    }
}

#[tokio::test]
async fn collaboration_checks_authentication_then_api_version_before_json() {
    let app = build_routes();
    let no_auth =
        json!({"code": "UNAUTHORIZED", "error": "Missing or invalid authorization token"});
    let bad_version = json!({"code": "INVALID_API_VERSION", "error": "X-API-Version header is required and must be set to '1'"});
    let cases = [
        (
            "tasks",
            r#"{"title":"No auth request"}"#,
            false,
            Some("1"),
            401,
            &no_auth,
        ),
        ("meetings/rooms", "{", false, None, 401, &no_auth),
        (
            "meetings/rooms",
            r#"{"name":"planning-room"}"#,
            true,
            Some("2"),
            400,
            &bad_version,
        ),
        (
            "meetings/rooms",
            r#"{"name":"planning-room"}"#,
            true,
            None,
            400,
            &bad_version,
        ),
        ("meetings/rooms", "{", true, Some("2"), 400, &bad_version),
    ];

    for (path, body, authenticated, version, status, expected) in cases {
        let mut request = request("POST", path, body);
        let headers = request.headers_mut();
        if !authenticated {
            headers.remove(header::AUTHORIZATION);
        }
        match version {
            Some(version) => {
                headers.insert("x-api-version", version.parse().unwrap());
            }
            None => {
                headers.remove("x-api-version");
            }
        }
        assert_eq!(
            &json_body(send(&app, request, status).await).await,
            expected
        );
    }
}

#[tokio::test]
async fn collaboration_keeps_axum_json_rejections() {
    let app = build_routes();
    let mut missing_type = request("POST", "meetings/rooms", r#"{"name":"planning-room"}"#);
    missing_type.headers_mut().remove(header::CONTENT_TYPE);

    let cases = [
        (
            missing_type,
            415,
            "Expected request with `Content-Type: application/json`",
        ),
        (
            request("POST", "meetings/rooms", "{"),
            400,
            "Failed to parse the request body as JSON",
        ),
        (
            request("POST", "meetings/rooms", "{}"),
            422,
            "missing field `name`",
        ),
        (
            request("POST", "tasks", r#"{"title":1}"#),
            422,
            "expected a string",
        ),
        (
            request("POST", "documents", r#"{"title":"a","title":"b"}"#),
            422,
            "duplicate field `title`",
        ),
        (
            request(
                "POST",
                "calendar/events",
                json!({"title": "Retro", "starts_at": "yesterday", "ends_at": END}).to_string(),
            ),
            422,
            "starts_at",
        ),
        (
            request(
                "POST",
                "calendar/conflicts",
                json!({"starts_at": START, "ends_at": 1}).to_string(),
            ),
            422,
            "ends_at",
        ),
        (
            request(
                "POST",
                "documents/doc_123/sync",
                json!({"content": "x".repeat(2 * 1024 * 1024)}).to_string(),
            ),
            413,
            "length limit exceeded",
        ),
    ];

    for (request, status, expected) in cases {
        let response = send(&app, request, status).await;
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/plain; charset=utf-8"
        );
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let body = std::str::from_utf8(&bytes).unwrap();
        assert!(body.contains(expected), "{body} should contain {expected}");
    }
}

#[tokio::test]
async fn collaboration_preserves_json_request_type_and_length_errors() {
    let app = build_routes();
    let cases = [
        ("meetings/rooms", "CreateMeetingRoomRequest", "1 element"),
        ("documents", "CreateDocumentRequest", "1 element"),
        ("tasks", "CreateTaskRequest", "1 element"),
        (
            "calendar/events",
            "CreateCalendarEventRequest",
            "3 elements",
        ),
        ("calendar/conflicts", "ConflictCheckRequest", "2 elements"),
    ];

    for (path, name, elements) in cases {
        for (body, detail) in [
            (
                "null",
                format!("invalid type: null, expected struct {name} at line 1 column 4"),
            ),
            (
                "[]",
                format!(
                    "invalid length 0, expected struct {name} with {elements} at line 1 column 2"
                ),
            ),
        ] {
            let response = send(&app, request("POST", path, body), 422).await;
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(
                std::str::from_utf8(&bytes).unwrap(),
                format!("Failed to deserialize the JSON body into the target type: {detail}"),
                "{path} with {body}",
            );
        }
    }
}

#[tokio::test]
async fn collaboration_returns_consistent_validation_errors_in_field_order() {
    let app = build_routes();
    let cases = [
        ("meetings/rooms", json!({"name": "   "}), "name is required"),
        (
            "meetings/rooms/room$bad/join",
            json!({"user_id": "user-123"}),
            "room_id contains invalid characters; allowed: a-z, A-Z, 0-9, _ and -",
        ),
        (
            "meetings/rooms/room$bad/join",
            json!({"user_id": " "}),
            "room_id contains invalid characters; allowed: a-z, A-Z, 0-9, _ and -",
        ),
        (
            "documents/doc$bad/sync",
            json!({"content": " "}),
            "document_id contains invalid characters; allowed: a-z, A-Z, 0-9, _ and -",
        ),
        (
            "tasks/task$bad/assign",
            json!({"assignee_id": " "}),
            "task_id contains invalid characters; allowed: a-z, A-Z, 0-9, _ and -",
        ),
        (
            "calendar/events",
            json!({"title": " ", "starts_at": END, "ends_at": START}),
            "title is required",
        ),
        (
            "calendar/events",
            json!({"title": "Retro", "starts_at": END, "ends_at": START}),
            "starts_at must be earlier than ends_at",
        ),
    ];

    for (path, body, error) in cases {
        assert_eq!(
            post(&app, path, body, 400).await,
            json!({"code": "BAD_REQUEST", "error": error}),
            "{path}"
        );
    }
}

#[tokio::test]
async fn collaboration_validates_limits_after_trimming() {
    let app = build_routes();
    let cases = [
        ("meetings/rooms", "name", "é".repeat(64), 128, 201),
        ("documents", "title", "x".repeat(200), 200, 201),
        (
            "tasks/task_123/assign",
            "assignee_id",
            "x".repeat(128),
            128,
            200,
        ),
        (
            "documents/doc_123/sync",
            "content",
            "x".repeat(100_000),
            100_000,
            200,
        ),
    ];

    for (path, field, value, limit, status) in cases {
        let accepted = post(&app, path, json!({ (field): format!(" {value} ") }), status).await;
        assert_eq!(accepted[field], value, "{path}");

        let rejected = post(&app, path, json!({ (field): format!("{value}x") }), 400).await;
        assert_eq!(
            rejected,
            json!({
                "code": "BAD_REQUEST",
                "error": format!("{field} exceeds maximum length of {limit} characters"),
            })
        );
    }

    let path = format!("tasks/{}/complete", "x".repeat(128));
    assert_eq!(
        post(&app, &path, Value::Null, 200).await["task_id"],
        "x".repeat(128)
    );
    let path = format!("tasks/{}/complete", "x".repeat(129));
    assert_eq!(
        post(&app, &path, Value::Null, 400).await,
        json!({
            "code": "BAD_REQUEST",
            "error": "task_id exceeds maximum length of 128 characters",
        })
    );
}

#[tokio::test]
async fn collaboration_routes_require_versioned_path() {
    let app = build_routes();
    let mut request = request("POST", "meetings/rooms", r#"{"name":"unversioned-path"}"#);
    *request.uri_mut() = "/collaboration/meetings/rooms".parse().unwrap();
    send(&app, request, 404).await;
}

#[tokio::test]
async fn collaboration_rate_limit_policy_tracks_subject_scope_threshold() {
    let app = build_routes();
    let policy = CollaborationRateLimitPolicy::new(2, 60).unwrap();
    let key = CollaborationRateLimitKey::new(CollaborationRateLimitScope::Tasks, SUBJECT).unwrap();

    for sequence in 1..=3 {
        post(
            &app,
            "tasks",
            json!({"title": format!("Rate Limited Task {sequence}")}),
            201,
        )
        .await;
        assert_eq!(
            policy.is_exceeded(sequence),
            sequence > 2,
            "scope {:?} subject {} should exceed on the third request",
            key.scope,
            key.subject
        );
    }

    let other_subject_key =
        CollaborationRateLimitKey::new(CollaborationRateLimitScope::Tasks, "second-user").unwrap();
    assert!(
        !policy.is_exceeded(1),
        "first request for {} should be allowed",
        other_subject_key.subject
    );

    let mut request = request("POST", "tasks", r#"{"title":"Other subject request"}"#);
    request.headers_mut().insert(
        header::AUTHORIZATION,
        auth_header(&other_subject_key.subject).parse().unwrap(),
    );
    send(&app, request, 201).await;
}
