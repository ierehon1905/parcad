//! The pages of a part shared by link: the part, a link that opens no more, and the report of one.
//!
//! Whole on arrival: the title, the sizes and the files are read, and a link
//! pasted into a messenger is drawn, by things that run no script. The script
//! (`app/src/shared/`) only turns the part in 3D. Everything a person wrote is
//! escaped here, and the policy these pages are sent with ([`POLICY`]) runs
//! nothing that is not the server's own file: parcad.dev is also where people
//! are signed in.

use crate::shared::{Page, Shares};

/// What a browser may load for these pages: files of this server and nothing else.
pub const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; \
     font-src 'self'; connect-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

/// Where the pages' own files are, among the links: no id is a dash.
pub const ASSETS: &str = "/p/-/";

/// Their build: a page names it with each file, so a new one is fetched and an old one kept for good.
#[derive(Clone, Debug)]
pub struct Build(pub String);

/// `text` in a page, between tags or in a quoted attribute.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

/// A length as the page says it: to a tenth, and a whole one without it.
fn length(mm: f64) -> String {
    let tenths = format!("{mm:.1}");
    tenths.strip_suffix(".0").unwrap_or(&tenths).to_string()
}

fn size(page: &Page) -> String {
    let [x, y, z] = page.version.size_mm.map(length);
    format!("{x} × {y} × {z} mm")
}

struct Head<'a> {
    title: &'a str,
    /// Whether a search engine may list the page.
    found: bool,
    /// What a messenger and a search engine read; empty for a page neither shows.
    more: String,
}

fn whole(build: &Build, head: &Head, body: &str) -> String {
    let Build(build) = build;
    let robots = if head.found { "" } else { "<meta name=\"robots\" content=\"noindex\">\n" };
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<meta name="color-scheme" content="dark">
<meta name="theme-color" content="#000000">
<title>{title}</title>
{robots}{more}<link rel="icon" href="{ASSETS}favicon.svg" type="image/svg+xml">
<link rel="icon" href="{ASSETS}favicon-96.png" type="image/png" sizes="96x96">
<link rel="apple-touch-icon" href="{ASSETS}apple-touch-icon.png">
<link rel="preload" href="{ASSETS}geist.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="{ASSETS}shared.css?v={build}">
</head>
<body>
<header><a class="brand" href="https://parcad.dev/">ParCAD</a><a href="https://parcad.dev/">Make parts <span class="wide">by chatting </span>with AI</a></header>
{body}
</body>
</html>
"##,
        title = escaped(head.title),
        more = head.more,
    )
}

/// The page of a part that is shared.
pub fn part(shares: &Shares, page: &Page, build: &Build) -> String {
    let version = &page.version;
    let title = escaped(&version.title);
    let at = format!("{}/{}", shares.at, page.slug);
    let here = format!("/p/{}", page.slug);
    let prints = version.formats.iter().any(|format| format == "3mf");
    let said = if prints { "Turn it in 3D, download it for your printer." } else { "Turn it in 3D, download it as STEP." };
    let description = format!("{}. {said}", size(page));
    let picture = format!("{at}/{}", page.picture_name());
    let more = format!(
        r#"<meta name="description" content="{description}">
<link rel="canonical" href="{at}">
<meta property="og:type" content="website">
<meta property="og:site_name" content="ParCAD">
<meta property="og:url" content="{at}">
<meta property="og:title" content="{title}">
<meta property="og:description" content="{description}">
<meta property="og:image" content="{picture}">
<meta property="og:image:type" content="image/jpeg">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="{title}">
<meta name="twitter:card" content="summary_large_image">
<script type="module" src="{ASSETS}shared.js?v={build}"></script>
"#,
        build = build.0,
    );

    let pieces = if version.pieces > 1 { format!(" · {} pieces", version.pieces) } else { String::new() };
    let variant = version.variant.as_deref().map_or_else(String::new, |variant| format!("<p class=\"dim\">Variant: {}</p>\n", escaped(variant)));
    let files = if prints {
        format!(
            r#"<a class="button main" href="{here}/part.3mf" download>Download for 3D printing</a>
<h2 class="wide dim">Other formats</h2>
<div class="pair"><a class="button" href="{here}/part.stl" download>STL</a><a class="button" href="{here}/part.step" download>STEP</a></div>"#
        )
    } else {
        format!(r#"<a class="button main" href="{here}/part.step" download>Download STEP</a>"#)
    };
    let copy = match shares.window.filter(|_| page.copied()) {
        Some(window) => format!(
            r#"<div class="own">
<h2>Want it different?</h2>
<p class="dim">Take a copy and ask Claude or ChatGPT to change it. You sign in with Google, GitHub or email.</p>
<a class="button" href="{window}/?copy={id}" rel="nofollow">Make my own version</a>
</div>"#,
            window = escaped(window.trim_end_matches('/')),
            id = page.id,
        ),
        None => String::new(),
    };
    let report = if shares.reports { format!("<a class=\"report dim\" href=\"{here}/report\" rel=\"nofollow\">Report this part</a>\n") } else { String::new() };
    let body = format!(
        r#"<main class="part">
<div id="view" data-mesh="{here}/part.json?v={version_name}"><img src="{here}/{picture_name}" alt="{title}" width="1200" height="630"></div>
<section>
<h1>{title}</h1>
<p class="dim">{size}{pieces}</p>
{variant}<div class="files">
{files}
</div>
{copy}
{report}</section>
</main>"#,
        size = size(page),
        picture_name = page.picture_name(),
        version_name = page.picture_name().trim_end_matches(".jpg"),
    );
    whole(build, &Head { title: &format!("{} · ParCAD", version.title), found: page.in_search, more }, &body)
}

fn message(build: &Build, title: &str, text: &str) -> String {
    let body = format!("<main class=\"said\">\n<h1>{title}</h1>\n<p class=\"dim\">{text}</p>\n</main>");
    whole(build, &Head { title: &format!("{title} · ParCAD"), found: false, more: String::new() }, &body)
}

pub fn no_longer_shared(build: &Build) -> String {
    message(build, "This part is no longer shared", "Whoever made it closed the link. If you still need the part, ask them.")
}

pub fn taken_down(build: &Build) -> String {
    message(build, "This part was taken down", "It broke the rules for shared parts.")
}

pub fn nothing_here(build: &Build) -> String {
    message(build, "There is no part at this link", "Check that you opened the whole link, down to its last letter.")
}

/// Why somebody reports a part, as the form offers it and the edge passes it on (`edge/src/reports.ts`).
pub const REASONS: [(&str, &str); 4] = [
    ("copied", "It copies someone’s work"),
    ("illegal", "It is dangerous or illegal"),
    ("personal", "It shows someone’s personal details"),
    ("other", "Something else"),
];

/// A form and no script: it is sent to its own address, where the edge takes it (docs/HOSTING.md, "Shared parts").
pub fn report(page: &Page, build: &Build) -> String {
    let title = escaped(&page.version.title);
    let here = format!("/p/{}", page.slug);
    let reasons: String = REASONS
        .iter()
        .map(|(value, label)| format!("<label class=\"choice\"><input type=\"radio\" name=\"reason\" value=\"{value}\" required> {label}</label>\n"))
        .collect();
    let body = format!(
        r#"<main class="said">
<h1>Report “{title}”</h1>
<form method="post" action="{here}/report">
<fieldset>
<legend>What is wrong with it?</legend>
{reasons}</fieldset>
<label>What should we know?<textarea name="details" rows="5" maxlength="2000" required></textarea></label>
<label>Your name and email, if you want an answer<input name="contact" maxlength="200" autocomplete="email"></label>
<p class="dim">By sending this you confirm that you believe it is true.</p>
<div class="pair"><button class="button main">Send the report</button><a class="button" href="{here}">Back to the part</a></div>
</form>
</main>"#
    );
    whole(build, &Head { title: "Report a part · ParCAD", found: false, more: String::new() }, &body)
}

pub fn not_reported(page: &Page, build: &Build) -> String {
    let body = format!(
        r#"<main class="said">
<h1>Your report did not get through</h1>
<p class="dim">Go back: what you wrote is still in the form. Send it again in a few minutes.</p>
<a class="button" href="/p/{}/report">Back to the report</a>
</main>"#,
        page.slug
    );
    whole(build, &Head { title: "Report not sent · ParCAD", found: false, more: String::new() }, &body)
}

pub fn reported(page: &Page, build: &Build) -> String {
    let body = format!(
        r#"<main class="said">
<h1>Your report is sent</h1>
<p class="dim">A person reads it and decides whether the part stays.</p>
<a class="button" href="/p/{}">Back to the part</a>
</main>"#,
        page.slug
    );
    whole(build, &Head { title: "Report sent · ParCAD", found: false, more: String::new() }, &body)
}
