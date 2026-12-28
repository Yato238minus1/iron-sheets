use serde_json::{Map, Value};
use std::io::{self, Write};
use std::path::Path;

pub(crate) fn read_stored<T: serde::de::DeserializeOwned>(
    file: &Path,
    replace: bool,
) -> io::Result<Option<T>> {
    let bytes = match std::fs::read(file) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        r => r?,
    };
    match serde_json::from_slice(&bytes) {
        Ok(v) => Ok(Some(v)),
        Err(_) if replace => set_aside(file, &bytes).map(|()| None),
        Err(e) => Err(io::Error::new(io::ErrorKind::InvalidData, e)),
    }
}

fn set_aside(file: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut n = 1;
    loop {
        let mut name = file.as_os_str().to_os_string();
        name.push(".broken");
        if n > 1 {
            name.push(format!("-{n}"));
        }
        let made = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&name);
        match made {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                if std::fs::read(&name).is_ok_and(|b| b == bytes) {
                    return Ok(());
                }
                n += 1;
            }
            Err(e) => return Err(e),
            Ok(mut f) => {
                return f
                    .write_all(bytes)
                    .and_then(|()| f.sync_all())
                    .inspect_err(|_| {
                        let _ = std::fs::remove_file(&name);
                    });
            }
        }
    }
}

pub(crate) fn merge(base: &Value, mine: &Value, disk: &Value) -> Value {
    if mine == base || mine == disk {
        return disk.clone();
    }
    if disk == base {
        return mine.clone();
    }
    match (mine, disk) {
        (Value::Object(m), Value::Object(d)) => {
            let none = Map::new();
            let b = base.as_object().unwrap_or(&none);
            Value::Object(merge_maps(b, m, d))
        }
        (Value::Array(m), Value::Array(d)) if [m, d].iter().all(|v| strings(v)) => {
            let none = Vec::new();
            let b = base.as_array().unwrap_or(&none);
            let removed = |v: &Value| b.contains(v) && !d.contains(v);
            let added = |v: &&Value| !b.contains(v) && !m.contains(v);
            let mine = m.iter().filter(|v| !removed(v));
            Value::Array(mine.chain(d.iter().filter(added)).cloned().collect())
        }
        _ => mine.clone(),
    }
}

fn strings(v: &[Value]) -> bool {
    v.iter().all(Value::is_string)
}

pub(crate) fn merge_maps(
    base: &Map<String, Value>,
    mine: &Map<String, Value>,
    disk: &Map<String, Value>,
) -> Map<String, Value> {
    let mut out = disk.clone();
    for k in base.keys().chain(mine.keys()) {
        let (b, m, d) = (base.get(k), mine.get(k), disk.get(k));
        if m == b {
            continue;
        }
        match (m, d) {
            (None, _) => {
                out.remove(k);
            }
            (Some(m), None) => {
                out.insert(k.clone(), m.clone());
            }
            (Some(m), Some(d)) => {
                out.insert(k.clone(), merge(b.unwrap_or(&Value::Null), m, d));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_broken_file_is_set_aside_once() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("w.json");
        for _ in 0..3 {
            set_aside(&f, b"half").unwrap();
        }
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 1);
        set_aside(&f, b"other").unwrap();
        assert_eq!(std::fs::read_dir(t.path()).unwrap().count(), 2);
    }

    #[test]
    fn both_sides_keep_their_changes() {
        let base = json!({"a": 1, "b": 1, "gone": 1, "l": ["x", "y"], "o": {"p": 1}, "same": 0});
        let mine = json!({"a": 2, "b": 1, "l": ["z", "x", "y"], "o": {"p": 1, "q": 2}, "same": 0});
        let disk =
            json!({"a": 1, "b": 3, "gone": 1, "l": ["y", "w"], "o": {"p": 5}, "new": 7, "same": 0});
        assert_eq!(
            merge(&base, &mine, &disk),
            json!({"a": 2, "b": 3, "l": ["z", "y", "w"], "o": {"p": 5, "q": 2}, "new": 7, "same": 0})
        );
    }

    #[test]
    fn a_real_conflict_goes_to_the_writer_and_number_lists_are_never_mixed() {
        let v = |n: i32| json!({"rgb": [n, n, n], "s": n});
        assert_eq!(merge(&v(0), &v(1), &v(2)), v(1));
        assert_eq!(merge(&v(0), &v(0), &v(2)), v(2));
    }
}
