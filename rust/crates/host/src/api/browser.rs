use super::*;
use axum::http::{HeaderMap, HeaderValue, Method};

fn is_browser(state: &ApiState, headers: &HeaderMap, method: &Method) -> bool {
    headers.get_all("x-tapmypc-browser").iter().count() == 1
        && headers.get("x-tapmypc-browser").is_some_and(|v| v == "1")
        && (*method == Method::GET
            || headers
                .get("origin")
                .is_some_and(|v| v == format!("https://{}", state.authority).as_str()))
}
pub(super) fn credential(state: &ApiState, request: &Request) -> Option<String> {
    if !is_browser(state, request.headers(), request.method()) {
        return None;
    }
    let cookie_name = state.cookie_name();
    let mut matches = request
        .headers()
        .get_all("cookie")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| s.split(';'))
        .filter_map(|s| s.trim().split_once('='))
        .filter(|(key, _)| *key == cookie_name)
        .map(|(_, value)| value.to_owned());
    let value = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    Some(value)
}
fn saved(state: &ApiState, token: &str) -> Response {
    let mut response = Json(serde_json::json!({"paired":true})).into_response();
    if let Ok(value) = HeaderValue::from_str(&format!(
        "{}={token}; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000",
        state.cookie_name()
    )) {
        response.headers_mut().insert("set-cookie", value);
    }
    response
}
pub(super) fn routes() -> Router<Arc<ApiState>> {
    Router::new()
        .route("/api/v1/browser/pair", post(pair))
        .route(
            "/api/v1/browser/session",
            get(session).post(migrate).delete(forget),
        )
}
async fn session() -> Json<serde_json::Value> {
    Json(serde_json::json!({"paired":true}))
}
async fn pair(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    body: Result<Json<ManualPair>, JsonRejection>,
) -> Response {
    if !is_browser(&state, &headers, &Method::POST) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Json(body) = match body {
        Ok(body) => body,
        Err(error) => return invalid_body(error),
    };
    // Reuse the common error response without returning the successful token body.
    match state
        .credential
        .redeem(
            body.code.unwrap_or_default(),
            body.name.unwrap_or_default(),
            false,
        )
        .await
    {
        Ok(token) => saved(&state, &token),
        Err(error) => pairing_error(error),
    }
}
async fn migrate(State(state): State<Arc<ApiState>>, headers: HeaderMap) -> Response {
    if !is_browser(&state, &headers, &Method::POST) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(token) = headers
        .get("authorization")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "))
    else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    saved(&state, token)
}
async fn forget(State(state): State<Arc<ApiState>>, headers: HeaderMap) -> Response {
    if !is_browser(&state, &headers, &Method::DELETE) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut response = Json(serde_json::json!({"forgotten":true})).into_response();
    response.headers_mut().insert(
        "set-cookie",
        HeaderValue::from_str(&format!(
            "{}=; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=0",
            state.cookie_name()
        ))
        .expect("validated cookie name"),
    );
    response
}
