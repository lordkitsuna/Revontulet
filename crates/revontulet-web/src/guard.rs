//! What every request passes before anything else.

use std::net::IpAddr;
use std::time::Duration;

use axum::extract::ConnectInfo;
use axum::extract::Request;
use axum::extract::State;
use axum::http::HeaderMap;
use axum::http::HeaderValue;
use axum::http::Method;
use axum::http::StatusCode;
use axum::http::header;
use axum::http::uri::Authority;
use axum::middleware::Next;
use axum::response::IntoResponse;
use axum::response::Redirect;
use axum::response::Response;
use tokio::time;

use crate::connections::Peer;
use crate::state::Shared;

pub(crate) const COOKIE: &str = "revontulet";

/// Only what this server sends may run or show. Styles of single elements say where boxes are.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
                      style-src-attr 'unsafe-inline'; img-src 'self' blob:; connect-src 'self'; \
                      form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// How long a request may take. Pictures of slow filters take minutes.
const TIME: Duration = Duration::from_secs(10 * 60);

/// The same for those who are not let in yet.
const LOGIN_TIME: Duration = Duration::from_secs(30);

pub(crate) async fn guard(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let mut response = match refusal(&state, &request) {
        Some(refusal) => refusal,
        None => {
            let limit = if request.uri().path() == "/login" {
                LOGIN_TIME
            } else {
                TIME
            };
            let peer = request.extensions().get::<ConnectInfo<Peer>>();
            let deadline = peer.map(|ConnectInfo(peer)| peer.deadline.clone());
            if let Some(deadline) = &deadline {
                deadline.begin(limit);
            }
            let answer = time::timeout(limit, next.run(request)).await;
            if let Some(deadline) = &deadline {
                deadline.end();
            }
            let late = (StatusCode::GATEWAY_TIMEOUT, "that took too long");
            answer.unwrap_or_else(|_| late.into_response())
        }
    };
    let headers = response.headers_mut();
    for (name, value) in [
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "same-origin"),
        (header::CACHE_CONTROL, "no-store"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

fn refusal(state: &Shared, request: &Request) -> Option<Response> {
    let headers = request.headers();
    let Some(host) = host(headers) else {
        return Some((StatusCode::BAD_REQUEST, "no host").into_response());
    };
    // Another site can lead its own name to this machine, and would then count as this page.
    if state.password.is_none() && !is_this_machine(&host) {
        let text = "without a password, this page is only at localhost";
        return Some((StatusCode::FORBIDDEN, text).into_response());
    }
    let is_reading = matches!(*request.method(), Method::GET | Method::HEAD);
    if !is_reading && !is_from_here(headers, &host) {
        return Some((StatusCode::FORBIDDEN, "that came from another site").into_response());
    }
    let path = request.uri().path();
    let is_open = ["/login", "/style.css", "/icon.svg"].contains(&path);
    if is_open || is_let_in(state, headers) {
        return None;
    }
    Some(if is_reading && path == "/" {
        Redirect::to("/login").into_response()
    } else {
        (StatusCode::UNAUTHORIZED, "log in again").into_response()
    })
}

fn host(headers: &HeaderMap) -> Option<Authority> {
    headers.get(header::HOST)?.to_str().ok()?.parse().ok()
}

fn is_this_machine(host: &Authority) -> bool {
    let name = host.host();
    let address = name
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>();
    name.eq_ignore_ascii_case("localhost") || address.is_ok_and(|address| address.is_loopback())
}

/// Whether a page of this server sent it. All browsers say where such a request comes from.
fn is_from_here(headers: &HeaderMap, host: &Authority) -> bool {
    let origin = headers
        .get(header::ORIGIN)
        .and_then(|origin| origin.to_str().ok());
    let origin = origin.and_then(|origin| origin.split_once("://"));
    origin.is_some_and(|(_, origin)| origin.eq_ignore_ascii_case(host.as_str()))
}

fn is_let_in(state: &Shared, headers: &HeaderMap) -> bool {
    state.password.is_none() || key(headers).is_some_and(|key| state.sessions.is_open(key))
}

/// What the cookie of this page holds.
pub(crate) fn key(headers: &HeaderMap) -> Option<&str> {
    let cookies = headers.get_all(header::COOKIE).iter();
    let mut pairs = cookies
        .filter_map(|line| line.to_str().ok())
        .flat_map(|line| line.split(';'))
        .filter_map(|pair| pair.trim().split_once('='));
    pairs
        .find(|(name, _)| *name == COOKIE)
        .map(|(_, value)| value)
}
