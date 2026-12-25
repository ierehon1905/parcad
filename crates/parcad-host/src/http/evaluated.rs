//! The two routes that answer with a mesh.

use super::{blocking, Failed};
use crate::{routes, service};
use axum::extract::Path;
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct EvaluateRequest {
    pub(super) graph: serde_json::Value,
    /// Reply once the part is meshed, leaving the rest to `/api/measure`.
    #[serde(default)]
    pub(super) measure_later: bool,
    /// Nothing of this part is on screen yet, so its drawing may take `service::patience_of_a_window`.
    #[serde(default)]
    pub(super) first_draw: bool,
    /// The name this window asks `/api/arriving` for the part's bodies by, while they are built.
    #[serde(default)]
    pub(super) arriving: Option<String>,
}

/// The bodies drawn so far of an evaluation still under way, after the first `seen`.
pub(super) async fn arriving(Path((name, seen)): Path<(String, usize)>) -> Response {
    let drawn = service::arriving::next(&name, seen).await.into_iter().map(Ok::<_, std::convert::Infallible>);
    ([(header::CONTENT_TYPE, crate::meshed::CONTENT_TYPE)], axum::body::Body::from_stream(tokio_stream::iter(drawn))).into_response()
}

pub(super) async fn evaluate(headers: HeaderMap, Json(request): Json<EvaluateRequest>) -> Result<Response, Failed> {
    let doc = service::parse_graph(request.graph).map_err(Failed)?;
    meshed(headers, move || {
        if request.measure_later {
            let budget = request.first_draw.then(service::patience_of_a_window);
            service::arriving::watched(request.arriving, || service::evaluate_first(&doc, budget))
        } else {
            service::evaluate(&doc, None)
        }
    })
    .await
}

/// An evaluation as the caller reads it: its mesh as arrays where they are asked for, all of it as JSON otherwise.
async fn meshed(
    headers: HeaderMap,
    evaluated: impl FnOnce() -> Result<service::Evaluated, String> + Send + 'static,
) -> Result<Response, Failed> {
    let accepts = headers.get(header::ACCEPT).and_then(|v| v.to_str().ok());
    if accepts.is_some_and(|v| v.contains(crate::meshed::CONTENT_TYPE)) {
        let bytes = blocking(move || crate::meshed::pack(evaluated()?)).await?;
        return Ok(([(header::CONTENT_TYPE, crate::meshed::CONTENT_TYPE)], bytes).into_response());
    }
    Ok(Json(blocking(evaluated).await?).into_response())
}

pub(super) async fn build_project(headers: HeaderMap, Path(name): Path<String>) -> Result<Response, Failed> {
    meshed(headers, move || routes::build_project(&name)).await
}
