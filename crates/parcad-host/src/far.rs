//! Builds on the spare while every place here is taken.
//!
//! What goes there is one request to the kernel and what comes back is its reply, the same the worker
//! beside this server would have given: a script, an account and its limits stay here. A request with a
//! file of this disk in it stays too, and so does one the spare did not answer.
//!
//! The spare sleeps (edge/spare). It is woken once a build has waited [`PATIENCE`], and whichever place
//! is free first, here or there, takes the build. docs/HOSTING.md, "A spare".

use crate::limits::{Gate, Slot};
use crate::spare::{Key, Spare};
use parcad_occt::protocol::{BuildId, Request, Response};
use parcad_occt::{OcctError, Options};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// Where the spare takes a build, and where it says that it is awake.
pub(crate) const KERNEL: &str = "/far/kernel";
pub(crate) const AWAKE: &str = "/far/awake";

/// How long a build waits here before another place is looked for: most waits end sooner.
const PATIENCE: Duration = Duration::from_secs(1);
/// How long the spare is known to be awake after an answer: well under the time it stays so (edge/spare).
const AWAKE_FOR: Duration = Duration::from_secs(300);
/// How long it has to wake, and how long it is left alone when it did not.
const WAKES_WITHIN: Duration = Duration::from_secs(40);
const LEFT_FOR: Duration = Duration::from_secs(60);
/// Beyond the build's own time, for its way there and back.
const ON_THE_WAY: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Standing {
    Asleep,
    Waking,
    Awake(Instant),
    Left(Instant),
}

#[derive(Debug)]
pub struct Far {
    at: String,
    key: Key,
    client: reqwest::Client,
    places: Gate,
    standing: watch::Sender<Standing>,
    runtime: tokio::runtime::Handle,
}

#[derive(Serialize)]
struct Asking<'a> {
    build: BuildId,
    within_ms: u64,
    request: &'a Request,
}

#[derive(Deserialize)]
pub(crate) struct Asked {
    pub build: BuildId,
    pub within_ms: u64,
    pub request: Request,
}

/// As the environment says: `PARCAD_SPARE` that this server is one, `PARCAD_FAR` where the one it has is reached,
/// and `PARCAD_FAR_KEY` what opens it. Builds are sent on the server's own `runtime`.
pub fn spare(var: impl Fn(&str) -> Option<String>, runtime: tokio::runtime::Handle) -> Result<Spare, String> {
    let var = |name: &str| var(name).map(|value| value.trim().to_string()).filter(|value| !value.is_empty());
    let key = var("PARCAD_FAR_KEY").map(|key| Key(key.into()));
    if var("PARCAD_SPARE").as_deref() == Some("1") {
        return Ok(Spare { far: None, stands_in: true, takes_builds: key });
    }
    let Some(at) = var("PARCAD_FAR") else { return Ok(Spare::default()) };
    let key = key.ok_or("PARCAD_FAR is set and PARCAD_FAR_KEY is not: the key the spare opens to")?;
    let places = match var("PARCAD_FAR_BUILDS") {
        None => 8,
        Some(n) => n.parse().ok().filter(|n| *n > 0).ok_or_else(|| format!("PARCAD_FAR_BUILDS is how many builds the spare takes at once, not {n:?}"))?,
    };
    Ok(Spare { far: Some(Far::at(&at, key, places, runtime)?), ..Spare::default() })
}

impl Far {
    fn at(at: &str, key: Key, places: usize, runtime: tokio::runtime::Handle) -> Result<Arc<Far>, String> {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let client = reqwest::Client::builder().connect_timeout(Duration::from_secs(4)).build().map_err(|e| format!("no client to reach the spare with: {e}"))?;
        Ok(Arc::new(Far { at: at.trim_end_matches('/').to_string(), key, client, places: Gate::new(Some(places)), standing: watch::Sender::new(Standing::Asleep), runtime }))
    }

    /// A place for a build, here or there, and whether it is there.
    pub(crate) async fn or_here(self: &Arc<Self>, here: &Gate, deadline: Instant) -> Option<(Slot, bool)> {
        tokio::select! {
            biased;
            slot = here.take(deadline) => slot.map(|slot| (slot, false)),
            slot = self.place(deadline) => Some((slot, true)),
        }
    }

    /// A place there. While there is none, nothing: the wait here is what ends.
    async fn place(self: &Arc<Self>, deadline: Instant) -> Slot {
        tokio::time::sleep(PATIENCE).await;
        let mut standing = self.standing.subscribe();
        loop {
            let now = *standing.borrow_and_update();
            match now {
                Standing::Awake(since) if since.elapsed() < AWAKE_FOR => break,
                Standing::Waking => {}
                Standing::Left(since) if since.elapsed() < LEFT_FOR => {}
                _ => self.wake(),
            }
            if standing.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
        match self.places.take(deadline).await {
            Some(slot) => slot,
            None => std::future::pending().await,
        }
    }

    /// On a task of its own: the build that asked may find a place here meanwhile, and the next one will want the spare.
    fn wake(self: &Arc<Self>) {
        let ours = self.standing.send_if_modified(|standing| {
            let asleep = !matches!(standing, Standing::Waking);
            *standing = Standing::Waking;
            asleep
        });
        if !ours {
            return;
        }
        let far = self.clone();
        self.runtime.spawn(async move {
            let began = Instant::now();
            let answer = far.client.get(format!("{}{AWAKE}", far.at)).bearer_auth(&far.key.0).timeout(WAKES_WITHIN).send().await;
            let awake = match answer.and_then(reqwest::Response::error_for_status) {
                Ok(_) => {
                    eprintln!("parcad: every place for a build is taken; the spare was awake in {} ms and takes some", began.elapsed().as_millis());
                    true
                }
                Err(e) => {
                    eprintln!("parcad: every place for a build is taken, and the spare did not wake: {}", e.without_url());
                    false
                }
            };
            far.standing.send_replace(if awake { Standing::Awake(Instant::now()) } else { Standing::Left(Instant::now()) });
        });
    }

    /// Run `work` with its kernel requests answered by the spare, or `here`, in a place of its own, where the spare cannot.
    pub(crate) fn running<T>(self: &Arc<Self>, here: Arc<Gate>, work: impl FnOnce() -> T) -> T {
        let far = self.clone();
        let kernel = move |request: Request, opts: &Options| {
            if travels(&request) && far.answers() {
                match far.ask(&request, opts.timeout) {
                    Ok(answer) => return answer,
                    Err(why) => {
                        eprintln!("parcad: the spare did not answer a build, which runs here: {why}");
                        far.standing.send_replace(Standing::Left(Instant::now()));
                    }
                }
            }
            let Some(_slot) = here.take_blocking(opts.timeout) else {
                return Err(OcctError::Host(format!("no place for this build came free in {} s: call again in a minute", opts.timeout.as_secs())));
            };
            parcad_occt::run(request, opts)
        };
        parcad_occt::with_kernel(std::rc::Rc::new(kernel), work)
    }

    /// Not once it failed a build of this very call.
    fn answers(&self) -> bool {
        !matches!(*self.standing.borrow(), Standing::Left(since) if since.elapsed() < LEFT_FOR)
    }

    /// What the spare's kernel answers, or why there is no answer of its.
    fn ask(&self, request: &Request, timeout: Duration) -> Result<Result<Response, OcctError>, String> {
        let asking = serde_json::to_vec(&Asking { build: BuildId::this_build(), within_ms: timeout.as_millis() as u64, request }).map_err(|e| e.to_string())?;
        self.runtime.block_on(async {
            let sent = self.client.post(format!("{}{KERNEL}", self.at)).bearer_auth(&self.key.0).header("content-type", "application/json").timeout(timeout + ON_THE_WAY).body(asking).send();
            let answer = sent.await.map_err(|e| e.without_url().to_string())?;
            let status = answer.status();
            let bytes = answer.bytes().await.map_err(|e| e.without_url().to_string())?;
            let said = read(status.as_u16(), &bytes)?;
            self.standing.send_if_modified(|standing| {
                *standing = Standing::Awake(Instant::now());
                false
            });
            Ok(said)
        })
    }
}

/// Whether a request is whole without this disk.
fn travels(request: &Request) -> bool {
    request.probe_step.is_none() && request.step_path.is_none() && request.stl_path.is_none()
}

/// The kernel's own refusals come under a status nothing on the way uses.
const REFUSED: u16 = 422;

fn read(status: u16, bytes: &[u8]) -> Result<Result<Response, OcctError>, String> {
    match status {
        200 => parcad_occt::packet::unpack_response(bytes).map(|(response, _)| Ok(response)),
        REFUSED => serde_json::from_slice(bytes).map(Err).map_err(|e| format!("a refusal that does not read: {e}")),
        other => Err(format!("{other}: {}", String::from_utf8_lossy(&bytes[..bytes.len().min(200)]))),
    }
}

/// The spare's half: what `asked` comes to on this machine, as a status and a body.
pub(crate) fn answer(asked: Asked) -> (u16, Vec<u8>) {
    if asked.build != BuildId::this_build() {
        return (409, b"this spare is of another version".to_vec());
    }
    if !travels(&asked.request) {
        return (400, b"a build that writes or reads a file stays where the file is".to_vec());
    }
    let opts = Options { timeout: Duration::from_millis(asked.within_ms), ..Options::default() };
    let packed = match parcad_occt::run(asked.request, &opts) {
        Ok(response) => parcad_occt::packet::pack_response(response, &[]).map(|bytes| (200, bytes)),
        Err(refused) => serde_json::to_vec(&refused).map(|bytes| (REFUSED, bytes)).map_err(|e| e.to_string()),
    };
    packed.unwrap_or_else(|e| (500, e.into_bytes()))
}

/// The largest request taken: a part's graph with its fonts and pictures laid out.
const LONGEST: usize = 64 * 1024 * 1024;

/// The spare's side of it, open to whoever has `key` and to nobody else.
pub(crate) fn routes(key: Key, places: Arc<Gate>) -> axum::Router {
    use axum::extract::{DefaultBodyLimit, Request};
    use axum::http::{header, StatusCode};
    use axum::middleware::Next;
    use axum::response::IntoResponse;
    use axum::routing::{get, post};

    let kernel = move |body: bytes::Bytes| async move {
        let Ok(asked) = serde_json::from_slice::<Asked>(&body) else { return (StatusCode::BAD_REQUEST, b"not a build".to_vec()) };
        let Some(slot) = places.take(Instant::now() + PATIENCE).await else { return (StatusCode::SERVICE_UNAVAILABLE, b"every place here is taken too".to_vec()) };
        let (status, said) = tokio::task::spawn_blocking(move || {
            let _slot = slot;
            answer(asked)
        })
        .await
        .unwrap_or_else(|e| (500, e.to_string().into_bytes()));
        (StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), said)
    };
    let opens = move |request: Request, next: Next| {
        let sent = request.headers().get(header::AUTHORIZATION).and_then(|value| value.to_str().ok()).and_then(|value| value.strip_prefix("Bearer ")).unwrap_or_default();
        let ours = bool::from(subtle::ConstantTimeEq::ct_eq(sent.as_bytes(), key.0.as_bytes()));
        async move { if ours { next.run(request).await } else { StatusCode::NOT_FOUND.into_response() } }
    };
    axum::Router::new()
        .route(AWAKE, get(|| async { "awake" }))
        .route(KERNEL, post(kernel).layer(DefaultBodyLimit::max(LONGEST)))
        .route_layer(axum::middleware::from_fn(opens))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    const KEY: &str = "a-test-key";

    /// A spare that answers every build with one refusal, which needs no kernel to make.
    struct Stub {
        at: String,
        builds: Arc<AtomicUsize>,
        well: Arc<AtomicBool>,
    }

    fn refusal() -> OcctError {
        OcctError::Rejected { stage: "filleting".into(), message: "said by the spare".into() }
    }

    async fn listening(app: axum::Router) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        at
    }

    async fn stub() -> Stub {
        let builds = Arc::new(AtomicUsize::new(0));
        let well = Arc::new(AtomicBool::new(true));
        let (counted, answers) = (builds.clone(), well.clone());
        let kernel = move || {
            let (counted, answers) = (counted.clone(), answers.clone());
            async move {
                counted.fetch_add(1, Ordering::SeqCst);
                let status = if answers.load(Ordering::SeqCst) { REFUSED } else { 503 };
                (axum::http::StatusCode::from_u16(status).unwrap(), serde_json::to_vec(&refusal()).unwrap())
            }
        };
        let app = axum::Router::new().route(AWAKE, axum::routing::get(|| async { "awake" })).route(KERNEL, axum::routing::post(kernel));
        Stub { at: listening(app).await, builds, well }
    }

    fn far(at: &str) -> Arc<Far> {
        Far::at(at, Key(KEY.into()), 2, tokio::runtime::Handle::current()).unwrap()
    }

    fn soon(seconds: u64) -> Instant {
        Instant::now() + Duration::from_secs(seconds)
    }

    fn a_box() -> parcad_core::graph::Doc {
        serde_json::from_value(serde_json::json!({ "nodes": [{ "op": "cuboid", "size": [1.0, 2.0, 3.0] }], "root": 0 })).expect("a part")
    }

    fn asks() -> Request {
        serde_json::from_value(serde_json::json!({ "doc": a_box(), "deflection": 0.1 })).expect("a request")
    }

    #[tokio::test]
    async fn a_build_goes_to_the_spare_once_it_waited_and_not_before() {
        let stub = stub().await;
        let far = far(&stub.at);
        let here = Gate::new(Some(1));
        let (held, there) = far.or_here(&here, soon(5)).await.expect("a free place");
        assert!(!there, "a free place here is taken at once");

        let began = Instant::now();
        let (_slot, there) = far.or_here(&here, soon(5)).await.expect("the spare's");
        assert!(there);
        assert!(began.elapsed() >= PATIENCE, "and only after a wait: {:?}", began.elapsed());

        drop(held);
        let (_slot, there) = far.or_here(&here, soon(5)).await.expect("the freed place");
        assert!(!there, "a place here is taken before one there");
    }

    #[tokio::test]
    async fn a_spare_that_does_not_wake_leaves_the_line_as_it_was() {
        let far = far("http://127.0.0.1:1");
        let here = Arc::new(Gate::new(Some(1)));
        let held = here.take(soon(1)).await;
        let freed = tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(1_500)).await;
            drop(held);
        });
        let (_slot, there) = far.or_here(&here, soon(5)).await.expect("the place freed here");
        assert!(!there);
        freed.await.unwrap();
        assert!(far.or_here(&here, soon(2)).await.is_none(), "and past the deadline nothing, as without a spare");
    }

    #[tokio::test]
    async fn the_kernels_answer_is_the_spares_and_a_failed_one_is_built_here() {
        let stub = stub().await;
        let far = far(&stub.at);
        let here = Arc::new(Gate::new(Some(1)));
        let ask = |timeout| {
            let (far, here) = (far.clone(), here.clone());
            tokio::task::spawn_blocking(move || far.running(here, || parcad_occt::evaluate(&a_box(), &Options { timeout, ..Options::default() }).err()))
        };
        assert_eq!(ask(Duration::from_secs(5)).await.unwrap(), Some(refusal()));
        assert_eq!(stub.builds.load(Ordering::SeqCst), 1);

        // The spare fails, and the one place here is held: the build waited for it, so it was to run here.
        stub.well.store(false, Ordering::SeqCst);
        let held = here.take(soon(1)).await;
        let said = ask(Duration::from_millis(300)).await.unwrap().expect("no place").to_string();
        assert!(said.contains("no place for this build"), "{said}");
        assert_eq!(stub.builds.load(Ordering::SeqCst), 2);
        ask(Duration::from_millis(300)).await.unwrap();
        assert_eq!(stub.builds.load(Ordering::SeqCst), 2, "and it is left alone for a while");
        drop(held);
    }

    #[tokio::test]
    async fn the_spare_opens_to_its_key_and_builds_only_for_its_own_version() {
        let at = listening(routes(Key(KEY.into()), Arc::new(Gate::new(Some(1))))).await;
        let client = far(&at).client.clone();
        let status = |request: reqwest::RequestBuilder| async { request.send().await.unwrap().status().as_u16() };
        assert_eq!(status(client.get(format!("{at}{AWAKE}"))).await, 404);
        assert_eq!(status(client.get(format!("{at}{AWAKE}")).bearer_auth("a-test-kez")).await, 404);
        assert_eq!(status(client.post(format!("{at}{KERNEL}")).body("{}")).await, 404);
        assert_eq!(status(client.get(format!("{at}{AWAKE}")).bearer_auth(KEY)).await, 200);
        assert_eq!(status(client.post(format!("{at}{KERNEL}")).bearer_auth(KEY).body("{}")).await, 400);

        let other = BuildId { profile: "release".into(), source: "another".into() };
        let request = asks();
        let asking = serde_json::to_vec(&Asking { build: other, within_ms: 1_000, request: &request }).unwrap();
        assert_eq!(status(client.post(format!("{at}{KERNEL}")).bearer_auth(KEY).body(asking)).await, 409);
    }

    #[test]
    fn a_build_with_a_file_of_this_disk_stays() {
        assert!(travels(&asks()));
        for with in [Request { step_path: Some("/a".into()), ..asks() }, Request { stl_path: Some("/a".into()), ..asks() }] {
            assert!(!travels(&with));
        }
    }

    #[tokio::test]
    async fn the_settings_name_what_is_missing() {
        let from = |given: &'static [(&str, &str)]| spare(move |name| given.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string()), tokio::runtime::Handle::current());
        assert!(from(&[]).unwrap().far.is_none());
        let one = from(&[("PARCAD_FAR", "http://a"), ("PARCAD_FAR_KEY", "k"), ("PARCAD_SPARE", "1")]).unwrap();
        assert!(one.far.is_none() && one.stands_in && one.takes_builds.is_some(), "a spare has none");
        assert!(from(&[("PARCAD_FAR", "http://a")]).unwrap_err().contains("PARCAD_FAR_KEY"));
        assert!(from(&[("PARCAD_FAR", "http://a"), ("PARCAD_FAR_KEY", "k"), ("PARCAD_FAR_BUILDS", "0")]).unwrap_err().contains("PARCAD_FAR_BUILDS"));
        assert!(from(&[("PARCAD_FAR", "http://a"), ("PARCAD_FAR_KEY", "k")]).unwrap().far.is_some());
    }
}
