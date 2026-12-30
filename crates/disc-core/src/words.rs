//! What the app says when something happens. Every sentence comes from the interface's own
//! language files, so one situation reads the same wherever it is found, in the language in use.
//! A message is that sentence, and on a second line, where there is one, the technical detail
//! behind it: for a report, never needed to know what to do.

use std::collections::HashMap;
use std::fmt::Display;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::{LazyLock, RwLock};

type Words = HashMap<String, String>;

/// The language every key exists in, for what is said before the page has sent its own.
static SOURCE: LazyLock<Words> = LazyLock::new(|| serde_json::from_str(include_str!("../../../src/i18n/locales/zh-CN.json")).expect("the shipped language file"));
static IN_USE: RwLock<Option<Words>> = RwLock::new(None);

/// Takes up the language the interface is shown in.
pub fn set(words: Words) {
    *IN_USE.write().unwrap_or_else(|e| e.into_inner()) = Some(words);
}

/// The text under `key`; `say!` also fills it in.
pub fn text(key: &str) -> String {
    let words = IN_USE.read().unwrap_or_else(|e| e.into_inner());
    let found = words.as_ref().and_then(|w| w.get(key)).or_else(|| SOURCE.get(key));
    debug_assert!(found.is_some(), "no text under {key}");
    found.cloned().unwrap_or_else(|| key.into())
}

/// `say!("drive.none")`, or `say!("cal.rung", n = 3, of = 56)` for a text with blanks.
#[macro_export]
macro_rules! say {
    ($key:expr) => { $crate::words::text($key) };
    ($key:expr, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::words::text($key)$(.replace(concat!("{", stringify!($name), "}"), &$value.to_string()))+
    };
}

/// `message` with the technical detail behind it, added to what it already has.
pub fn because(message: impl Into<String>, why: impl Display) -> String {
    let (mut message, why) = (message.into(), why.to_string());
    let why = why.lines().map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("; ");
    if !why.is_empty() {
        message.push_str(if message.contains('\n') { "; " } else { "\n" });
        message.push_str(&why);
    }
    message
}

/// The technical part of a message, to stand behind another sentence: its detail, or all of it
/// when it has none.
pub fn detail(message: &str) -> &str {
    message.split_once('\n').map_or(message, |(_, detail)| detail)
}

/// A failure nobody but a developer can do anything about.
pub fn internal(what: impl Display) -> String {
    because(say!("app.internal"), what)
}

/// What a job that was stopped ends with: compared against, never shown.
pub const CANCELLED: &str = "cancelled";

pub fn cancelled<T>() -> Result<T, String> {
    Err(CANCELLED.into())
}

/// The name a file is spoken of by; its whole path goes in the detail.
pub fn name_of(path: impl AsRef<Path>) -> String {
    let path = path.as_ref();
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

/// Turns a failed read of `path` into words, for `map_err`.
pub fn unread<P: AsRef<Path>>(path: P) -> impl FnOnce(std::io::Error) -> String {
    move |e| {
        let key = if e.kind() == ErrorKind::NotFound { "file.missing" } else { "file.unreadable" };
        because(say!(key, name = name_of(&path)), format_args!("{}: {e}", path.as_ref().display()))
    }
}

/// The same for a failed write.
pub fn unwritten<P: AsRef<Path>>(path: P) -> impl FnOnce(std::io::Error) -> String {
    move |e| {
        let key = if e.kind() == ErrorKind::StorageFull { "file.diskFull" } else { "file.unwritable" };
        because(say!(key, name = name_of(&path)), format_args!("{}: {e}", path.as_ref().display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The code of a source file up to its tests, without its comments.
    fn code(file: &Path) -> String {
        let text = std::fs::read_to_string(file).unwrap();
        let code = text.split("#[cfg(test)]\nmod ").next().unwrap();
        code.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
    }

    fn sources() -> Vec<(String, String)> {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut folders = vec![here.join("src"), here.join("../../src-tauri/src")];
        let mut out = Vec::new();
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("words.rs") {
                    out.push((path.display().to_string(), code(&path)));
                }
            }
        }
        out
    }

    #[test]
    fn everything_said_is_in_the_language_files() {
        let english: Words = serde_json::from_str(include_str!("../../../src/i18n/locales/en.json")).unwrap();
        let blanks = |s: &str| {
            let mut b: Vec<String> = s.split('{').skip(1).filter_map(|r| r.split_once('}')).map(|(n, _)| n.to_string()).collect();
            b.sort();
            b.dedup();
            b
        };
        for (file, code) in sources() {
            for said in code.split("say!(\"").skip(1) {
                let (key, rest) = said.split_once('"').unwrap();
                let wanted = blanks(SOURCE.get(key).unwrap_or_else(|| panic!("{file}: {key} has no text")));
                assert_eq!(wanted, blanks(&english[key]), "{key}");
                for blank in wanted {
                    assert!(rest.split(';').next().unwrap().contains(&format!("{blank} = ")), "{file}: {key} leaves {blank} open");
                }
            }
        }
    }

    #[test]
    fn no_message_is_written_into_the_code() {
        for (file, code) in sources() {
            let found = code.lines().find(|l| l.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c)));
            assert!(found.is_none(), "{file}: {}", found.unwrap());
        }
    }

    #[test]
    fn the_detail_stays_on_one_line_of_its_own() {
        assert_eq!(because("a", "x\n\n y "), "a\nx; y");
        assert_eq!(because(because("a", "x"), "y"), "a\nx; y");
        assert_eq!(because("a", ""), "a");
        assert_eq!((detail("a\nx"), detail("x")), ("x", "x"));
        let e = unread("/some/where/picture.png")(ErrorKind::NotFound.into());
        assert!(e.lines().next().unwrap().contains("picture.png") && !e.lines().next().unwrap().contains("/some"), "{e}");
    }
}
