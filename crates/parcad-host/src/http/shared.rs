//! Shared parts over HTTP: the public pages, open to anyone, and the owner's side of a link.

use super::*;
use crate::shared::{self, Found, Shares};
use crate::shared_page::{self, Build};

/// The pages' own files, by the name in their address, and where each is in the frontend's build.
const ASSETS: &[(&str, &str)] = &[
    ("shared.js", "shared.js"),
    ("shared.css", "shared.css"),
    ("geist.woff2", "fonts/geist.woff2"),
    ("favicon.svg", "favicon.svg"),
    ("favicon-96.png", "favicon-96.png"),
    ("apple-touch-icon.png", "apple-touch-icon.png"),
];

#[derive(Clone)]
struct Pages {
    shares: Arc<Shares>,
    assets: Arc<dyn Assets>,
    build: Build,
}

/// Open to anyone, and answered from the copies on disk alone: no script, no kernel and no account.
pub fn pages(shares: Arc<Shares>, assets: Arc<dyn Assets>) -> Router {
    let files: Vec<u8> = ["shared.js", "shared.css"].iter().filter_map(|name| assets.get(name)).flat_map(|asset| asset.bytes).collect();
    let build = Build(service::sha256_12(&files));
    Router::new()
        .route("/p/-/{name}", get(asset))
        .route("/p/{slug}", get(page))
        .route("/p/{slug}/{file}", get(file))
        .with_state(Pages { shares, assets, build })
}

/// The owner's side, behind the same bearer as the rest of `/api`.
pub fn routes<S: Clone + Send + Sync + 'static>() -> Router<S> {
    Router::new()
        .route("/api/shared/{*name}", get(link).post(change))
        .route("/api/copy-shared", post(copy))
}

async fn link(Path(name): Path<String>) -> Result<Response, Failed> {
    Ok(Json(blocking(move || shared::link(&name)).await?).into_response())
}

async fn change(Path(name): Path<String>, Json(request): Json<routes::ShareRequest>) -> Result<Response, Failed> {
    Ok(Json(blocking(move || routes::share(&name, &request)).await?).into_response())
}

#[derive(Deserialize)]
struct CopyRequest {
    link: String,
}

async fn copy(Json(request): Json<CopyRequest>) -> Result<Response, Failed> {
    let path = blocking(move || shared::copy(&request.link)).await?;
    Ok(Json(json!({ "name": path })).into_response())
}

/// Read again every time: a page that stopped being shared must not be answered from a cache.
const ASK_AGAIN: &str = "no-cache";

fn html(status: StatusCode, found: bool, page: String) -> Response {
    let mut response = (status, Html(page)).into_response();
    let headers = response.headers_mut();
    let set = |headers: &mut header::HeaderMap, name: header::HeaderName, value: &'static str| headers.insert(name, header::HeaderValue::from_static(value));
    set(headers, header::CACHE_CONTROL, ASK_AGAIN);
    set(headers, header::CONTENT_SECURITY_POLICY, shared_page::POLICY);
    set(headers, header::REFERRER_POLICY, "no-referrer");
    set(headers, header::X_CONTENT_TYPE_OPTIONS, "nosniff");
    if !found {
        set(headers, header::HeaderName::from_static("x-robots-tag"), "noindex");
    }
    response
}

/// What every address that opens no part answers.
fn closed(found: &Found, build: &Build) -> Response {
    match found {
        Found::NoLongerShared => html(StatusCode::GONE, false, shared_page::no_longer_shared(build)),
        Found::TakenDown => html(StatusCode::GONE, false, shared_page::taken_down(build)),
        _ => html(StatusCode::NOT_FOUND, false, shared_page::nothing_here(build)),
    }
}

/// The same part at the address it reads by, `file` and all.
fn moved(to: &str) -> Response {
    (StatusCode::PERMANENT_REDIRECT, [(header::LOCATION, format!("/p/{to}")), (header::CACHE_CONTROL, ASK_AGAIN.to_string())]).into_response()
}

async fn read<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, Response> {
    tokio::task::spawn_blocking(work).await.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

async fn page(State(pages): State<Pages>, Path(slug): Path<String>) -> Result<Response, Response> {
    read(move || match pages.shares.find(&slug) {
        Found::Page(page) => html(StatusCode::OK, page.in_search, shared_page::part(&pages.shares, &page, &pages.build)),
        Found::Elsewhere(slug) => moved(&slug),
        closed_as => closed(&closed_as, &pages.build),
    })
    .await
}

/// A file of a part, or a page beside it.
async fn file(State(pages): State<Pages>, Path((slug, name)): Path<(String, String)>, headers: header::HeaderMap) -> Result<Response, Response> {
    read(move || {
        let page = match pages.shares.find(&slug) {
            Found::Page(page) => page,
            Found::Elsewhere(slug) => return moved(&format!("{slug}/{}", percent_free(&name))),
            closed_as => return closed(&closed_as, &pages.build),
        };
        match name.as_str() {
            "report" if pages.shares.reports => return html(StatusCode::OK, false, shared_page::report(&page, &pages.build)),
            "reported" if pages.shares.reports => return html(StatusCode::OK, false, shared_page::reported(&page, &pages.build)),
            "not-reported" if pages.shares.reports => return html(StatusCode::OK, false, shared_page::not_reported(&page, &pages.build)),
            _ => {}
        }
        let tag = format!("\"{}\"", page.picture_name().trim_end_matches(".jpg"));
        let same = headers.get(header::IF_NONE_MATCH).and_then(|sent| sent.to_str().ok()).is_some_and(|sent| sent.trim_start_matches("W/") == tag);
        let Some(file) = page.file(&name) else { return closed(&Found::Nothing, &pages.build) };
        let common = [
            (header::CACHE_CONTROL, ASK_AGAIN.to_string()),
            (header::ETAG, tag),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::HeaderName::from_static("x-robots-tag"), "noindex".to_string()),
        ];
        if same {
            return (StatusCode::NOT_MODIFIED, common).into_response();
        }
        let sent = match &file.filename {
            Some(filename) => download(filename, file.content_type, file.bytes),
            None => ([(header::CONTENT_TYPE, file.content_type)], file.bytes).into_response(),
        };
        (common, sent).into_response()
    })
    .await
}

/// A name that goes into a header: one of ours, or nothing a redirect should carry.
fn percent_free(name: &str) -> &str {
    if name.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) { name } else { "" }
}

async fn asset(State(pages): State<Pages>, Path(name): Path<String>) -> Response {
    let found = ASSETS.iter().find(|(known, _)| *known == name).and_then(|(_, at)| pages.assets.get(at));
    match found {
        Some(asset) => (
            [
                (header::CONTENT_TYPE, asset.mime_type),
                // The page names each by its build, so a new one has a new address.
                (header::CACHE_CONTROL, "public, max-age=31536000, immutable".to_string()),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            ],
            asset.bytes,
        )
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
