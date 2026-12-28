use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
type Check = Result<(), &'static str>;
const INVALID: &str = "Unreadable or malformed archive";
fn executable(ext: &str) -> bool {
    matches!(
        ext,
        "exe"
            | "dll"
            | "scr"
            | "msi"
            | "com"
            | "bat"
            | "cmd"
            | "ps1"
            | "vbs"
            | "js"
            | "hta"
            | "lnk"
            | "reg"
            | "jar"
            | "pif"
            | "cpl"
            | "wsf"
            | "mjs"
            | "psm1"
            | "url"
            | "chm"
            | "iso"
            | "vhd"
            | "vhdx"
    )
}
fn risky_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    executable(ext) || lower.contains('\u{202e}') || lower.contains('\u{202d}')
}
fn zip(file: &mut File, size: u64) -> Check {
    let n = size.min(65557) as usize;
    let mut tail = vec![0; n];
    file.seek(SeekFrom::End(-(n as i64))).map_err(|_| INVALID)?;
    file.read_exact(&mut tail).map_err(|_| INVALID)?;
    let end = tail
        .windows(4)
        .rposition(|b| b == b"PK\x05\x06")
        .ok_or(INVALID)?;
    let record = tail.get(end..end + 22).ok_or(INVALID)?;
    let count = u16::from_le_bytes([record[10], record[11]]);
    let offset = u32::from_le_bytes(record[16..20].try_into().unwrap()) as u64;
    if count == 65535 || offset == u32::MAX as u64 || record[4..8] != [0; 4] {
        return Err("ZIP directory cannot be verified");
    }
    file.seek(SeekFrom::Start(offset)).map_err(|_| INVALID)?;
    let mut expanded = 0u64;
    for _ in 0..count {
        let mut entry = [0; 46];
        file.read_exact(&mut entry).map_err(|_| INVALID)?;
        if &entry[..4] != b"PK\x01\x02" {
            return Err(INVALID);
        }
        if entry[8] & 1 != 0 {
            return Err("Encrypted ZIP entry");
        }
        let len = u16::from_le_bytes([entry[28], entry[29]]) as usize;
        let extra = u16::from_le_bytes([entry[30], entry[31]]) as i64;
        let comment = u16::from_le_bytes([entry[32], entry[33]]) as i64;
        let mut buf = vec![0; len];
        file.read_exact(&mut buf).map_err(|_| INVALID)?;
        let name = String::from_utf8_lossy(&buf).replace('\\', "/");
        if name.starts_with('/')
            || name.contains(':')
            || name.split('/').any(|p| p.trim_end_matches(' ') == "..")
            || entry[41] & 0xf0 == 0xa0
        {
            return Err("Unsafe ZIP path or link");
        }
        if risky_name(name.trim_end_matches([' ', '.']))
            || name.to_ascii_lowercase().ends_with("vbaproject.bin")
        {
            return Err("Executable or macro inside ZIP");
        }
        expanded += u32::from_le_bytes(entry[24..28].try_into().unwrap()) as u64;
        if expanded > 100 * 1024 * 1024 && expanded > size.saturating_mul(200) {
            return Err("Unusually high ZIP expansion");
        }
        file.seek(SeekFrom::Current(extra + comment))
            .map_err(|_| INVALID)?;
    }
    Ok(())
}
pub fn inspect(path: &Path, name: &str) -> Check {
    let mut file = File::open(path).map_err(|_| "Cannot inspect file")?;
    let size = file.metadata().map_err(|_| "Cannot inspect file")?.len();
    if size == 0 {
        return Err("Empty file");
    }
    let mut buf = vec![0; size.min(65536) as usize];
    file.read_exact(&mut buf)
        .map_err(|_| "Cannot inspect file")?;
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if risky_name(name) {
        return Err("Executable, script or shortcut");
    }
    if buf.starts_with(b"MZ") || buf.starts_with(b"\x7fELF") || buf.starts_with(b"#!") {
        return Err("Executable content");
    }
    let is_zip = buf.starts_with(b"PK\x03\x04") || buf.starts_with(b"PK\x05\x06");
    let valid = match ext.as_str() {
        "pdf" => buf.starts_with(b"%PDF-"),
        "png" => buf.starts_with(b"\x89PNG\r\n\x1a\n"),
        "jpg" | "jpeg" => buf.starts_with(b"\xff\xd8\xff"),
        "gif" => buf.starts_with(b"GIF87a") || buf.starts_with(b"GIF89a"),
        "zip" | "xlsx" | "docx" | "pptx" => is_zip,
        "rar" => buf.starts_with(b"Rar!\x1a\x07"),
        "7z" => buf.starts_with(b"7z\xbc\xaf\x27\x1c"),
        "gz" => buf.starts_with(b"\x1f\x8b"),
        _ => true,
    };
    if !valid {
        return Err("File type does not match extension");
    }
    if is_zip {
        return zip(&mut file, size);
    }
    let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
    if text.trim_start().starts_with("<!doctype html")
        || text.contains("<script")
        || text.contains("powershell -enc")
        || (ext == "pdf" && (text.contains("/javascript") || text.contains("/launch")))
    {
        return Err("Active content or HTML response");
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signatures() {
        let path = std::env::current_dir().unwrap().join("inspect-test.part");
        for (data, name, ok) in [
            (b"MZhidden".as_slice(), "pic.jpg", false),
            (b"%PDF-1.7", "doc.pdf", true),
            (b"test", "report.pdf", false),
            (b"test", "report.pdf.exe", false),
            (b"PK\x03\x04", "file.zip", false),
            (b"hello", "file.txt", true),
        ] {
            std::fs::write(&path, data).unwrap();
            assert_eq!(inspect(&path, name).is_ok(), ok);
        }
        std::fs::remove_file(path).unwrap();
    }
}
