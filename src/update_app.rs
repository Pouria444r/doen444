use super::*;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
const ROOT: &str = "https://github.com/Pouria444r/doen444/releases";
const KEY: &[u8; 32] = include_bytes!("../update-public.bin");

fn version(text: &str) -> Option<[u32; 3]> {
    let mut items = text.split('.');
    let mut nums = [0; 3];
    for n in &mut nums {
        let v = items.next()?;
        if v.is_empty() || !v.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = v.parse().ok()?;
    }
    items.next().is_none().then_some(nums)
}
fn verify(data: &[u8]) -> Result<(&str, &str), String> {
    let (signature, body) = data
        .split_at_checked(64)
        .ok_or("Incomplete update manifest")?;
    let key = VerifyingKey::from_bytes(KEY).map_err(|_| "Invalid public key")?;
    let signature = Signature::from_slice(signature).map_err(|_| "Invalid signature")?;
    key.verify_strict(body, &signature)
        .map_err(|_| "Update signature rejected")?;
    let text = std::str::from_utf8(body).map_err(|_| "Invalid manifest")?;
    let (v, digest) = text.split_once('\n').ok_or("Invalid manifest")?;
    if version(v).is_none() || digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Invalid update metadata".into());
    }
    Ok((v, digest))
}
fn get(url: &str, adapter: Option<network::Adapter>, limit: u64) -> Result<Vec<u8>, String> {
    let response = network::request(url, adapter, false)?;
    if response.status() != 200 {
        return Err("Update unavailable".into());
    }
    let mut data = Vec::new();
    let mut reader = response.into_body().into_reader().take(limit + 1);
    let mut buf = [0; 32768];
    loop {
        if CANCEL.load(Ordering::Acquire) {
            return Err("Update cancelled".into());
        }
        let n = reader.read(&mut buf).map_err(|_| "Update interrupted")?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
    }
    if data.len() as u64 > limit {
        return Err("Update size limit exceeded".into());
    }
    Ok(data)
}
pub fn prepare(adapter: Option<network::Adapter>) -> Result<Option<PathBuf>, String> {
    let data = get(
        &format!("{ROOT}/latest/download/doen444-update.bin"),
        adapter,
        512,
    )?;
    let (v, expected) = verify(&data)?;
    if version(v) <= version(env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let installer = get(
        &format!("{ROOT}/download/v{v}/doen444-Setup.exe"),
        adapter,
        32 * 1024 * 1024,
    )?;
    if format!("{:x}", Sha256::digest(&installer)) != expected {
        return Err("Installer checksum mismatch".into());
    }
    let path = std::env::temp_dir().join(format!("doen444-update-{v}-{}.exe", std::process::id()));
    let mut file = fs::File::create_new(&path).map_err(|_| "Cannot create update file")?;
    if file
        .write_all(&installer)
        .and_then(|_| file.sync_all())
        .is_err()
    {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err("Cannot save update".into());
    }
    Ok(Some(path))
}
#[test]
fn rejects_bad_updates() {
    assert!(verify(&[0; 100]).is_err());
    assert!(version("1.2.3/../").is_none());
    assert!(version("1.10.0") > version("1.9.9"));
}
