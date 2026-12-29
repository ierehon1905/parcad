//! The languages the chat's page is said in, besides the English it carries.
//!
//! The page asks for the person's once it knows them, so it grows by none, and a
//! new or a mended list reaches the pages chats already keep. A language is a
//! file of `app/src/viewer/languages/` and a line here; what its words mean is
//! `app/src/words-en.ts`.

macro_rules! list {
    ($language:literal) => {
        ($language, include_str!(concat!("../../../app/src/viewer/languages/", $language, ".json")))
    };
}

/// Portuguese is Brazil's; `zh` is Chinese in the simplified script and `zh-tw` in the traditional one.
const LISTS: &[(&str, &str)] = &[
    list!("de"),
    list!("es"),
    list!("fr"),
    list!("id"),
    list!("it"),
    list!("ja"),
    list!("ko"),
    list!("pl"),
    list!("pt"),
    list!("ru"),
    list!("tr"),
    list!("zh"),
    list!("zh-tw"),
];

/// A browser's list of languages is short; one longer was made up.
const MOST_ASKED: usize = 20;

/// The list of the first of these language tags there is one for: `{ language, words }`, or empty for a page to stay in English.
pub fn first_of(asked: &[String]) -> serde_json::Value {
    let found = asked.iter().take(MOST_ASKED).find_map(|tag| {
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        let traditional = ["zh-hant", "zh-tw", "zh-hk", "zh-mo"].iter().any(|other| tag.starts_with(other));
        let language = if traditional { "zh-tw" } else { tag.split('-').next()? };
        LISTS.iter().find(|(has, _)| *has == language)
    });
    let Some((language, list)) = found else { return serde_json::json!({}) };
    let words: serde_json::Value = serde_json::from_str(list).expect("a test reads every list");
    serde_json::json!({ "language": language, "words": words })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn language(asked: &[&str]) -> Option<String> {
        let asked: Vec<String> = asked.iter().map(ToString::to_string).collect();
        first_of(&asked)["language"].as_str().map(str::to_owned)
    }

    #[test]
    fn the_first_language_asked_for_that_there_is() {
        assert_eq!(language(&["ru-RU"]).as_deref(), Some("ru"));
        assert_eq!(language(&["pt_BR"]).as_deref(), Some("pt"));
        assert_eq!(language(&["sv-SE", "de-AT"]).as_deref(), Some("de"));
        assert_eq!(language(&["zh-Hans-CN"]).as_deref(), Some("zh"));
        assert_eq!(language(&["zh-TW"]).as_deref(), Some("zh-tw"));
        assert_eq!(language(&["zh-Hant-HK", "en"]).as_deref(), Some("zh-tw"));
        assert_eq!(language(&["", "constructor", "en-US"]), None);
        assert_eq!(language(&[]), None);
    }

    #[test]
    fn every_list_in_the_folder_is_served() {
        let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/src/viewer/languages");
        let mut files: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .filter_map(|entry| Some(entry.unwrap().file_name().to_str()?.strip_suffix(".json")?.to_owned()))
            .collect();
        files.sort();
        assert_eq!(files, LISTS.iter().map(|(language, _)| *language).collect::<Vec<_>>());
        for language in files {
            assert!(first_of(&[language.clone()])["words"]["myParts"].is_string(), "{language}");
        }
    }
}
