use super::*;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(Default)]
struct Index {
    names: HashMap<String, PathBuf>,
    parts: BTreeMap<String, Vec<u32>>,
}
static FILES: Mutex<Option<Index>> = Mutex::new(None);

pub fn count() -> usize {
    FILES.lock().unwrap().as_ref().map_or(0, |i| i.names.len())
}
pub fn clear() {
    *FILES.lock().unwrap() = None;
}

fn part(name: &str) -> Option<(String, u32)> {
    let lower = name.to_lowercase();
    let (base, num) = if let Some((base, tail)) = lower.rsplit_once(".part") {
        (base, tail.strip_suffix(".rar").unwrap_or(tail))
    } else {
        let (base, tail) = lower.rsplit_once('.')?;
        if tail.len() != 3 {
            return None;
        }
        (base, tail)
    };
    if base.is_empty() || num.is_empty() || !num.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some((base.into(), num.parse().ok()?))
}
fn scan(root: PathBuf) -> Result<(Index, usize), String> {
    if !safe_folder(&root) {
        return Err("Choose an existing local folder".into());
    }
    let mut stack = vec![root];
    let mut index = Index::default();
    let mut skipped = 0;
    while let Some(dir) = stack.pop() {
        if !safe_folder(&dir) {
            skipped += 1;
            continue;
        }
        let entries = match fs::read_dir(&dir) {
            Ok(v) => v,
            Err(_) => {
                skipped += 1;
                continue;
            }
        };
        for entry in entries {
            if CANCEL.load(Ordering::Acquire) {
                return Err("Scan cancelled".into());
            }
            let Ok(entry) = entry else {
                skipped += 1;
                continue;
            };
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                skipped += 1;
                continue;
            };
            if meta.file_attributes() & 0x400 != 0 {
                skipped += 1;
                continue;
            }
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if !meta.is_file()
                || name.ends_with(".part")
                || name.ends_with(".crdownload")
                || name.ends_with(".tmp")
            {
                skipped += 1;
                continue;
            }
            if let Some((base, number)) = part(&name) {
                index
                    .parts
                    .entry(dir.join(base).to_string_lossy().into_owned())
                    .or_default()
                    .push(number);
            }
            index.names.entry(name).or_insert(path);
        }
    }
    if CANCEL.load(Ordering::Acquire) {
        return Err("Scan cancelled".into());
    }
    Ok((index, skipped))
}
pub fn candidate(name: &str) -> Option<PathBuf> {
    let path = FILES
        .lock()
        .unwrap()
        .as_ref()?
        .names
        .get(&name.to_lowercase())?
        .clone();
    let meta = fs::symlink_metadata(&path).ok()?;
    (meta.is_file() && meta.file_attributes() & 0x400 == 0).then_some(path)
}
pub fn run(root: PathBuf) -> String {
    match scan(root) {
        Ok((mut index, skipped)) => {
            let mut text = format!(
                "{} files  •  {} part groups  •  {skipped} skipped",
                index.names.len(),
                index.parts.len()
            );
            for (key, numbers) in index.parts.iter_mut().take(30) {
                numbers.sort_unstable();
                text.push_str(&format!("\n{key}   {numbers:?}"));
            }
            *FILES.lock().unwrap() = Some(index);
            text
        }
        Err(reason) => reason,
    }
}
#[test]
fn part_names() {
    assert_eq!(part("Film.part02.rar"), Some(("film".into(), 2)));
    assert_eq!(part("film.7z.001"), Some(("film.7z".into(), 1)));
    assert_eq!(part("film.part"), None);
}
#[test]
fn scan_parts_and_match_names() {
    let root = std::env::current_dir()
        .unwrap()
        .join(format!("index-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let first = root.join("Film.part01.rar");
    let second = root.join("Film.part02.rar");
    fs::write(&first, b"first part").unwrap();
    fs::write(&second, b"second part").unwrap();
    let (index, skipped) = scan(root.clone()).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(index.parts.values().next().unwrap().len(), 2);
    assert_eq!(index.names.get("film.part01.rar"), Some(&first));
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_dir(root).unwrap();
}
