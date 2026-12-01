//! Verify startup configuration in isolated processes, without mutating global test env.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn startup_command() -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_nexis-gateway"));
    command
        .env("NEXIS_ENV", "production")
        .env("NEXIS_BIND_ADDR", "127.0.0.1:0")
        .env("RUST_LOG", "error")
        .env("JWT_SECRET", "synthetic-startup-probe-test-key")
        .env_remove("NEXIS_AGENT_ENABLED")
        .env_remove("NEXIS_ROOM_STORAGE")
        .env_remove("NEXIS_DATABASE_URL")
        .env_remove("NEXIS_ENCRYPTION_KEY")
        .env_remove("NEXIS_ENCRYPTION_ENABLED")
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    command
}

fn startup_rejection(command: &mut Command) -> String {
    let mut child = command.spawn().expect("gateway binary starts");
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().expect("gateway exit status").is_none() {
        if Instant::now() >= deadline {
            child.kill().expect("terminate misconfigured gateway");
            child.wait().expect("reap misconfigured gateway");
            panic!("gateway accepted invalid startup configuration");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().expect("startup diagnostic");
    assert!(!output.status.success());
    String::from_utf8(output.stderr).expect("startup diagnostic is UTF-8")
}

#[test]
fn production_without_a_secret_fails_before_serving() {
    let error = startup_rejection(startup_command().env_remove("JWT_SECRET"));
    assert!(error.contains("JWT_SECRET is required"));
}

#[test]
fn production_with_a_blank_secret_fails_before_serving() {
    let error = startup_rejection(startup_command().env("JWT_SECRET", " \t "));
    assert!(error.contains("JWT_SECRET is required"));
}

#[test]
fn invalid_room_storage_fails_before_serving() {
    let error = startup_rejection(startup_command().env("NEXIS_ROOM_STORAGE", "unrecognized"));
    assert!(error.contains("NEXIS_ROOM_STORAGE must be memory or postgres"));
}

#[cfg(not(feature = "persistence-sqlx"))]
#[test]
fn postgres_storage_without_compiled_support_fails_before_serving() {
    let error = startup_rejection(startup_command().env("NEXIS_ROOM_STORAGE", "postgres"));
    assert!(error.contains("requires the persistence-sqlx feature"));
}

#[cfg(all(feature = "persistence-sqlx", feature = "multi-tenant"))]
#[test]
fn postgres_storage_with_multi_tenant_fails_before_serving() {
    let error = startup_rejection(startup_command().env("NEXIS_ROOM_STORAGE", "postgres"));
    assert!(error.contains("requires the single-tenant gateway"));
}

#[cfg(all(feature = "persistence-sqlx", not(feature = "multi-tenant")))]
#[test]
fn postgres_storage_without_database_url_fails_before_serving() {
    let error = startup_rejection(startup_command().env("NEXIS_ROOM_STORAGE", "postgres"));
    assert!(error.contains("NEXIS_DATABASE_URL is required"));
}

#[cfg(all(feature = "persistence-sqlx", not(feature = "multi-tenant")))]
#[test]
fn postgres_storage_rejects_configured_encryption() {
    for (name, value) in [
        ("NEXIS_ENCRYPTION_KEY", "synthetic-encryption-test-key"),
        ("NEXIS_ENCRYPTION_ENABLED", "true"),
    ] {
        let error = startup_rejection(
            startup_command()
                .env("NEXIS_ROOM_STORAGE", "postgres")
                .env("NEXIS_DATABASE_URL", "postgres://example.com/nexis")
                .env(name, value),
        );
        assert!(error.contains(name));
        assert!(!error.contains("synthetic-encryption-test-key"));
    }
}

#[cfg(all(feature = "persistence-sqlx", not(feature = "multi-tenant")))]
#[test]
fn postgres_storage_rejects_an_unrelated_database_scheme() {
    let error = startup_rejection(
        startup_command()
            .env("NEXIS_ROOM_STORAGE", "postgres")
            .env("NEXIS_DATABASE_URL", "https://example.com/nexis"),
    );
    assert!(error.contains("must use the postgres or postgresql scheme"));
}

#[cfg(all(feature = "persistence-sqlx", not(feature = "multi-tenant")))]
#[test]
fn invalid_postgres_url_fails_without_leaking_credentials() {
    let error = startup_rejection(startup_command().env("NEXIS_ROOM_STORAGE", "postgres").env(
        "NEXIS_DATABASE_URL",
        "postgres://nexis:synthetic-url-test-secret@[::1/nexis",
    ));
    assert!(error.contains("could not connect to PostgreSQL room storage"));
    assert!(!error.contains("synthetic-url-test-secret"));
}

#[tokio::test]
async fn health_and_ready_probes_work_with_production_https_redirect_enabled() {
    let reserved = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = reserved.local_addr().unwrap();
    drop(reserved);
    let mut child = startup_command()
        .env("NEXIS_BIND_ADDR", addr.to_string())
        .env("NEXIS_DATABASE_URL", "ignored-in-default-memory-mode")
        .env("NEXIS_HTTPS_REDIRECT_ENABLED", "true")
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_millis(500))
        .build()
        .unwrap();
    let mut result = None;
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(response) = client.get(format!("http://{addr}/health")).send().await {
            result = Some(response);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let ready_probe = client.get(format!("http://{addr}/ready")).send().await;
    // Always reap the child before asserting, including startup/probe failures.
    child.kill().unwrap();
    child.wait().unwrap();
    let response = result.expect("gateway health probe becomes reachable");
    assert_eq!(response.status(), reqwest::StatusCode::OK);
    assert_eq!(response.text().await.unwrap(), "OK");
    assert_eq!(ready_probe.unwrap().status(), reqwest::StatusCode::OK);
}
