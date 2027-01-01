use super::*;
use crate::tenant::tests::fresh_root;
use object_store::memory::InMemory;
use object_store::{CopyOptions, GetOptions, GetResult, ListResult, MultipartUpload, ObjectMeta, PutMultipartOptions, PutOptions, PutPayload, PutResult, Result as Stored};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

const SEAL: &str = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
const SCRIPT: &str = "return box(1, 2, 3);";

/// Storage in memory that can be told to fail.
#[derive(Debug)]
pub(crate) struct Storage {
    within: InMemory,
    how: Mutex<How>,
    puts: AtomicUsize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    Well,
    Silent,
    /// Contents go in; the head does not.
    NoHeads,
    /// The head goes in and its answer is lost.
    HeadUnanswered,
}

impl std::fmt::Display for Storage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a test's storage")
    }
}

impl Storage {
    pub(crate) fn new() -> Arc<Storage> {
        Arc::new(Storage { within: InMemory::new(), how: Mutex::new(How::Well), puts: AtomicUsize::new(0) })
    }

    pub(crate) fn goes(&self, how: How) {
        *self.how.lock().unwrap() = how;
    }

    fn how(&self) -> How {
        *self.how.lock().unwrap()
    }

    fn answers(&self) -> Stored<()> {
        if self.how() == How::Silent { Err(lost("no answer")) } else { Ok(()) }
    }

    /// Every account's head, for a test that runs outside the server's runtime: memory answers at once.
    pub(crate) fn heads(&self) -> Vec<Vec<u8>> {
        use futures_util::FutureExt;
        let all = self.all().now_or_never().expect("memory answers at once");
        all.iter().filter(|at| at.ends_with("/head")).map(|at| self.bytes(at).now_or_never().expect("memory answers at once")).collect()
    }

    async fn bytes(&self, at: &str) -> Vec<u8> {
        self.within.get(&At::from(at)).await.unwrap().bytes().await.unwrap().to_vec()
    }

    async fn all(&self) -> Vec<String> {
        use futures_util::TryStreamExt;
        let mut all: Vec<String> = self.within.list(None).map_ok(|object| object.location.to_string()).try_collect().await.unwrap();
        all.sort();
        all
    }
}

/// A bucket over `storage`, for a server in another test.
pub(crate) fn over(storage: &Arc<Storage>, tenants: &Path, first: bool) -> Arc<Bucket> {
    Bucket::over(storage.clone(), SEAL, tenants, None, first, false).unwrap()
}

fn lost(why: &str) -> object_store::Error {
    object_store::Error::Generic { store: "a test", source: why.to_string().into() }
}

#[async_trait::async_trait]
impl ObjectStore for Storage {
    async fn put_opts(&self, at: &At, payload: PutPayload, options: PutOptions) -> Stored<PutResult> {
        self.answers()?;
        self.puts.fetch_add(1, Ordering::Relaxed);
        let head = at.filename() == Some("head");
        if head && self.how() == How::NoHeads {
            return Err(lost("no answer"));
        }
        let put = self.within.put_opts(at, payload, options).await?;
        if head && self.how() == How::HeadUnanswered { Err(lost("no answer")) } else { Ok(put) }
    }

    async fn put_multipart_opts(&self, at: &At, options: PutMultipartOptions) -> Stored<Box<dyn MultipartUpload>> {
        self.within.put_multipart_opts(at, options).await
    }

    async fn get_opts(&self, at: &At, options: GetOptions) -> Stored<GetResult> {
        self.answers()?;
        self.within.get_opts(at, options).await
    }

    fn delete_stream(&self, at: futures_util::stream::BoxStream<'static, Stored<At>>) -> futures_util::stream::BoxStream<'static, Stored<At>> {
        self.within.delete_stream(at)
    }

    fn list(&self, under: Option<&At>) -> futures_util::stream::BoxStream<'static, Stored<ObjectMeta>> {
        self.within.list(under)
    }

    async fn list_with_delimiter(&self, under: Option<&At>) -> Stored<ListResult> {
        self.answers()?;
        self.within.list_with_delimiter(under).await
    }

    async fn copy_opts(&self, from: &At, to: &At, options: CopyOptions) -> Stored<()> {
        self.within.copy_opts(from, to, options).await
    }
}

/// A server's disk, joined to `storage`.
struct Server {
    root: PathBuf,
    bucket: Arc<Bucket>,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

impl Server {
    fn on(storage: &Arc<Storage>) -> Server {
        let root = fresh_root("bucket");
        std::fs::create_dir_all(root.join("tenants")).unwrap();
        let bucket = Server::again(&root, storage);
        Server { root, bucket }
    }

    /// The one that stands in for another, on a disk of its own.
    fn spare(storage: &Arc<Storage>) -> Server {
        let mut spare = Server::on(storage);
        spare.bucket = Bucket::over(storage.clone(), SEAL, &spare.root.join("tenants"), None, true, true).unwrap();
        spare
    }

    /// `account` comes with a request that reads `path`.
    async fn finds(&self, account: &str, path: &str) -> Option<String> {
        self.bucket.asked.lock().unwrap().clear();
        caught_up(&self.tenant(account)).await;
        self.read(account, path)
    }

    /// The server that takes this one's place on the same disk.
    fn again(root: &Path, storage: &Arc<Storage>) -> Arc<Bucket> {
        Bucket::over(storage.clone(), SEAL, &root.join("tenants"), Some(&root.join("stats")), true, false).unwrap()
    }

    fn at(&self, account: &str) -> PathBuf {
        self.root.join("tenants").join(account)
    }

    fn write(&self, account: &str, path: &str, text: &str) {
        let at = self.at(account).join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn read(&self, account: &str, path: &str) -> Option<String> {
        std::fs::read_to_string(self.at(account).join(path)).ok()
    }

    fn tenant(&self, account: &str) -> Tenant {
        let mut tenant = Arc::try_unwrap(crate::tenant::tests::hosted_at(account, &self.root.join("tenants"))).ok().unwrap();
        tenant.bucket = Some(self.bucket.clone());
        tenant
    }

    /// `account` makes `change` in one request, and what it is told.
    async fn asks(&self, account: &str, change: impl FnOnce()) -> Result<(), String> {
        let before = before(&self.tenant(account)).await;
        change();
        before.settled().await
    }

    async fn saves(&self, account: &str, path: &str, text: &str) -> Result<(), String> {
        self.asks(account, || self.write(account, path, text)).await
    }
}

fn id(account: &str) -> TenantId {
    TenantId::new(account).unwrap()
}

#[tokio::test]
async fn a_save_is_in_storage_before_it_is_told_of_and_nothing_there_can_be_read() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "knob.parcad/part.js", SCRIPT).await.unwrap();

    let all = storage.all().await;
    assert_eq!(all.len(), 2, "a head and one content: {all:?}");
    assert_eq!(all[1], "accounts/acme/head");
    for at in &all {
        let bytes = storage.bytes(at).await;
        let holds = |text: &str| bytes.windows(text.len()).any(|part| part == text.as_bytes());
        assert!(!holds("box") && !holds("knob") && !at.contains("knob"), "{at}");
    }

    let two = Server::on(&storage);
    assert_eq!(two.bucket.arrive_all().await.unwrap().fetched, 1);
    assert_eq!(two.read("acme", "knob.parcad/part.js").as_deref(), Some(SCRIPT));
}

#[tokio::test]
async fn a_request_that_changes_nothing_asks_storage_nothing() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "knob.parcad/part.js", SCRIPT).await.unwrap();
    storage.goes(How::Silent);
    one.asks("acme", || {}).await.unwrap();
    // Counts, exports, pictures and what is half written are nobody's save.
    for left in [crate::limits::LEDGER, crate::people::PROGRESS, crate::shared::offer::OFFERED, ".exports/knob.3mf", "knob.parcad/preview.png", "knob.parcad/part.js.partial"] {
        one.saves("acme", left, "1").await.unwrap();
    }
    assert!(!one.bucket.failing());
    storage.goes(How::Well);
    one.bucket.look_over().await.unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!(two.read("acme", crate::limits::LEDGER).as_deref(), Some("1"), "the counts went with the look over");
    assert_eq!(two.read("acme", crate::shared::offer::OFFERED).as_deref(), Some("1"), "a link offered here is not offered again there");
    assert_eq!(two.read("acme", ".exports/knob.3mf"), None);
    assert_eq!(two.read("acme", "knob.parcad/preview.png"), None);
}

#[tokio::test]
async fn every_file_folder_and_time_comes_back() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    for (path, text) in [("Mounts/knob.parcad/part.js", SCRIPT), ("Mounts/knob.parcad/assets/лого.svg", "<svg/>"), ("copy.js", SCRIPT), (".history/copy/1.js", ""), ("empty.txt", "")] {
        one.write("acme", path, text);
    }
    std::fs::create_dir_all(one.at("acme").join("nothing in it")).unwrap();
    std::fs::create_dir_all(one.root.join("stats")).unwrap();
    std::fs::write(one.root.join("stats/today.json"), "{}").unwrap();
    let long_ago = UNIX_EPOCH + Duration::from_nanos(1_700_000_000_123_456_789);
    crate::storage::set_modified(&one.at("acme").join("Mounts/knob.parcad"), long_ago).unwrap();
    assert_eq!(one.bucket.look_over().await.unwrap(), 2);

    let two = Server::on(&storage);
    assert_eq!(two.bucket.arrive_all().await.unwrap(), arrive::Arrived { fetched: 2, ..Default::default() });
    let look = |server: &Server| {
        let seen = folder::look(&server.at("acme")).unwrap();
        let files: Vec<_> = seen.files.keys().map(|path| (path.clone(), std::fs::read(server.at("acme").join(path)).unwrap(), modified(&server.at("acme").join(path)))).collect();
        (files, seen.folders)
    };
    assert_eq!(look(&one), look(&two));
    assert_eq!(modified(&two.at("acme").join("Mounts/knob.parcad")), long_ago, "a part's last use is its folder's time");
    assert_eq!(std::fs::read_to_string(two.root.join("stats/today.json")).unwrap(), "{}");
    assert_eq!(two.bucket.look_over().await.unwrap(), 0, "what has just come is not sent back");
}

fn modified(at: &Path) -> SystemTime {
    std::fs::metadata(at).unwrap().modified().unwrap()
}

#[tokio::test]
async fn while_storage_is_silent_a_save_is_refused_and_the_rest_goes_on() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    storage.goes(How::Silent);

    let told = one.saves("acme", "b.js", "2").await.unwrap_err();
    assert!(told.contains("not safe yet") && told.contains("Do not make it again"), "{told}");
    // The next save is refused before it writes, and one who reads or builds hears nothing of it.
    let room = |server: &Server| crate::tenant::scope(Arc::new(server.tenant("acme")), || crate::storage::room_for(&server.at("acme").join("c.js"), 1));
    assert!(room(&one).unwrap_err().contains("saving is paused"));
    one.asks("acme", || {}).await.unwrap();

    one.bucket.keep_up_once().await;
    assert!(one.bucket.failing(), "still silent");
    storage.goes(How::Well);
    one.bucket.keep_up_once().await;
    assert!(!one.bucket.failing());
    room(&one).unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!(two.read("acme", "b.js").as_deref(), Some("2"), "what was refused went by itself");

    let said: serde_json::Value = serde_json::from_slice(&std::fs::read(one.root.join("stored/health.json")).unwrap()).unwrap();
    assert_eq!((&said["failing_since"], &said["broken"], &said["saves"]), (&serde_json::Value::Null, &serde_json::Value::Null, &1.into()));
}

#[tokio::test]
async fn silence_with_nothing_waiting_ends_too() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.bucket.keep_up_once().await;
    one.bucket.heard(&Err(Unkept::Silent("no answer".to_string())));
    storage.goes(How::Silent);
    one.bucket.keep_up_once().await;
    assert!(one.bucket.failing());
    storage.goes(How::Well);
    one.bucket.keep_up_once().await;
    assert!(!one.bucket.failing());
}

#[tokio::test]
async fn a_server_that_dies_between_the_contents_and_the_head_leaves_the_state_before() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    storage.goes(How::NoHeads);
    one.asks("acme", || {
        one.write("acme", "a.js", "2");
        one.write("acme", "b.js", "2");
    })
    .await
    .unwrap_err();

    // Another disk sees the account as it was, whole.
    storage.goes(How::Well);
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!((two.read("acme", "a.js").as_deref(), two.read("acme", "b.js")), (Some("1"), None));

    // The next server on the first disk sends what that one could not.
    let next = Server::again(&one.root, &storage);
    assert_eq!(next.arrive_all().await.unwrap().here, 1);
    assert_eq!(next.look_over().await.unwrap(), 1);
    let three = Server::on(&storage);
    three.bucket.arrive_all().await.unwrap();
    assert_eq!((three.read("acme", "a.js").as_deref(), three.read("acme", "b.js").as_deref()), (Some("2"), Some("2")));
}

#[tokio::test]
async fn a_head_whose_answer_was_lost_is_known_as_this_servers_own() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    storage.goes(How::HeadUnanswered);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.saves("acme", "a.js", "2").await.unwrap();
    storage.goes(How::Well);
    one.saves("acme", "a.js", "3").await.unwrap();
    assert_eq!(one.read("acme", "a.js").as_deref(), Some("3"));

    // The same, where the server died before it could ask.
    let place = one.bucket.account(&id("acme"));
    let mut notes = place.read_notes();
    let (head, _) = one.bucket.head(&place).await.unwrap().unwrap();
    notes.begun = Some(head.write);
    notes.version = Some("an older one".to_string());
    place.write_notes(&notes).unwrap();
    let next = Server::again(&one.root, &storage);
    assert_eq!(next.arrive_all().await.unwrap(), arrive::Arrived { here: 1, unsent: 1, ..Default::default() });
}

#[tokio::test]
async fn two_servers_on_one_disk_save_in_turn() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let new = Server::again(&one.root, &storage);
    new.arrive_all().await.unwrap();
    let place = one.bucket.account(&id("acme"));
    let mut saves = tokio::task::JoinSet::new();
    for nth in 0..20 {
        let (bucket, place) = (if nth % 2 == 0 { one.bucket.clone() } else { new.clone() }, place.clone());
        one.write("acme", &format!("{nth}.js"), &nth.to_string());
        saves.spawn(async move { bucket.keep(&place, keep::What::Saves).await });
    }
    while let Some(saved) = saves.join_next().await {
        saved.unwrap().unwrap();
    }
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!(std::fs::read_dir(two.at("acme")).unwrap().count(), 21);
}

#[tokio::test]
async fn a_server_that_is_behind_does_not_write_over_the_newer_one() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    two.saves("acme", "a.js", "two's").await.unwrap();

    let told = one.saves("acme", "a.js", "one's").await.unwrap_err();
    assert!(told.contains("changed through another server"), "{told}");
    assert_eq!(one.read("acme", "a.js").as_deref(), Some("two's"));
    let put_aside = std::fs::read_dir(one.root.join("stored/acme")).unwrap().filter_map(Result::ok).find(|entry| entry.file_name().to_string_lossy().starts_with("aside-")).unwrap();
    assert_eq!(std::fs::read_to_string(put_aside.path().join("a.js")).unwrap(), "one's", "nothing is thrown away");
    one.saves("acme", "a.js", "one's again").await.unwrap();
    assert!(!one.bucket.failing());
}

#[tokio::test]
async fn storage_that_lost_an_account_gets_it_again() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    for at in storage.all().await {
        storage.within.delete(&At::from(at)).await.unwrap();
    }
    one.saves("acme", "b.js", "2").await.unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!((two.read("acme", "a.js").as_deref(), two.read("acme", "b.js").as_deref()), (Some("1"), Some("2")));
}

#[tokio::test]
async fn a_content_put_in_anothers_place_or_changed_does_not_open() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.saves("bolt", "a.js", "1").await.unwrap();
    let contents: Vec<String> = storage.all().await.into_iter().filter(|at| at.contains("/blobs/")).collect();
    assert_ne!(contents[0].rsplit('/').next(), contents[1].rsplit('/').next(), "one text in two accounts has two names");

    let theirs = storage.bytes(&contents[1]).await;
    storage.within.put(&At::from(contents[0].as_str()), theirs.into()).await.unwrap();
    let head = storage.bytes("accounts/bolt/head").await;
    storage.within.put(&At::from("accounts/acme/head"), head.into()).await.unwrap();
    let two = Server::on(&storage);
    let arrived = two.bucket.arrive_all().await.unwrap();
    assert!(arrived.broken.len() == 1 && arrived.broken[0].contains("accounts/acme") && arrived.broken[0].contains("does not open"), "{arrived:?}");
    assert!(!two.at("acme").exists());
    assert_eq!((arrived.fetched, two.read("bolt", "a.js").as_deref()), (1, Some("1")), "the others came");
}

#[tokio::test]
async fn a_disk_is_whole_only_after_everything_came() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    assert!(!one.bucket.is_whole(), "never held against storage");
    let two = Server::on(&storage);
    storage.goes(How::Silent);
    two.write("bolt", "a.js", "one of many that came before the silence");
    two.bucket.arrive_all().await.unwrap_err();
    assert!(!two.bucket.is_whole());
    storage.goes(How::Well);
    two.bucket.arrive_all().await.unwrap();
    assert!(Server::again(&two.root, &storage).is_whole());
}

#[tokio::test]
async fn a_server_that_is_behind_tidies_nothing_of_the_newer_one() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    two.saves("acme", "a.js", "2").await.unwrap();
    assert_eq!(one.bucket.tidy(crate::limits::unix_now() + 90_000).await.unwrap(), (0, 0));
    assert_eq!(two.bucket.compare().await.unwrap().different, Vec::<String>::new());
}

#[tokio::test]
async fn what_no_part_has_any_more_goes_after_a_day_and_what_storage_lost_comes_back() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.saves("acme", "b.js", "2").await.unwrap();
    one.saves("acme", "a.js", "3").await.unwrap();
    one.asks("acme", || std::fs::remove_file(one.at("acme").join("b.js")).unwrap()).await.unwrap();
    let now = crate::limits::unix_now();
    assert_eq!(storage.all().await.len(), 4);
    assert_eq!(one.bucket.tidy(now).await.unwrap(), (0, 0), "a save under way may be about to name them");
    assert_eq!(one.bucket.tidy(now + 90_000).await.unwrap(), (2, 0));

    let left = storage.all().await.into_iter().find(|at| at.contains("/blobs/")).unwrap();
    storage.within.delete(&At::from(left)).await.unwrap();
    assert_eq!(one.bucket.compare().await.unwrap().different.len(), 1);
    assert_eq!(one.bucket.tidy(now).await.unwrap(), (0, 1));
    assert_eq!(one.bucket.compare().await.unwrap(), tidy::Compared { same: 1, files: 1, different: vec![] });
}

#[tokio::test]
async fn a_deleted_account_is_gone_from_both_and_one_gone_by_hand_is_not_emptied() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.saves("bolt", "a.js", "1").await.unwrap();
    assert!(one.bucket.delete(&id("acme")).await.unwrap());
    assert!(!one.bucket.delete(&id("acme")).await.unwrap());
    assert!(!one.at("acme").exists() && storage.all().await.iter().all(|at| !at.contains("acme")));

    std::fs::remove_dir_all(one.at("bolt")).unwrap();
    one.bucket.look_over().await.unwrap();
    assert_eq!(Server::again(&one.root, &storage).arrive_all().await.unwrap().fetched, 1);
    assert_eq!(one.read("bolt", "a.js").as_deref(), Some("1"), "a disk that lost a folder gets it back");
}

#[tokio::test]
async fn a_shared_link_opens_on_the_disk_its_account_came_to() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    let record = serde_json::json!({ "id": "by8wg247q6zh", "name": "knob", "project": "knob", "version": null });
    one.write("acme", ".shared/by8wg247q6zh.json", &record.to_string());
    one.bucket.look_over().await.unwrap();
    let two = Server::on(&storage);
    two.bucket.arrive_all().await.unwrap();
    assert_eq!(std::fs::read_to_string(two.root.join("tenants/.shares/by8wg247q6zh")).unwrap(), "acme");
}

#[tokio::test]
async fn a_path_from_storage_stays_inside_its_account() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let place = one.bucket.account(&id("acme"));
    let (head, _) = one.bucket.head(&place).await.unwrap().unwrap();
    for path in ["../bolt/a.js", "/etc/x", "a//b", "a\\b", "", ".."] {
        let entry = head.files["a.js"].clone();
        let bad = Head { files: [(path.to_string(), entry)].into(), ..head.clone() };
        assert!(matches!(one.bucket.fetch(&place, &bad, &one.root.join("out")).await, Err(Unkept::Broken(_))), "{path:?}");
    }
}

#[test]
fn the_settings_name_what_is_missing() {
    let read = |vars: &[(&str, &str)]| Settings::from(|name| vars.iter().find(|(var, _)| *var == name).map(|(_, value)| value.to_string()));
    assert!(read(&[]).unwrap().is_none() && read(&[("PARCAD_BUCKET", " ")]).unwrap().is_none());
    let missing = read(&[("PARCAD_BUCKET", "parts"), ("PARCAD_BUCKET_KEY_ID", "id")]).err().unwrap();
    assert!(missing.contains("PARCAD_BUCKET_SECRET"), "{missing}");
    let whole = [("PARCAD_BUCKET", "parts"), ("PARCAD_BUCKET_KEY_ID", "id"), ("PARCAD_BUCKET_SECRET", "s"), ("PARCAD_BUCKET_SEAL", SEAL)];
    let settings = read(&whole).unwrap().unwrap();
    assert!(!settings.first && settings.region == "auto");
    let wrong = Settings { seal: "short".to_string(), ..settings.clone() };
    assert!(Bucket::open(&wrong, Path::new("/nowhere"), None).unwrap_err().contains("openssl rand -base64 32"));
    Bucket::open(&settings, Path::new("/nowhere"), None).unwrap();
}

#[tokio::test]
async fn whoever_answers_next_has_what_the_other_server_saved() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.write("acme", ".exports/a.3mf", "a file somebody has a link to");
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();

    spare.saves("acme", "a.js", "2").await.unwrap();
    spare.saves("newcomer", "b.js", "3").await.unwrap();
    assert_eq!(one.finds("acme", "a.js").await.as_deref(), Some("2"));
    assert_eq!(one.finds("newcomer", "b.js").await.as_deref(), Some("3"));
    assert_eq!(one.read("acme", ".exports/a.3mf").as_deref(), Some("a file somebody has a link to"));
    one.saves("acme", "a.js", "4").await.unwrap();
    assert_eq!(spare.finds("acme", "a.js").await.as_deref(), Some("4"));

    // Nothing new, nobody known, and no answer: the disk is as it was, and the request goes on.
    assert_eq!(one.finds("acme", "a.js").await.as_deref(), Some("4"));
    assert_eq!(one.finds("nobody", "a.js").await, None);
    storage.goes(How::Silent);
    assert_eq!(one.finds("acme", "a.js").await.as_deref(), Some("4"));
}

#[tokio::test]
async fn one_answer_does_for_all_a_window_asks_at_once() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    caught_up(&one.tenant("acme")).await;
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    spare.saves("acme", "a.js", "2").await.unwrap();
    caught_up(&one.tenant("acme")).await;
    assert_eq!(one.read("acme", "a.js").as_deref(), Some("1"));
    // A save on what it had two seconds ago does not write over the newer one.
    assert!(one.saves("acme", "a.js", "one's").await.unwrap_err().contains("changed through another server"));
    assert_eq!(one.read("acme", "a.js").as_deref(), Some("2"));
}

#[tokio::test]
async fn a_change_that_went_aside_with_its_folder_is_not_told_of_as_saved() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    let slow = before(&one.tenant("acme")).await;
    one.write("acme", "a.js", "the slow one's");
    spare.saves("acme", "b.js", "2").await.unwrap();
    assert_eq!(one.finds("acme", "b.js").await.as_deref(), Some("2"));
    assert!(slow.settled().await.unwrap_err().contains("changed through another server"));
}

#[tokio::test]
async fn what_belongs_to_nobodys_request_follows_and_a_session_with_it() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.bucket.keep_up_once().await;
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    spare.bucket.keep_up_once().await;

    let record = serde_json::json!({ "id": "by8wg247q6zh", "name": "knob", "project": "knob", "version": null });
    spare.write("acme", ".shared/by8wg247q6zh.json", &record.to_string());
    spare.write("acme", ".sessions/0f.json", "{}");
    spare.bucket.keep_up_once().await;
    one.bucket.keep_up_once().await;
    assert_eq!(std::fs::read_to_string(one.root.join("tenants/.shares/by8wg247q6zh")).unwrap(), "acme");
    assert_eq!(one.read("acme", ".sessions/0f.json").as_deref(), Some("{}"));
    assert!(!spare.root.join("stored/tidied").exists() && one.root.join("stored/tidied").exists());

    // Its own word is no news to a server, nor is one it has heard.
    let puts = storage.puts.load(Ordering::Relaxed);
    one.bucket.keep_up_once().await;
    spare.bucket.keep_up_once().await;
    assert_eq!(storage.puts.load(Ordering::Relaxed), puts);
}

#[tokio::test]
async fn a_chat_begun_a_moment_ago_goes_on_at_the_spare() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    one.write("acme", ".sessions/0f.json", "{}");
    send_soon(&one.tenant("acme"));
    let began = std::time::Instant::now();
    while spare.finds("acme", ".sessions/0f.json").await.is_none() {
        assert!(began.elapsed() < Duration::from_secs(10), "it was never sent");
        spare.bucket.asked.lock().unwrap().clear();
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

#[tokio::test]
async fn a_call_that_changed_nothing_keeps_its_answer_when_the_account_is_replaced() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    let slow = before(&one.tenant("acme")).await;
    spare.saves("acme", "b.js", "2").await.unwrap();
    assert_eq!(one.finds("acme", "b.js").await.as_deref(), Some("2"));
    slow.settled().await.unwrap();
}

#[tokio::test]
async fn a_deleted_account_goes_from_the_spare_and_is_not_sent_again() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    one.saves("acme", "a.js", "1").await.unwrap();
    one.saves("bolt", "a.js", "1").await.unwrap();
    let spare = Server::spare(&storage);
    spare.bucket.arrive_all().await.unwrap();
    for id in ["acme", "bolt"] {
        assert!(one.bucket.delete(&TenantId::new(id).unwrap()).await.unwrap());
    }
    assert_eq!(spare.finds("bolt", "a.js").await, None, "by a request of its own");
    one.saves("other", "a.js", "1").await.unwrap();
    one.bucket.keep_up_once().await;
    spare.bucket.keep_up_once().await;
    spare.bucket.keep_up_once().await;
    assert_eq!(spare.read("acme", "a.js"), None);
    assert_eq!(spare.bucket.accounts_there().await.unwrap().iter().map(|id| id.as_str()).collect::<Vec<_>>(), ["other"]);
}

#[tokio::test]
async fn a_spare_opens_to_whom_the_server_does_and_stops_when_that_changes() {
    let storage = Storage::new();
    let one = Server::on(&storage);
    let spare = Server::spare(&storage);
    assert!(spare.bucket.doors().await.unwrap_err().contains("who may come in"));
    one.bucket.opens_to(Doors::new("acme aa\n".into(), &[]));
    one.bucket.keep_up_once().await;
    let doors = spare.bucket.doors().await.unwrap();
    assert_eq!(doors.tokens, "acme aa\n");
    spare.bucket.opens_to(doors);
    spare.bucket.keep_up_once().await;
    let moved = || tokio::time::timeout(Duration::from_millis(50), spare.bucket.doors_moved());
    assert!(moved().await.is_err(), "the same ones");

    one.bucket.opens_to(Doors::new(String::new(), &[TenantId::new("acme").unwrap()]));
    one.bucket.keep_up_once().await;
    spare.bucket.keep_up_once().await;
    moved().await.expect("told");
    assert_eq!(spare.bucket.doors().await.unwrap().revoked, ["acme"], "and it wrote nothing over them");
}
