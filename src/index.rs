use super::*;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::BufReader;
use std::path::PathBuf;

type Hash = [u8; 32];
#[derive(Default)]
struct Index {
    files: HashMap<Hash, PathBuf>,
    names: HashMap<(String, u64), PathBuf>,
    parts: BTreeMap<String, Vec<u32>>,
}
static FILES: Mutex<Option<Index>> = Mutex::new(None);

pub fn count() -> usize {
    FILES.lock().unwrap().as_ref().map_or(0, |i| i.files.len())
}
pub fn clear() {
    *FILES.lock().unwrap() = None;
}

pub fn digest(path: &Path) -> std::io::Result<Hash> {
    let mut file = BufReader::with_capacity(128 * 1024, fs::File::open(path)?);
    let mut hash = Sha256::new();
    let mut buf = [0; 65536];
    loop {
        if CANCEL.load(Ordering::Acquire) {
            return Err(std::io::Error::other("Cancelled"));
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    Ok(hash.finalize().into())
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
            let Ok(meta) = fs::symlink_metadata(&path) else {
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
            let Ok(hash) = digest(&path) else {
                skipped += 1;
                continue;
            };
            if let Some((base, number)) = part(&name) {
                index
                    .parts
                    .entry(dir.join(base).to_string_lossy().into_owned())
                    .or_default()
                    .push(number);
            }
            index.names.insert((name, meta.len()), path.clone());
            index.files.entry(hash).or_insert(path);
        }
    }
    if CANCEL.load(Ordering::Acquire) {
        return Err("Scan cancelled".into());
    }
    Ok((index, skipped))
}
pub fn match_hash(hash: Hash) -> Option<PathBuf> {
    let path = FILES.lock().unwrap().as_ref()?.files.get(&hash)?.clone();
    if !safe_folder(path.parent()?)
        || fs::symlink_metadata(&path).ok()?.file_attributes() & 0x400 != 0
    {
        return None;
    }
    (digest(&path).ok()? == hash).then_some(path)
}
pub fn candidate(name: &str, size: Option<u64>) -> Option<PathBuf> {
    let path = FILES
        .lock()
        .unwrap()
        .as_ref()?
        .names
        .get(&(name.to_lowercase(), size?))?
        .clone();
    path.is_file().then_some(path)
}
pub fn run(root: PathBuf) -> String {
    let report = match scan(root) {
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
    };
    report
}
#[test]
fn part_names() {
    assert_eq!(part("Film.part02.rar"), Some(("film".into(), 2)));
    assert_eq!(part("film.7z.001"), Some(("film.7z".into(), 1)));
    assert_eq!(part("film.part"), None);
}
#[test]
fn scan_parts_and_match_content() {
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
    assert_eq!(index.files.get(&digest(&first).unwrap()), Some(&first));
    fs::remove_file(first).unwrap();
    fs::remove_file(second).unwrap();
    fs::remove_dir(root).unwrap();
}
