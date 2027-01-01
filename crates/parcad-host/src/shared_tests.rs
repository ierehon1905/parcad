use super::*;
use crate::limits::Limits;
use crate::tenant::tests::{as_build, fresh_root, hosted_with};
use std::sync::Arc;

#[path = "shared/check_tests.rs"]
mod check;

const PLATE: &str = "return box(40, 20, 5);";

/// A server whose accounts can share, and one of its accounts.
pub(crate) struct Stand {
    root: PathBuf,
    shares: Arc<Shares>,
}

impl Stand {
    pub(crate) fn new(label: &str) -> Stand {
        let root = fresh_root(label);
        let tenants = root.join("tenants");
        std::fs::create_dir_all(&tenants).unwrap();
        let shares = Shares {
            at: "https://parts.example.test/p".to_string(),
            tenants,
            revoked: vec![TenantId::new("banned").unwrap()],
            window: Some("https://parts.example.test/app"),
            reports: true,
        };
        Stand { root, shares: Arc::new(shares) }
    }

    pub(crate) fn account(&self, id: &str) -> Arc<Tenant> {
        let limits = Limits { shared_parts: Some(2), ..Limits::hosted() };
        let mut tenant = Arc::try_unwrap(hosted_with(id, &self.shares.tenants, limits, None)).unwrap_or_else(|_| panic!("one holder"));
        tenant.shares = Some(self.shares.clone());
        Arc::new(tenant)
    }

    fn page(&self, link: &Link) -> Page {
        match self.shares.find(slug_of(link)) {
            Found::Page(page) => page,
            _ => panic!("{} opens no page", link.url),
        }
    }
}

impl Drop for Stand {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn slug_of(link: &Link) -> &str {
    link.url.rsplit('/').next().unwrap()
}

/// What a build would have made of the part as it is saved, without the kernel.
fn unbuilt(project: &str) -> Made {
    let script = projects::read(project).unwrap();
    let modules = projects::modules(project).unwrap();
    let digest = service::project_sha256(&script, &modules);
    let title = clean_title(&projects::part(project).unwrap().title);
    let mut sources = modules.clone();
    sources.insert(projects::SOURCE.to_string(), script);
    let files = [("part.3mf", b"3mf".to_vec()), ("part.stl", b"stl".to_vec()), ("part.step", b"step".to_vec()), (MESH, b"{}".to_vec()), (PICTURE, b"jpg".to_vec()), (LINK_PICTURE, b"marked".to_vec())];
    let mut files: Vec<(String, Vec<u8>)> = files.into_iter().map(|(name, bytes)| (name.to_string(), bytes)).collect();
    files.push((SOURCES.to_string(), serde_json::to_vec(&sources).unwrap()));
    let version = Version {
        folder: service::sha256_12(format!("{digest}{title}").as_bytes()),
        digest,
        title,
        on: 1_798_000_000,
        size_mm: [40.0, 20.0, 5.0],
        pieces: 1,
        variant: None,
        formats: vec!["3mf".to_string(), "stl".to_string(), "step".to_string()],
        not_copied: None,
    };
    Made { version, files }
}

fn share_unbuilt(project: &str) -> Result<Link, String> {
    let (tenant, shares) = here()?;
    own(project)?;
    refuse_taken_down(of_part(&tenant.root, project).as_ref())?;
    post(&tenant, &shares, project, unbuilt(project), None)
}

#[test]
fn a_link_is_the_same_through_every_version_and_every_stop() {
    let stand = Stand::new("shared-same");
    as_build(stand.account("acme"), || {
        projects::write("Desk clip", PLATE).unwrap();
        assert!(link("Desk clip").unwrap().is_none(), "nothing is shared until it is asked for");
        let first = share_unbuilt("Desk clip").unwrap();
        assert!(first.url.starts_with("https://parts.example.test/p/desk-clip-"), "{}", first.url);
        assert!(first.open && !first.in_search && !first.changed_since);
        assert_eq!(slug_of(&first).rsplit('-').next().unwrap().len(), 12);

        projects::write("Desk clip", "return box(50, 20, 5);").unwrap();
        let changed = link("Desk clip").unwrap().unwrap();
        assert!(changed.changed_since, "the page keeps the version that was shared");
        let kept = stand.page(&changed).folder;
        let again = share_unbuilt("Desk clip").unwrap();
        assert_eq!(again.url, first.url);
        assert!(!again.changed_since);
        assert!(!kept.exists(), "an earlier version is on the disk of nobody");

        let stopped = stop("Desk clip").unwrap();
        assert!(!stopped.open);
        assert!(matches!(stand.shares.find(slug_of(&first)), Found::NoLongerShared));
        assert!(stop("Desk clip").unwrap_err().contains("is not shared"));
        assert_eq!(share_unbuilt("Desk clip").unwrap().url, first.url, "sharing again brings the link back");
    });
}

#[test]
fn a_link_is_offered_once_and_only_for_a_part_never_shared() {
    let stand = Stand::new("shared-offer");
    as_build(stand.account("acme"), || {
        projects::write("Desk clip", PLATE).unwrap();
        projects::write("Known clip", PLATE).unwrap();
        share_unbuilt("Known clip").unwrap();
        assert!(!offer::due("Known clip"), "its owner has a link already");
        assert!(!offer::due("Nothing saved"));
        assert!(offer::due("Desk clip"));
        assert!(!offer::due("Desk clip"), "a second file brings no second offer");
        projects::rename("Desk clip", "Mounts/clip").unwrap();
        assert!(!offer::due("Mounts/clip"), "it is the same part under another name");
        projects::remove("Mounts/clip").unwrap();
        projects::write("Mounts/clip", PLATE).unwrap();
        assert!(offer::due("Mounts/clip"), "a new part under a name that was free");
    });
    as_build(stand.account("other"), || {
        projects::write("Desk clip", PLATE).unwrap();
        assert!(offer::due("Desk clip"), "another person's part of the same name");
    });
    let unshared = tenant::tests::hosted_at("plain", &stand.root.join("plain"));
    as_build(unshared, || {
        projects::write("Desk clip", PLATE).unwrap();
        assert!(!offer::due("Desk clip"), "a server with no public links offers none");
    });
}

#[test]
fn the_card_reads_the_link_of_its_part() {
    let stand = Stand::new("shared-card");
    let read = |project: &str| {
        let asked = serde_json::from_value(serde_json::json!({ "link": project })).unwrap();
        crate::parts_page::page(&asked).unwrap()
    };
    as_build(stand.account("acme"), || {
        projects::write("Desk clip", PLATE).unwrap();
        assert_eq!(read("Desk clip"), serde_json::json!({ "shares": true }));
        let shared = share_unbuilt("Desk clip").unwrap();
        assert_eq!(read("Desk clip")["link"]["url"], shared.url);
        assert_eq!(read("Nothing saved"), serde_json::json!({ "shares": false }));
    });
    let mut guest = Arc::try_unwrap(stand.account("bolt")).unwrap_or_else(|_| panic!("one holder"));
    guest.id = TenantId::guest("abcdefghjk");
    as_build(Arc::new(guest), || {
        projects::write("Desk clip-abcdefghjk", PLATE).unwrap();
        assert_eq!(read("Desk clip-abcdefghjk"), serde_json::json!({ "shares": true, "guest": true }), "told what a sign-in gives");
    });
}

#[tokio::test]
async fn the_pages_wait_is_answered_as_a_link_is_made_and_closed() {
    let stand = Stand::new("shared-wait");
    let acme = stand.account("acme");
    let drawn = as_build(acme.clone(), || {
        projects::write("clip", PLATE).unwrap();
        projects::digest("clip").unwrap()
    });
    for change in [share_unbuilt, stop] {
        let known = as_build(acme.clone(), || crate::parts_page::sharing("clip"));
        let told = || crate::parts_page::sharing("clip") != known;
        let wait = tenant::scoped(acme.clone(), crate::part_watch::changed("clip", "chat", &drawn, told, std::time::Duration::from_secs(20)));
        let press = async {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
            as_build(acme.clone(), || change("clip")).unwrap();
        };
        let started = std::time::Instant::now();
        let (answer, ()) = tokio::join!(wait, press);
        assert_eq!(answer.unwrap(), None, "the part itself is the one drawn");
        assert!(started.elapsed().as_secs() < 5, "answered after {:?}", started.elapsed());
    }
}

#[test]
fn a_search_engine_is_let_in_by_a_word_of_its_own_and_only_while_shared() {
    let stand = Stand::new("shared-search");
    as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        assert!(set_in_search("clip", true).unwrap_err().contains("share it first"));
        let link = share_unbuilt("clip").unwrap();
        assert!(!stand.page(&link).in_search);
        assert!(set_in_search("clip", true).unwrap().in_search);
        assert!(stand.page(&link).in_search);
        assert!(share_unbuilt("clip").unwrap().in_search, "a new version leaves the switch as it was");
    });
}

#[test]
fn a_link_follows_its_part_and_closes_for_good_with_it() {
    let stand = Stand::new("shared-moves");
    as_build(stand.account("acme"), || {
        projects::write("Mounts/clip", PLATE).unwrap();
        let link_before = share_unbuilt("Mounts/clip").unwrap();
        projects::rename("Mounts", "Desk").unwrap();
        assert_eq!(link("Desk/clip").unwrap().unwrap().url, link_before.url);

        projects::remove("Desk/clip").unwrap();
        assert!(matches!(stand.shares.find(slug_of(&link_before)), Found::NoLongerShared));
        projects::write("Desk/clip", PLATE).unwrap();
        assert!(link("Desk/clip").unwrap().is_none(), "another part of the name is not the one that was shared");
        assert_ne!(share_unbuilt("Desk/clip").unwrap().url, link_before.url);
    });
}

#[test]
fn an_account_shares_so_many_parts_and_no_more() {
    let stand = Stand::new("shared-limit");
    as_build(stand.account("acme"), || {
        for name in ["one", "two", "three"] {
            projects::write(name, PLATE).unwrap();
        }
        share_unbuilt("one").unwrap();
        share_unbuilt("two").unwrap();
        let refused = share_unbuilt("three").unwrap_err();
        assert!(refused.contains('2') && refused.contains("list_projects"), "{refused}");
        share_unbuilt("two").expect("a new version of a shared part takes no more room");
        stop("one").unwrap();
        share_unbuilt("three").unwrap();
    });
}

#[test]
fn a_link_taken_down_says_so_to_both_and_is_put_back_by_one_command() {
    let stand = Stand::new("shared-down");
    let link = as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        share_unbuilt("clip").unwrap()
    });
    take_down(&stand.shares.tenants, &link.url, Some("It copies a protected design.")).unwrap();
    assert!(matches!(stand.shares.find(slug_of(&link)), Found::TakenDown));
    as_build(stand.account("acme"), || {
        let shown = super::link("clip").unwrap().unwrap();
        assert!(!shown.open);
        assert_eq!(shown.taken_down.unwrap().why, "It copies a protected design.");
        let refused = share_unbuilt("clip").unwrap_err();
        assert!(refused.contains("It copies a protected design."), "{refused}");
    });
    let listed = list(&stand.shares.tenants);
    assert_eq!((listed.len(), listed[0].account.as_str(), listed[0].open), (1, "acme", false));

    let id = slug_of(&link).rsplit('-').next().unwrap();
    take_down(&stand.shares.tenants, id, None).unwrap();
    assert!(matches!(stand.shares.find(slug_of(&link)), Found::Page(_)));
    assert!(take_down(&stand.shares.tenants, "https://parts.example.test/p/nothing", Some("x")).unwrap_err().contains("parcad shared list"));
}

#[test]
fn no_address_leads_anywhere_but_to_a_part_that_is_shared() {
    let stand = Stand::new("shared-addresses");
    let link = as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        share_unbuilt("clip").unwrap()
    });
    let id = slug_of(&link).rsplit('-').next().unwrap();
    let elsewhere = |slug: &str| matches!(stand.shares.find(slug), Found::Elsewhere(to) if to == slug_of(&link));
    assert!(elsewhere(id) && elsewhere(&format!("another-name-{id}")), "the letters find it, whatever is before them");
    for nowhere in ["", "-", ".", "..", "acme", "clip", "../acme", "clip-..", "clip-aaaaaaaaaaaa", "clip-AAAAAAAAAAAA", "%2e%2e"] {
        assert!(matches!(stand.shares.find(nowhere), Found::Nothing), "{nowhere:?}");
    }
    let page = stand.page(&link);
    for private in [SOURCES, "../../acme", "part.js", "parcad.json", "part.", "", "part.exe", "/etc/passwd"] {
        assert!(page.file(private).is_none(), "{private:?} is served");
    }
    assert_eq!(page.file("part.stl").unwrap().bytes, b"stl", "kept packed and sent whole");
    assert_eq!(page.file("part.step").unwrap().filename.as_deref(), Some("clip.step"));
    assert_eq!(page.file(&page.link_picture_name()).unwrap().bytes, b"marked");
    std::fs::remove_file(page.folder.join(LINK_PICTURE)).unwrap();
    assert_eq!(page.file(&page.link_picture_name()).unwrap().bytes, b"jpg", "a part shared before there were two");
}

#[test]
fn a_shared_file_is_saved_under_its_parts_title_in_any_script() {
    let stand = Stand::new("shared-names");
    for (project, title, saved) in [
        ("holder", "Кронштейн M6", "Кронштейн M6.stl"),
        ("hook", "壁掛け: フック", "壁掛け- フック.stl"),
        ("clip", "Desk clip", "desk-clip.stl"),
        ("odd", "?!", "part.stl"),
    ] {
        let link = as_build(stand.account(project), || {
            projects::write(project, PLATE).unwrap();
            projects::set_title(project, title).unwrap();
            share_unbuilt(project).unwrap()
        });
        assert_eq!(stand.page(&link).file("part.stl").unwrap().filename.as_deref(), Some(saved), "{title}");
    }
}

#[test]
fn an_account_refused_by_the_server_has_no_pages() {
    let stand = Stand::new("shared-revoked");
    let link = as_build(stand.account("banned"), || {
        projects::write("clip", PLATE).unwrap();
        share_unbuilt("clip").unwrap()
    });
    assert!(matches!(stand.shares.find(slug_of(&link)), Found::NoLongerShared));
}

#[test]
fn a_copy_is_the_whole_part_under_a_name_that_is_free() {
    let stand = Stand::new("shared-copy");
    let link = as_build(stand.account("acme"), || {
        projects::write("Desk/clip", "import { WIDTH } from \"./sizes.js\";\nreturn box(WIDTH, 20, 5);").unwrap();
        projects::write_file("Desk/clip", "sizes.js", "export const WIDTH = 40;").unwrap();
        projects::set_title("Desk/clip", "Clip for a desk").unwrap();
        share_unbuilt("Desk/clip").unwrap()
    });
    as_build(stand.account("bolt"), || {
        let first = copy(&link.url).unwrap();
        let second = copy(slug_of(&link)).unwrap();
        assert_ne!(first, second, "a second copy replaces nothing");
        assert_eq!(projects::part(&first).unwrap().title, "Clip for a desk");
        assert!(projects::modules(&second).unwrap()["sizes.js"].contains("WIDTH = 40"));
        assert!(super::link(&first).unwrap().is_none(), "a copy is private");
        assert!(copy("https://parts.example.test/p/none").unwrap_err().contains("the whole link"));
    });
}

#[test]
fn a_part_built_from_others_is_not_copied_and_a_stranger_is_not_told_which() {
    let leans = crate::script::LeansOn { parts: vec!["Secret/engine".to_string()], fonts: Vec::new() };
    let why = not_copied(&leans).unwrap();
    assert!(why.contains("Secret/engine"), "its owner reads what it leans on: {why}");
    assert!(not_copied(&crate::script::LeansOn::default()).is_none());

    let stand = Stand::new("shared-leans");
    let link = as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        let (tenant, shares) = here().unwrap();
        let mut made = unbuilt("clip");
        made.version.not_copied = Some(why.clone());
        post(&tenant, &shares, "clip", made, None).unwrap()
    });
    let html = crate::shared_page::part(&stand.shares, &stand.page(&link), &crate::shared_page::Build("b".to_string()));
    assert!(!html.contains("Secret") && !html.contains("Make my own version"), "{html}");
    as_build(stand.account("bolt"), || {
        let refused = copy(&link.url).unwrap_err();
        assert!(refused.contains("not copied") && !refused.contains("Secret"), "{refused}");
    });
}

#[test]
fn a_page_holds_the_part_and_nothing_of_who_made_it() {
    let stand = Stand::new("shared-page");
    let link = as_build(stand.account("acme-4711"), || {
        projects::write("Private folder/clip", "// for my flat at Example street 5\nreturn box(40, 20, 5);").unwrap();
        projects::set_title("Private folder/clip", "</title><script>alert(1)</script>\u{202e}\" onload=\"x").unwrap();
        share_unbuilt("Private folder/clip").unwrap()
    });
    let page = stand.page(&link);
    let build = crate::shared_page::Build("b".to_string());
    let pages = [
        crate::shared_page::part(&stand.shares, &page, &build),
        crate::shared_page::report(&page, &build),
        crate::shared_page::reported(&page, &build),
        crate::shared_page::no_longer_shared(&build),
        crate::shared_page::taken_down(&build),
    ];
    for html in &pages {
        for secret in ["acme", "4711", "Private folder", "Example street", "tenants"] {
            assert!(!html.contains(secret), "{secret:?} is on a page: {html}");
        }
        assert!(!html.contains("<script>alert") && !html.contains("\u{202e}") && !html.contains("\" onload"), "{html}");
    }
    assert!(pages[0].contains("40 × 20 × 5 mm"), "a whole length has no decimals: {}", pages[0]);
    assert!(pages[0].contains("og:description\" content=\"Turn it in 3D,"), "a messenger is told what to do with the part and no sizes: {}", pages[0]);
    assert!(pages[0].contains("noindex"), "kept out of search until its owner says so");
    assert!(link.url.contains("/p/title-script-alert-1-"), "{}", link.url);
}

#[test]
fn the_sweep_keeps_a_shared_part_and_closes_the_link_of_one_that_is_gone() {
    let stand = Stand::new("shared-sweep");
    let (kept, gone) = as_build(stand.account("acme"), || {
        projects::write("kept", PLATE).unwrap();
        projects::write("gone", PLATE).unwrap();
        (share_unbuilt("kept").unwrap(), share_unbuilt("gone").unwrap())
    });
    let root = stand.shares.tenants.join("acme");
    let mut spared = kept_for_links(&root);
    spared.sort();
    assert_eq!(spared, ["gone", "kept"]);
    std::fs::remove_dir_all(root.join("gone.parcad")).unwrap();
    settle(&root);
    assert!(matches!(stand.shares.find(slug_of(&gone)), Found::NoLongerShared));
    assert!(matches!(stand.shares.find(slug_of(&kept)), Found::Page(_)));

    std::fs::remove_dir_all(&root).unwrap();
    assert_eq!(sweep(&stand.shares.tenants), 2, "an account that is gone leaves no links");
    assert!(matches!(stand.shares.find(slug_of(&kept)), Found::Nothing));
}

#[test]
fn a_part_no_longer_shared_has_all_its_days_again() {
    let stand = Stand::new("shared-days");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
    let part = stand.shares.tenants.join("acme/clip.parcad");
    as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        share_unbuilt("clip").unwrap();
        crate::storage::set_modified(&part, long_ago).unwrap();
        link("clip").unwrap();
        assert_eq!(std::fs::metadata(&part).unwrap().modified().unwrap(), long_ago, "looking at a link is not using the part");
        stop("clip").unwrap();
    });
    let used = std::fs::metadata(&part).unwrap().modified().unwrap();
    assert!(used.elapsed().unwrap().as_secs() < 60, "the next sweep would take the part with its link");
}

#[test]
fn a_part_and_a_folder_of_one_name_go_each_without_the_other() {
    let stand = Stand::new("shared-one-name");
    as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        projects::write("clip/wide", PLATE).unwrap();
        let wide = share_unbuilt("clip/wide").unwrap();
        projects::rename("clip", "hook").unwrap();
        assert_eq!(link("clip/wide").unwrap().unwrap().url, wide.url);
        projects::write("clip", PLATE).unwrap();
        projects::remove("clip").unwrap();
        assert!(link("clip/wide").unwrap().unwrap().open, "only the part called clip was deleted");
        projects::rename("clip", "Desk").unwrap();
        assert_eq!(link("Desk/wide").unwrap().unwrap().url, wide.url);
    });
}

#[test]
fn what_happened_while_a_page_was_being_made_stands() {
    let stand = Stand::new("shared-meanwhile");
    as_build(stand.account("acme"), || {
        let (tenant, shares) = here().unwrap();
        projects::write("gone", PLATE).unwrap();
        let made = unbuilt("gone");
        projects::remove("gone").unwrap();
        let refused = post(&tenant, &shares, "gone", made, None).unwrap_err();
        assert!(refused.contains("moved or deleted"), "{refused}");
        assert!(records(&tenant.root).is_empty(), "a page of a part that is not there is one nobody could close");

        projects::write("clip", PLATE).unwrap();
        let link = share_unbuilt("clip").unwrap();
        let before = of_part(&tenant.root, "clip").unwrap();
        take_down(&stand.shares.tenants, &link.url, Some("It copies a protected design.")).unwrap();
        keep(&tenant.root, &before).unwrap();
        assert!(matches!(stand.shares.find(slug_of(&link)), Found::TakenDown), "an owner's change in flight does not open it again");
    });
}

#[test]
fn an_example_and_a_machine_of_ones_own_share_nothing() {
    let root = fresh_root("shared-nowhere");
    as_build(hosted_with("acme", &root, Limits::hosted(), None), || {
        projects::write("clip", PLATE).unwrap();
        assert!(!offered());
        assert!(share("clip", None).is_err());
    });
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_title_is_one_readable_line() {
    for (written, read) in [
        ("  Desk\n\tclip  ", "Desk clip"),
        ("\u{200b}\u{202e}", "A part"),
        ("Кронштейн", "Кронштейн"),
        ("", "A part"),
    ] {
        assert_eq!(clean_title(written), read);
    }
    assert!(clean_title(&"long ".repeat(100)).chars().count() <= TITLE_LENGTH);
    assert_eq!(address_name("Кронштейн"), "", "no letters an address can carry: the link is its id alone");
}

/// The whole of it on the kernel: what is measured, exported and drawn.
#[test]
#[ignore = "needs the kernel worker"]
fn a_part_is_shared_as_the_kernel_measures_it() {
    let stand = Stand::new("shared-built");
    as_build(stand.account("acme"), || {
        projects::write("clip", "return { bodies: { clip: box(40, 20, 5), desk: box(100, 100, 10).at(0, 0, 20).reference() } };").unwrap();
        let link = share("clip", None).unwrap();
        let page = stand.page(&link);
        assert_eq!(page.version.size_mm, [40.0, 20.0, 5.0], "without the thing it holds");
        assert_eq!(page.version.pieces, 1);
        assert_eq!(page.version.formats, ["3mf", "stl", "step"]);
        for file in ["part.3mf", "part.stl", "part.step", "part.json", "x.jpg", "x-link.jpg"] {
            let bytes = page.file(file).unwrap_or_else(|| panic!("{file} is missing")).bytes;
            assert!(!bytes.windows(4).any(|four| four == b"acme"), "{file} names the account");
        }
        assert!(failing("clip").unwrap().0.is_empty());

        projects::write("sheet", "return box(30, 30, 0.1);").unwrap();
        share("sheet", None).unwrap();
        assert!(!failing("sheet").unwrap().0.is_empty(), "a wall no printer lays is named to the assistant");

        projects::write("broken", "return box(1, 1);").unwrap();
        stop("sheet").unwrap();
        assert!(share("broken", None).is_err());
        assert!(super::link("broken").unwrap().is_none(), "a part that does not build gets no link");
    });
}

/// Whatever the page asks for, and one thing no page may.
struct Built;
impl crate::assets::Assets for Built {
    fn get(&self, path: &str) -> Option<crate::assets::Asset> {
        self.contains(path).then(|| crate::assets::Asset { bytes: path.as_bytes().to_vec(), mime_type: "text/javascript".to_string() })
    }
    fn contains(&self, path: &str) -> bool {
        ["shared.js", "shared.css", "viewer.html"].contains(&path)
    }
    fn how_to_embed(&self) -> String {
        String::new()
    }
}

#[test]
fn the_pages_open_to_anyone_and_stop_with_the_link() {
    use crate::http::tests::{bearer, exchange, serving};
    let stand = Stand::new("shared-http");
    let link = as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        share_unbuilt("clip").unwrap()
    });
    let tokens = stand.root.join("tokens");
    let acme = tenant::issue(TenantId::new("acme").unwrap(), &tokens).unwrap();
    let accounts = tenant::Accounts::read(&tokens, &stand.shares.tenants, tenant::tests::links()).unwrap().sharing("https://parts.example.test/p");
    let port = serving(Arc::new(Built), Some(accounts));
    let get = |path: &str| exchange(port, "GET", path, &[], "");
    let here = format!("/p/{}", slug_of(&link));

    let page = get(&here);
    assert_eq!(page.status, 200, "{}", page.body);
    let policy = page.header("content-security-policy").unwrap();
    assert!(policy.contains("default-src 'none'") && policy.contains("script-src 'self'") && !policy.contains("unsafe"), "{policy}");
    assert_eq!((page.header("cache-control"), page.header("x-robots-tag")), (Some("no-cache"), Some("noindex")));
    assert!(page.body.contains("og:image\" content=\"https://parts.example.test/p/"), "a messenger needs the whole address: {}", page.body);
    assert!(!page.body.contains("Report this part"), "with no edge a report would reach nobody");
    assert_eq!(get(&format!("{here}/report")).status, 404);

    let file = get(&format!("{here}/part.stl"));
    assert_eq!((file.status, file.header("content-disposition")), (200, Some("attachment; filename=\"clip.stl\"")));
    let tag = file.header("etag").unwrap().to_string();
    assert_eq!(exchange(port, "GET", &format!("{here}/part.stl"), &[("If-None-Match", &tag)], "").status, 304);
    let moved = get(&format!("/p/old-name-{}", here.rsplit('-').next().unwrap()));
    assert_eq!((moved.status, moved.header("location")), (308, Some(here.as_str())));
    for (path, status) in [("/p/-/shared.js", 200), ("/p/-/viewer.html", 404), ("/p/nothing", 404), ("/p/%2e%2e/acme", 404), ("/p/..%2f..%2facme", 404)] {
        assert_eq!(get(path).status, status, "{path}");
    }

    let owner = [("Content-Type", "application/json"), ("Authorization", &bearer(&acme))];
    assert_eq!(exchange(port, "POST", "/api/shared/clip", &owner[..1], "{\"do\":\"stop\"}").status, 401, "only its owner closes a link");
    let stopped = exchange(port, "POST", "/api/shared/clip", &owner, "{\"do\":\"stop\"}");
    assert_eq!(stopped.status, 200, "{}", stopped.body);
    let closed = get(&here);
    assert_eq!(closed.status, 410);
    assert!(closed.body.contains("no longer shared"), "{}", closed.body);
    assert_eq!(exchange(port, "GET", &format!("{here}/part.stl"), &[("If-None-Match", &tag)], "").status, 410, "nor from what a browser kept");
}

#[test]
fn an_account_out_of_builds_can_still_close_its_link() {
    use crate::http::tests::{bearer, exchange, serving};
    let stand = Stand::new("shared-out-of-builds");
    let link = as_build(stand.account("acme"), || {
        projects::write("clip", PLATE).unwrap();
        let link = share_unbuilt("clip").unwrap();
        assert!(!crate::mcp::sharing_builds(br#"{"project":"clip","stop":true}"#));
        assert!(!crate::mcp::sharing_builds(br#"{"project":"clip","in_search":false}"#), "the page keeps its version");
        assert!(crate::mcp::sharing_builds(br#"{"project":"clip"}"#));
        link
    });
    let tokens = stand.root.join("tokens");
    let acme = tenant::issue(TenantId::new("acme").unwrap(), &tokens).unwrap();
    let spent = tenant::Policy { limits: Limits { build_seconds_per_day: Some(0), ..Limits::hosted() }, ..tenant::Policy::hosted() };
    let accounts = tenant::Accounts::read(&tokens, &stand.shares.tenants, tenant::tests::links()).unwrap().sharing("https://parts.example.test/p").governed(spent);
    let port = serving(Arc::new(Built), Some(accounts));
    let owner = [("Content-Type", "application/json"), ("Authorization", &bearer(&acme))];
    let asked = |what: &str| exchange(port, "POST", "/api/shared/clip", &owner, what);
    assert_eq!(asked("{\"do\":\"share\"}").status, 429, "sharing builds the part");
    assert_eq!(asked("{\"do\":\"in_search\",\"on\":true}").status, 200);
    assert_eq!(asked("{\"do\":\"stop\"}").status, 200);
    assert!(matches!(stand.shares.find(slug_of(&link)), Found::NoLongerShared));
}
