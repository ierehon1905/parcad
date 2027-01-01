//! The name a browser saves a download under: `Content-Disposition`, by
//! RFC 6266 and RFC 8187.

/// The header's value. `disposition` is `attachment` or `inline`. A name that
/// can stand between quotes as it is goes there alone; any other is sent
/// whole in `filename*`, with an ASCII stand-in for a client that reads only
/// `filename`.
pub(super) fn naming(disposition: &str, name: &str) -> String {
    let plain = plain(name);
    if plain == name {
        return format!("{disposition}; filename=\"{name}\"");
    }
    format!("{disposition}; filename=\"{plain}\"; filename*=UTF-8''{}", crate::service::percent_encoded(name))
}

/// `name` with what a quoted ASCII string cannot carry taken out: a quote ends
/// it, and browsers read a percent sign as the start of an escaped byte.
fn plain(name: &str) -> String {
    let kept: String = name.chars().filter(|c| matches!(c, ' '..='~') && !matches!(c, '"' | '\\' | '%')).collect();
    if kept == name {
        return kept;
    }
    let (stem, extension) = kept.rsplit_once('.').unwrap_or((&kept, ""));
    let stem = stem.trim_matches(|c: char| !c.is_ascii_alphanumeric());
    let stem = if stem.is_empty() { "part" } else { stem };
    if extension.is_empty() { stem.to_string() } else { format!("{stem}.{extension}") }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// What a download is named, and the header that says so.
    pub(crate) const NAMED: [(&str, &str); 10] = [
        ("Wall hook v1.2.3mf", r#"filename="Wall hook v1.2.3mf""#),
        ("base; lid's <b>.stl", r#"filename="base; lid's <b>.stl""#),
        ("Кронштейн.3mf", "filename=\"part.3mf\"; filename*=UTF-8''%D0%9A%D1%80%D0%BE%D0%BD%D1%88%D1%82%D0%B5%D0%B9%D0%BD.3mf"),
        ("Кронштейн M6.step", "filename=\"M6.step\"; filename*=UTF-8''%D0%9A%D1%80%D0%BE%D0%BD%D1%88%D1%82%D0%B5%D0%B9%D0%BD%20M6.step"),
        ("壁掛け.3mf", "filename=\"part.3mf\"; filename*=UTF-8''%E5%A3%81%E6%8E%9B%E3%81%91.3mf"),
        ("Rocket 🚀.3mf", "filename=\"Rocket.3mf\"; filename*=UTF-8''Rocket%20%F0%9F%9A%80.3mf"),
        ("5\" clamp.3mf", "filename=\"5 clamp.3mf\"; filename*=UTF-8''5%22%20clamp.3mf"),
        ("grid%20fit.3mf", "filename=\"grid20fit.3mf\"; filename*=UTF-8''grid%2520fit.3mf"),
        ("a\\b'c*(d).3mf", "filename=\"ab'c*(d.3mf\"; filename*=UTF-8''a%5Cb%27c%2A%28d%29.3mf"),
        ("крышка", "filename=\"part\"; filename*=UTF-8''%D0%BA%D1%80%D1%8B%D1%88%D0%BA%D0%B0"),
    ];

    #[test]
    fn a_download_is_named_in_whatever_script_its_part_is() {
        for (name, header) in NAMED {
            assert_eq!(naming("attachment", name), format!("attachment; {header}"));
        }
        assert_eq!(naming("inline", "полка-studio.png"), "inline; filename=\"studio.png\"; filename*=UTF-8''%D0%BF%D0%BE%D0%BB%D0%BA%D0%B0-studio.png");
        let long = format!("{}.3mf", "ж".repeat(125));
        assert_eq!(naming("attachment", &long), format!("attachment; filename=\"part.3mf\"; filename*=UTF-8''{}.3mf", "%D0%B6".repeat(125)));
        assert!(naming("attachment", "a\r\nSet-Cookie: x\u{7f}.3mf").bytes().all(|b| matches!(b, b' '..=b'~')), "nothing in a name starts another header");
    }
}
