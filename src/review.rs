use super::*;
pub struct Job {
    pub url: String,
    pub keep_both: bool,
    pub size: Option<u64>,
}
pub struct Plan {
    pub jobs: Vec<Job>,
    pub dir: std::path::PathBuf,
    pub ip: Option<network::Adapter>,
    pub report: String,
}
#[link(name = "kernel32")]
extern "system" {
    fn GetDiskFreeSpaceExW(path: *const u16, free: *mut u64, total: usize, unused: usize) -> i32;
}
pub fn size_label(n: u64) -> String {
    if n < 1024 {
        return format!("{n} B");
    }
    let mut value = n as f64;
    for unit in ["KiB", "MiB", "GiB", "TiB"] {
        value /= 1024.;
        if value < 1024. || unit == "TiB" {
            return format!("{value:.2} {unit}");
        }
    }
    unreachable!()
}
fn header(data: &str) -> Result<Option<u64>, &'static str> {
    let (headers, status) = data.rsplit_once('\n').ok_or("Invalid response")?;
    if status == "405" || status == "501" {
        return Ok(None);
    }
    if status != "200" {
        return Err("Source unavailable");
    }
    let mut length = None;
    for line in headers.lines() {
        if line.starts_with("HTTP/") {
            length = None
        }
        if let Some((key, val)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                let value = val.trim().parse::<u64>().map_err(|_| "Invalid file size")?;
                if length.is_some_and(|n| n != value) {
                    return Err("Conflicting sizes");
                }
                length = Some(value);
            }
        }
    }
    if length == Some(0) {
        return Err("Empty file");
    }
    Ok(length)
}
fn digest_header(value: &str) -> Option<[u8; 32]> {
    use base64::Engine;
    let body = value
        .split(',')
        .find_map(|s| s.trim().strip_prefix("sha-256=:")?.strip_suffix(':'))?;
    base64::engine::general_purpose::STANDARD
        .decode(body)
        .ok()?
        .try_into()
        .ok()
}
fn probe(
    url: &str,
    ip: Option<network::Adapter>,
) -> Result<(Option<u64>, Option<[u8; 32]>), &'static str> {
    let response = network::request(url, ip, true).map_err(|_| "Connection, DNS or TLS failed")?;
    let mut data = String::new();
    for value in response.headers().get_all("content-length") {
        data.push_str(&format!(
            "Content-Length: {}\r\n",
            value.to_str().map_err(|_| "Invalid size")?
        ));
    }
    let size = header(&format!("{data}\n{}", response.status().as_u16()))?;
    let hash = response
        .headers()
        .get("content-digest")
        .and_then(|v| v.to_str().ok())
        .and_then(digest_header);
    Ok((size, hash))
}
pub fn review(
    urls: Vec<String>,
    dir: std::path::PathBuf,
    ip: Option<network::Adapter>,
) -> Result<Plan, String> {
    if !safe_folder(&dir) {
        return Err("Invalid local folder".into());
    }
    let probe_path = dir.join(format!(".doen444-write-check-{}", std::process::id()));
    let file = fs::File::create_new(&probe_path).map_err(|_| "Cannot write to the destination")?;
    drop(file);
    fs::remove_file(probe_path).map_err(|_| "Cannot remove the destination check file")?;
    let mut free = 0u64;
    if unsafe { GetDiskFreeSpaceExW(wide(&dir.to_string_lossy()).as_ptr(), &mut free, 0, 0) } == 0 {
        return Err("Cannot check free space".into());
    }
    let mut jobs = Vec::new();
    let mut report = format!(
        "Destination   {}\r\nFree space   {}\r\n\r\n",
        dir.display(),
        size_label(free)
    );
    let mut total = 0u64;
    let mut unknown = 0;
    for url in &urls {
        let folder = dir.join(category(&name(url)));
        if folder.exists() && !safe_folder(&folder) {
            return Err(format!("Unsafe destination: {}", folder.display()));
        }
    }
    let pending = Mutex::new(urls.iter().enumerate());
    let mut results = vec![None; urls.len()];
    let output = Mutex::new(&mut results);
    std::thread::scope(|scope| {
        for _ in 0..urls.len().min(4) {
            scope.spawn(|| {
                while !CANCEL.load(Ordering::Acquire) {
                    let Some((index, url)) = pending.lock().unwrap().next() else {
                        break;
                    };
                    let result = probe(url, ip);
                    output.lock().unwrap()[index] = Some(result);
                }
            });
        }
    });
    for (url, result) in urls.into_iter().zip(results) {
        if CANCEL.load(Ordering::Acquire) {
            return Err("Review cancelled".into());
        }
        let n = name(&url);
        let source = url
            .split_once("://")
            .unwrap()
            .1
            .split(['/', '?', '#'])
            .next()
            .unwrap();
        let protocol = if url.starts_with("https://") {
            "HTTPS"
        } else {
            "HTTP • unencrypted"
        };
        match result.ok_or("Review cancelled")? {
            Ok((size, digest)) => {
                if let Some(path) = digest.and_then(index::match_hash) {
                    report.push_str(&format!(
                        "Skipped    Already downloaded   {n}\r\n{}\r\n",
                        path.display()
                    ));
                    continue;
                }
                let label = if let Some(n) = size {
                    total = total.saturating_add(n);
                    size_label(n)
                } else {
                    unknown += 1;
                    "Unknown size".into()
                };
                report.push_str(&format!(
                    "{label}    {protocol}    {source}\r\n{}\\{n}\r\n\r\n",
                    category(&n)
                ));
                jobs.push(Job {
                    url,
                    size,
                    keep_both: false,
                });
            }
            Err(error) => {
                report.push_str(&format!("Skipped    {source}    {error}\r\n{n}\r\n\r\n"))
            }
        }
    }
    if jobs.is_empty() {
        return Err(report);
    }
    if total > free {
        return Err(format!(
            "Not enough free space. Required {}\r\n{report}",
            size_label(total)
        ));
    }
    report.insert_str(
        0,
        &format!(
            "{} files    {} known    {unknown} unknown\r\n",
            jobs.len(),
            size_label(total)
        ),
    );
    Ok(Plan {
        jobs,
        dir,
        ip,
        report,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sizes() {
        assert_eq!(
            digest_header("sha-256=:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=:"),
            Some([0; 32])
        );
        assert!(digest_header("sha-256=:invalid:").is_none());
        assert_eq!(
            header(
                "HTTP/1.1 302\r\nContent-Length: 3\r\nHTTP/1.1 200\r\nContent-Length: 400\r\n\n200"
            ),
            Ok(Some(400))
        );
        assert_eq!(header("HTTP/1.1 200\r\n\n200"), Ok(None));
        assert!(header("HTTP/1.1 404\r\n\n404").is_err());
    }
}
