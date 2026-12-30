//! Lists the app keeps on disk: the calibrations and the log of making them. One entry that
//! cannot be read costs that entry and nothing else, and nothing is ever thrown away: an entry
//! this version does not understand is written back as it was, and a file broken as a whole is
//! put aside under another name once what could be read of it is saved again.

use disc_core::words::{internal, unwritten};
use serde::de::{DeserializeOwned, DeserializeSeed, SeqAccess, Visitor};
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};

pub struct List<T> {
    pub items: Vec<T>,
    /// Entries of a shape this version cannot use, kept for the one that can.
    foreign: Vec<Value>,
    /// Where the broken file this was read from went.
    pub aside: Option<PathBuf>,
}

impl<T: DeserializeOwned + serde::Serialize> List<T> {
    pub fn read(path: &Path) -> Result<Self, String> {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => b"[]".to_vec(),
            Err(e) => return Err(e.to_string()),
        };
        let mut values = Vec::new();
        let mut json = serde_json::Deserializer::from_slice(&bytes);
        let whole = Entries(&mut values).deserialize(&mut json).and_then(|()| json.end()).is_ok();
        let mut list = Self { items: Vec::new(), foreign: Vec::new(), aside: None };
        for v in values {
            match T::deserialize(&v) {
                Ok(item) => list.items.push(item),
                Err(_) => list.foreign.push(v),
            }
        }
        if !whole {
            let aside = free_name(path);
            std::fs::rename(path, &aside).map_err(unwritten(path))?;
            list.write(path)?;
            list.aside = Some(aside);
        }
        Ok(list)
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        let mut all = self.items.iter().map(serde_json::to_value).collect::<Result<Vec<_>, _>>().map_err(internal)?;
        all.extend(self.foreign.iter().cloned());
        write_atomic(path, &serde_json::to_vec_pretty(&all).map_err(internal)?)
    }
}

/// Temp file, on disk before it takes the old one's place: a crash or a power cut mid-write must
/// not cost hours of measuring.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    let mut f = std::fs::File::create(&tmp).map_err(unwritten(path))?;
    f.write_all(bytes).and_then(|()| f.sync_all()).map_err(unwritten(path))?;
    drop(f);
    std::fs::rename(&tmp, path).map_err(unwritten(path))
}

fn free_name(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    (1..).map(|n| path.with_file_name(format!("{stem}.damaged-{n}.json"))).find(|p| !p.exists()).expect("a name is free")
}

/// Takes the entries of an array one by one, so those before a break are kept.
struct Entries<'a>(&'a mut Vec<Value>);

impl<'de> DeserializeSeed<'de> for Entries<'_> {
    type Value = ();
    fn deserialize<D: serde::Deserializer<'de>>(self, d: D) -> Result<(), D::Error> {
        d.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for Entries<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a list")
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<(), A::Error> {
        while let Some(v) = seq.next_element()? {
            self.0.push(v);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Serialize, serde::Deserialize, PartialEq, Debug)]
    struct Item {
        id: u32,
    }

    fn file(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("discratcher-store-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("presets.json");
        std::fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn an_entry_that_cannot_be_used_stays_in_the_file() {
        let path = file("entry", r#"[{"id":1},{"id":"later version"},{"id":3}]"#);
        let mut list = List::<Item>::read(&path).unwrap();
        assert_eq!((list.items.len(), &list.aside), (2, &None));
        list.items.push(Item { id: 4 });
        list.write(&path).unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("later version"));
        assert_eq!(List::<Item>::read(&path).unwrap().items.len(), 3);
    }

    #[test]
    fn a_broken_file_gives_what_can_be_read_and_is_kept_aside() {
        let broken = r#"[{"id":1},{"id":2},{"id":"#;
        for (name, text, left) in [("cut", broken, 2), ("empty", "", 0), ("zeros", "\0\0\0\0", 0), ("tail", r#"[{"id":1}] x"#, 1)] {
            let path = file(name, text);
            let list = List::<Item>::read(&path).unwrap();
            assert_eq!(list.items.len(), left, "{name}");
            assert_eq!(std::fs::read_to_string(list.aside.unwrap()).unwrap(), text);
            // Saved again whole: the next read is an ordinary one.
            let again = List::<Item>::read(&path).unwrap();
            assert_eq!((again.items.len(), again.aside), (left, None), "{name}");
        }
    }

    #[test]
    fn no_file_yet_is_an_empty_list() {
        let path = file("none", "").with_file_name("other.json");
        assert!(List::<Item>::read(&path).unwrap().items.is_empty());
        assert!(!path.exists());
    }
}
