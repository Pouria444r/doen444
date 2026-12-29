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
    pub free: u64,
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
pub fn http_error(code: u16) -> String {
    let reason = match code {
        401 => "Sign-in required",
        403 => "Access denied or expired link",
        404 => "File not found",
        410 => "File removed",
        429 => "Too many requests",
        500..=599 => "Server error",
        _ => "Download unavailable",
    };
    format!("HTTP {code} · {reason}")
}
pub fn probe(url: &str, ip: Option<network::Adapter>) -> Result<Option<u64>, String> {
    let mut response = network::request(url, ip, true)?;
    if matches!(response.status().as_u16(), 400 | 403 | 405 | 501) {
        response = network::range_probe(url, ip)?;
    }
    let code = response.status().as_u16();
    if code == 206 {
        let range = response
            .headers()
            .get("content-range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("bytes 0-0/"))
            .ok_or("Invalid partial response")?;
        if range == "*" {
            return Ok(None);
        }
        let total = range.parse::<u64>().map_err(|_| "Invalid file size")?;
        if total == 0 {
            return Err("Empty file".into());
        }
        return Ok(Some(total));
    }
    if code != 200 {
        return Err(http_error(code));
    }
    let mut length = None;
    for value in response.headers().get_all("content-length") {
        let size = value
            .to_str()
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or("Invalid file size")?;
        if length.is_some_and(|n| n != size) {
            return Err("Conflicting sizes".into());
        }
        length = Some(size);
    }
    if length == Some(0) {
        return Err("Empty file".into());
    }
    Ok(length)
}
pub fn existing(dir: &Path, file: &str) -> bool {
    dir.join(file).is_file()
        || dir.join(category(file)).join(file).is_file()
        || index::candidate(file).is_some()
}
pub fn review(
    urls: Vec<String>,
    dir: std::path::PathBuf,
    ip: Option<network::Adapter>,
    checked: impl Fn(usize, Result<Option<u64>, String>) + Sync,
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
        "Destination   {}\r\nFree space   {}\r\n",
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
                    let file = name(url);
                    let result = if existing(&dir, &file) {
                        Ok(None)
                    } else {
                        probe(url, ip)
                    };
                    checked(index, result.clone());
                    output.lock().unwrap()[index] = Some(result);
                }
            });
        }
    });
    for (url, result) in urls.into_iter().zip(results) {
        if CANCEL.load(Ordering::Acquire) {
            return Err("Review cancelled".into());
        }
        match result.ok_or("Review cancelled")? {
            Ok(size) => {
                if let Some(n) = size {
                    total = total.saturating_add(n);
                } else {
                    unknown += 1;
                }
                jobs.push(Job {
                    url,
                    size,
                    keep_both: false,
                });
            }
            Err(_) => continue,
        }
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
        free,
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn head_rejected_uses_range_without_downloading() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (method, reply) in [
                ("HEAD", "405 Method Not Allowed\r\nContent-Length: 0"),
                (
                    "GET",
                    "206 Partial Content\r\nContent-Range: bytes 0-0/8000\r\nContent-Length: 1",
                ),
            ] {
                let (mut client, _) = listener.accept().unwrap();
                let mut buf = [0; 2048];
                let count = client.read(&mut buf).unwrap();
                let header = String::from_utf8_lossy(&buf[..count]);
                assert!(header.starts_with(method));
                if method == "GET" {
                    assert!(header.to_ascii_lowercase().contains("range: bytes=0-0"));
                }
                write!(client, "HTTP/1.1 {reply}\r\nConnection: close\r\n\r\n").unwrap();
            }
        });
        assert_eq!(probe(&format!("http://{addr}/a.zip"), None), Ok(Some(8000)));
        server.join().unwrap();
    }
}
