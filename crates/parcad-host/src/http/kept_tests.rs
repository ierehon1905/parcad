//! What a person and a model are told of a save, on a server whose accounts are kept in storage (`bucket.rs`).

use super::tests::{bearer, call_tool, exchange, on_a_spare_port, Reply};
use crate::bucket::tests::{over, How, Storage};
use crate::tenant::tests::links;
use crate::tenant::{self, TenantId};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

struct Served {
    dir: PathBuf,
    storage: Arc<Storage>,
    token: String,
    port: u16,
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Served {
    fn start(first: bool) -> Served {
        let dir = tenant::tests::fresh_root("kept");
        let tokens = dir.join("tokens");
        let token = tenant::issue(TenantId::new("acme").unwrap(), &tokens).unwrap();
        let storage = Storage::new();
        let policy = tenant::Policy { shipped: None, bucket: Some(over(&storage, &dir.join("tenants"), first)), ..tenant::Policy::hosted() };
        let accounts = tenant::Accounts::read(&tokens, &dir.join("tenants"), links()).unwrap().governed(policy);
        Served { port: on_a_spare_port(Some(accounts)), dir, storage, token }
    }

    fn asks(&self, method: &str, route: &str, body: Value) -> Reply {
        exchange(self.port, method, route, &[("Content-Type", "application/json"), ("Authorization", &bearer(&self.token))], &body.to_string())
    }

    fn puts(&self, name: &str, script: &str) -> Reply {
        self.asks("PUT", &format!("/api/projects/{name}"), json!({ "script": script }))
    }

    fn calls(&self, tool: &str, arguments: Value) -> Value {
        let reply: Value = serde_json::from_str(&call_tool(self.port, &self.token, tool, arguments).body).unwrap();
        reply["result"].clone()
    }

    fn stored(&self) -> Vec<Vec<u8>> {
        self.storage.heads()
    }
}

#[test]
fn a_window_hears_of_its_save_once_it_is_stored_and_of_one_that_is_not() {
    let served = Served::start(true);
    assert_eq!(served.puts("knob", "return box(1, 1, 1);").status, 200);
    let head = served.stored();
    assert_eq!(head.len(), 1, "in storage by the time the answer came");
    assert_eq!(served.puts("knob", "return box(2, 2, 2);").status, 200);
    assert_ne!(served.stored(), head);

    served.storage.goes(How::Silent);
    let told = served.puts("knob", "return box(3, 3, 3);");
    assert_eq!(told.status, 503, "{}", told.body);
    assert!(serde_json::from_str::<Value>(&told.body).unwrap()["error"].as_str().unwrap().contains("not safe yet"), "{}", told.body);
    let paused = served.puts("knob", "return box(4, 4, 4);");
    assert!(paused.status == 422 && paused.body.contains("saving is paused"), "{} {}", paused.status, paused.body);
    let read = served.asks("GET", "/api/projects/knob", Value::Null);
    assert!(read.status == 200 && read.body.contains("box(3, 3, 3)"), "reading goes on: {}", read.body);
}

#[test]
fn a_model_hears_the_same_in_the_tools_own_result() {
    let served = Served::start(true);
    let saved = served.calls("save_project", json!({ "name": "knob", "script": "return nothing_there;" }));
    assert_ne!(saved["isError"], true, "a script that does not build is kept too: {saved}");
    assert_eq!(served.stored().len(), 1, "in storage by the time the answer came");

    served.storage.goes(How::Silent);
    let told = served.calls("save_project", json!({ "name": "knob", "script": "return nor_there;" }));
    assert_eq!(told["isError"], true, "{told}");
    assert!(told["content"][0]["text"].as_str().unwrap().contains("Do not make it again"), "{told}");
    let read = served.calls("read_project", json!({ "name": "knob" }));
    assert_ne!(read["isError"], true, "{read}");
    assert!(read.to_string().contains("nor_there"), "{read}");
}

#[test]
fn storage_that_only_follows_never_stands_in_the_way() {
    let served = Served::start(false);
    served.storage.goes(How::Silent);
    for nth in 1..3 {
        let saved = served.puts("knob", &format!("return box({nth}, 1, 1);"));
        assert_eq!(saved.status, 200, "{}", saved.body);
    }
}
