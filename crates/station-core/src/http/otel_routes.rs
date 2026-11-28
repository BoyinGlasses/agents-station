use crate::http::AppState;
use crate::http::guard::{OptionalPeer, ViaTunnel, enforce_hook_loopback};
use crate::state::sessions::now_ms;
use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use flate2::read::GzDecoder;
use serde_json::{Value, json};
use std::io::Read;
use std::sync::Arc;

const MAX_OTLP_COMPRESSED_BYTES: usize = 4 * 1024 * 1024;
const MAX_OTLP_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;

fn decode_otlp_json(headers: &HeaderMap, body: Bytes) -> Result<Value, Response> {
    if let Some(ct) = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        && ct.to_ascii_lowercase().contains("protobuf")
    {
        return Err((
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Json(json!({
                "error": "Protobuf OTLP is not supported; set OTEL_EXPORTER_OTLP_PROTOCOL=http/json"
            })),
        )
            .into_response());
    }
    if body.len() > MAX_OTLP_COMPRESSED_BYTES {
        return Err(StatusCode::PAYLOAD_TOO_LARGE.into_response());
    }
    let is_gzip = headers
        .get(axum::http::header::CONTENT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.to_ascii_lowercase().contains("gzip"));
    let json_bytes = if is_gzip {
        let mut decoder = GzDecoder::new(&body[..]).take((MAX_OTLP_DECOMPRESSED_BYTES + 1) as u64);
        let mut out = Vec::new();
        if decoder.read_to_end(&mut out).is_err() {
            return Err(StatusCode::BAD_REQUEST.into_response());
        }
        if out.len() > MAX_OTLP_DECOMPRESSED_BYTES {
            return Err(StatusCode::PAYLOAD_TOO_LARGE.into_response());
        }
        out
    } else {
        body.to_vec()
    };
    serde_json::from_slice::<Value>(&json_bytes)
        .map_err(|_| StatusCode::BAD_REQUEST.into_response())
}

fn sync_session_cwds_to_otel(state: &AppState) {
    let cwds: Vec<(String, String)> = {
        let office = state.office.lock().unwrap_or_else(|e| e.into_inner());
        office
            .sessions
            .iter()
            .filter(|(_, s)| !s.cwd.is_empty())
            .map(|(id, s)| (id.clone(), s.cwd.clone()))
            .collect()
    };
    if !cwds.is_empty() {
        let mut otel = state.otel.lock().unwrap_or_else(|e| e.into_inner());
        for (sid, cwd) in cwds {
            otel.set_session_cwd(&sid, &cwd);
        }
    }
}

pub async fn post_metrics(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OptionalPeer(peer): OptionalPeer,
    ViaTunnel(via_tunnel): ViaTunnel,
    body: Bytes,
) -> Response {
    if let Err(code) = enforce_hook_loopback(peer, via_tunnel, &headers) {
        return code.into_response();
    }
    let parsed = match decode_otlp_json(&headers, body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if parsed.get("resourceMetrics").is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    sync_session_cwds_to_otel(&state);
    {
        let mut otel = state.otel.lock().unwrap_or_else(|e| e.into_inner());
        let ts = now_ms();
        let _ = otel.ingest_metrics(&parsed, ts);
        otel.prune_old(ts);
    }
    Json(json!({})).into_response()
}

pub async fn post_logs(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    OptionalPeer(peer): OptionalPeer,
    ViaTunnel(via_tunnel): ViaTunnel,
    body: Bytes,
) -> Response {
    if let Err(code) = enforce_hook_loopback(peer, via_tunnel, &headers) {
        return code.into_response();
    }
    let parsed = match decode_otlp_json(&headers, body) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    if parsed.get("resourceLogs").is_none() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    sync_session_cwds_to_otel(&state);
    {
        let mut otel = state.otel.lock().unwrap_or_else(|e| e.into_inner());
        let ts = now_ms();
        let _ = otel.ingest_logs(&parsed, ts);
        otel.prune_old(ts);
    }
    Json(json!({})).into_response()
}

#[cfg(test)]
mod tests {
    use crate::http::{AppState, build_router};
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::json;
    use std::sync::Arc;
    use tower::ServiceExt;

    #[tokio::test]
    async fn otel_routes_recover_from_poisoned_mutex() {
        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = state.otel.lock().unwrap();
            panic!("poison otel");
        }));

        let app = build_router(state);
        let req_m = Request::builder()
            .method("POST")
            .uri("/v1/metrics")
            .header("host", "127.0.0.1:4310")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "resourceMetrics": [] }).to_string()))
            .unwrap();
        assert_eq!(app.clone().oneshot(req_m).await.unwrap().status(), StatusCode::OK);

        let req_l = Request::builder()
            .method("POST")
            .uri("/v1/logs")
            .header("host", "127.0.0.1:4310")
            .header("content-type", "application/json")
            .body(Body::from(json!({ "resourceLogs": [] }).to_string()))
            .unwrap();
        assert_eq!(app.oneshot(req_l).await.unwrap().status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn otel_gzip_and_protobuf_415_and_burn_resolves_project_cwd() {
        use axum::body::to_bytes;
        use flate2::Compression;
        use flate2::write::GzEncoder;
        use std::io::Write;

        let dir = tempfile::tempdir().unwrap();
        let state = Arc::new(AppState::new(dir.path().to_path_buf(), None).unwrap());
        // Register session with real project cwd
        state.office.lock().unwrap().ingest_raw_event(json!({
            "session_id": "s-otel-proj",
            "hook_event_name": "SessionStart",
            "cwd": "D:/work/my-cool-app"
        }));
        let app = build_router(Arc::clone(&state));

        // 1. Protobuf returns 415 with OTEL_EXPORTER_OTLP_PROTOCOL=http/json guidance
        let pb_req = Request::builder()
            .method("POST")
            .uri("/v1/metrics")
            .header("host", "127.0.0.1:4310")
            .header("content-type", "application/x-protobuf")
            .body(Body::from(vec![0x0a, 0x01, 0x00]))
            .unwrap();
        let pb_resp = app.clone().oneshot(pb_req).await.unwrap();
        assert_eq!(pb_resp.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        let pb_txt = String::from_utf8(to_bytes(pb_resp.into_body(), 8192).await.unwrap().to_vec()).unwrap();
        assert!(pb_txt.contains("OTEL_EXPORTER_OTLP_PROTOCOL=http/json"));

        // 2. Gzipped OTLP metrics payload succeeds with {} and attributes project cwd in /api/burn
        let payload = json!({
            "resourceMetrics": [{
                "resource": { "attributes": [{ "key": "session.id", "value": { "stringValue": "s-otel-proj" } }] },
                "scopeMetrics": [{
                    "metrics": [{
                        "name": "claude_code.cost.usage",
                        "sum": {
                            "aggregationTemporality": 1,
                            "dataPoints": [{
                                "asDouble": 1.25,
                                "attributes": [{ "key": "model", "value": { "stringValue": "claude-sonnet-4-6" } }]
                            }]
                        }
                    }]
                }]
            }]
        })
        .to_string();
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(payload.as_bytes()).unwrap();
        let compressed = gz.finish().unwrap();

        let gz_req = Request::builder()
            .method("POST")
            .uri("/v1/metrics")
            .header("host", "127.0.0.1:4310")
            .header("content-type", "application/json")
            .header("content-encoding", "gzip")
            .body(Body::from(compressed))
            .unwrap();
        let gz_resp = app.clone().oneshot(gz_req).await.unwrap();
        assert_eq!(gz_resp.status(), StatusCode::OK);
        let gz_body: serde_json::Value =
            serde_json::from_slice(&to_bytes(gz_resp.into_body(), 8192).await.unwrap()).unwrap();
        assert_eq!(gz_body, json!({}));

        let burn_resp = app
            .oneshot(
                Request::builder()
                    .uri("/api/burn?range=today")
                    .header("host", "127.0.0.1:4310")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let burn: serde_json::Value =
            serde_json::from_slice(&to_bytes(burn_resp.into_body(), 65536).await.unwrap()).unwrap();
        assert!(burn["days"].is_array(), "burn days must be Vec<String>, got {}", burn["days"]);
        let projs = burn["projects"].as_array().expect("projects array");
        assert!(
            projs
                .iter()
                .any(|p| p["cwd"].as_str().unwrap_or("").contains("my-cool-app")),
            "burn must attribute spend to project cwd, got {projs:?}"
        );
    }
}
