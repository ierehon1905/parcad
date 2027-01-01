//! How a hosted server gives way to the one that takes its place.
//!
//! A release starts the new server beside the old one on the same volume, sends every new request to
//! the new one, waits until the old one has answered what it was asked, and stops it (docs/HOSTING.md,
//! "Upgrading"). A call ends by itself. An event stream does not, so the old server ends it, and a
//! window's `EventSource` and an MCP client's GET open it again on the new one.

use axum::extract::{Request, State};
use axum::http::{header, Method};
use axum::middleware::Next;
use axum::response::Response;
use axum::Router;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

/// How long a window may stay with a server nobody is sent to any more.
pub(super) const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Which of the servers on one volume people are sent to: the last that was asked anything but its
/// health has its name in a file beside the accounts.
pub(super) struct Serving {
    file: PathBuf,
    name: String,
    named: AtomicBool,
}

impl Serving {
    pub(super) fn beside(tenants: &Path) -> Arc<Serving> {
        let mut name = [0; 8];
        let _ = getrandom::fill(&mut name);
        Arc::new(Serving {
            file: tenants.with_file_name("serving"),
            name: name.iter().map(|byte| format!("{byte:02x}")).collect(),
            named: AtomicBool::new(false),
        })
    }

    fn asked(&self) {
        if !self.named.swap(true, Ordering::Relaxed) && std::fs::write(&self.file, &self.name).is_err() {
            self.named.store(false, Ordering::Relaxed);
        }
    }

    async fn replaced(&self) {
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let another = || std::fs::read_to_string(&self.file).is_ok_and(|name| !name.is_empty() && name != self.name);
            if self.named.load(Ordering::Relaxed) && another() {
                return;
            }
        }
    }
}

/// What ends the streams open here: each ends when this is no longer what it was when the stream was
/// asked for. One opened after people went elsewhere stays, because somebody sent them back.
type Ending = u8;
const SERVING: Ending = 0;
const PEOPLE_WENT: Ending = 1;
const STOPPING: Ending = 2;

/// Serve until `stop`, then take no new connection, answer every request already here, and return.
pub(super) async fn serve(
    listener: tokio::net::TcpListener,
    router: Router,
    serving: Arc<Serving>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<()> {
    let (streams, ended) = watch::channel(SERVING);
    let router = router.layer(axum::middleware::from_fn_with_state((serving.clone(), ended), watched));
    let (stopping, mut stopped) = watch::channel(false);
    tokio::spawn(async move {
        tokio::select! {
            () = serving.replaced() => {
                eprintln!("parcad: people are sent to another server now; ending the streams open here");
                streams.send_replace(PEOPLE_WENT);
                let _ = stopped.changed().await;
            }
            _ = stopped.changed() => {}
        }
        streams.send_replace(STOPPING);
    });
    axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            stop.await;
            eprintln!("parcad: told to stop; answering what was asked before");
            stopping.send_replace(true);
        })
        .await
}

async fn watched(State((serving, mut ended)): State<(Arc<Serving>, watch::Receiver<Ending>)>, request: Request, next: Next) -> Response {
    let get = request.method() == Method::GET;
    let opened = *ended.borrow();
    if !matches!(request.uri().path(), "/api/health" | "/api/ready") {
        serving.asked();
    }
    let response = next.run(request).await;
    let events = response.headers().get(header::CONTENT_TYPE).is_some_and(|kind| kind.as_bytes().starts_with(b"text/event-stream"));
    if !get || !events {
        return response;
    }
    use futures_util::StreamExt;
    response.map(|body| {
        let end = async move {
            let _ = ended.wait_for(|now| *now != opened || *now == STOPPING).await;
        };
        axum::body::Body::from_stream(body.into_data_stream().take_until(Box::pin(end)))
    })
}

/// What `docker stop` sends. The first process of a container is not stopped by it unless it listens,
/// and was killed ten seconds later with its calls. A spare also stops once who may come in has changed.
pub(super) async fn told_to_stop(bucket: Option<Arc<crate::bucket::Bucket>>) {
    let Some(bucket) = bucket else { return signalled().await };
    tokio::select! {
        () = signalled() => {}
        () = bucket.doors_moved() => {}
    }
}

async fn signalled() {
    #[cfg(unix)]
    if let Ok(mut told) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
        told.recv().await;
        return;
    }
    std::future::pending().await
}

#[cfg(test)]
mod tests {
    use super::super::tests::{bearer, event, exchange, mcp_post, NoAssets};
    use super::super::{router, tenant};
    use super::*;
    use crate::tenant::tests::links;
    use crate::tenant::TenantId;

    /// A server on this port over `dir`'s accounts, and what tells it to stop; the thread ends when it has.
    fn replaceable(dir: &std::path::Path) -> (u16, tokio::sync::oneshot::Sender<()>, std::thread::JoinHandle<()>) {
        let accounts = tenant::Accounts::read(&dir.join("tokens"), &dir.join("tenants"), links()).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a spare port");
        let port = listener.local_addr().expect("the port").port();
        listener.set_nonblocking(true).expect("non-blocking");
        let (stop, stopped) = tokio::sync::oneshot::channel();
        let ran = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("a runtime");
            runtime.block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).expect("the listener");
                let stop = async move { stopped.await.expect("told to stop") };
                let serving = Serving::beside(accounts.tenants());
                serve(listener, router(Arc::new(NoAssets), Some(accounts)), serving, stop).await.expect("the host runs");
            });
        });
        (port, stop, ran)
    }

    /// A release: the server that is told to stop answers the call it has and ends the stream it holds open,
    /// and the one started beside it carries on with the same MCP session.
    #[test]
    fn a_replaced_server_drops_no_call_and_no_session() {
        let dir = crate::tenant::tests::fresh_root("replaced");
        let acme = bearer(&tenant::issue(TenantId::new("acme").unwrap(), &dir.join("tokens")).unwrap());
        let bolt = bearer(&tenant::issue(TenantId::new("bolt").unwrap(), &dir.join("tokens")).unwrap());
        let (old, stop, old_ran) = replaceable(&dir);
        let initialize = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"c","version":"0"}}}"#;
        let handshake = mcp_post(old, None, Some(&acme), initialize);
        let id = handshake.header("mcp-session-id").expect("a session").to_string();
        assert_eq!(mcp_post(old, Some(&id), Some(&acme), r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).status, 202);

        let (new, stop_new, new_ran) = replaceable(&dir);
        let asked = std::time::Instant::now();
        let (call, stream) = std::thread::scope(|scope| {
            // Answers after a second when nothing is being built.
            let call = scope.spawn(|| exchange(old, "GET", "/api/arriving/nothing/0", &[("Authorization", &acme)], ""));
            let stream = scope.spawn(|| exchange(old, "GET", "/api/session/events", &[("Authorization", &acme)], ""));
            std::thread::sleep(std::time::Duration::from_millis(300));
            stop.send(()).expect("the old server runs");
            (call.join().unwrap(), stream.join().unwrap())
        });
        assert_eq!(call.status, 200, "the call it had was answered: {}", call.body);
        assert!(stream.body.starts_with("data:"), "{}", stream.body);
        old_ran.join().expect("the old server returned");
        assert!((900..5_000).contains(&asked.elapsed().as_millis()), "it waited for the call and for nothing else: {:?}", asked.elapsed());
        assert!(std::net::TcpStream::connect(("127.0.0.1", old)).is_err(), "and takes no more");

        let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        let listed = mcp_post(new, Some(&id), Some(&acme), list);
        assert_eq!(listed.status, 200, "the session carries on: {}", listed.body);
        assert!(event(&listed)["result"]["tools"].as_array().is_some_and(|tools| tools.len() > 10));
        assert_eq!(mcp_post(new, Some(&id), Some(&bolt), list).status, 404, "for its own account alone");
        stop_new.send(()).expect("the new server runs");
        new_ran.join().expect("the new server returned");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Once people are sent to another server on the same accounts, a stream open here ends by itself, before
    /// anybody stops the server; asking after the other's health is not being sent to it.
    #[test]
    fn a_stream_ends_when_people_are_sent_to_another_server() {
        let dir = crate::tenant::tests::fresh_root("replaced");
        let acme = bearer(&tenant::issue(TenantId::new("acme").unwrap(), &dir.join("tokens")).unwrap());
        let (old, stop, old_ran) = replaceable(&dir);
        let (new, stop_new, new_ran) = replaceable(&dir);
        std::thread::scope(|scope| {
            let stream = scope.spawn(|| exchange(old, "GET", "/api/session/events", &[("Authorization", &acme)], ""));
            std::thread::sleep(std::time::Duration::from_millis(300));
            assert_eq!(exchange(new, "GET", "/api/health", &[], "").status, 200);
            std::thread::sleep(2 * LOOK_EVERY);
            assert!(!stream.is_finished(), "nobody has been sent to the other yet");
            assert_eq!(exchange(new, "GET", "/api/projects", &[("Authorization", &acme)], "").status, 200);
            assert!(stream.join().unwrap().body.starts_with("data:"));

            // Sent back to the old one, a window stays there until it is told to stop.
            let stream = scope.spawn(|| exchange(old, "GET", "/api/session/events", &[("Authorization", &acme)], ""));
            std::thread::sleep(2 * LOOK_EVERY);
            assert!(!stream.is_finished(), "a stream opened after people went is no reason to loop");
            stop.send(()).expect("it runs");
            assert!(stream.join().unwrap().body.starts_with("data:"));
        });
        old_ran.join().expect("it returned");
        stop_new.send(()).expect("it runs");
        new_ran.join().expect("it returned");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
