//! News is public display text only. Never treat the document as markup or follow links.
use super::{backend, replace};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::PathBuf,
    time::SystemTime,
};

const LIMIT: u64 = 128 * 1024;
#[derive(Deserialize)]
pub struct News {
    pub title: String,
    pub paragraphs: Vec<String>,
    pub entries: Vec<Entry>,
}
#[derive(Deserialize)]
pub struct Entry {
    pub heading: String,
    pub changes: Vec<String>,
}

fn path() -> PathBuf {
    backend::data_dir().join("changelog.json")
}
fn bounded(reader: impl Read) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= LIMIT).then_some(bytes)
}
fn parse(bytes: &[u8]) -> Option<News> {
    let n: News = serde_json::from_slice(bytes).ok()?;
    (!n.title.trim().is_empty()
        && n.title.len() <= 256
        && n.paragraphs.len() <= 32
        && n.entries.len() <= 256
        && n.entries.iter().all(|e| e.changes.len() <= 64))
    .then_some(n)
}
pub fn cached() -> News {
    fs::File::open(path())
        .ok()
        .and_then(bounded)
        .and_then(|b| parse(&b))
        .unwrap_or_else(|| parse(include_bytes!("../news-default.json")).expect("bundled news"))
}

pub fn refresh() -> Option<News> {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .ok()?
        .as_millis();
    let root = super::CHANNEL.strip_suffix("manifest.json")?;
    let hash = backend::get_uncached(&format!("{root}changelog.sha256?check={now}")).ok()?;
    let mut expected = String::new();
    hash.into_reader()
        .take(68)
        .read_to_string(&mut expected)
        .ok()?;
    let expected = expected.trim();
    if expected.len() != 64 || !expected.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dst = path();
    if let Some(bytes) = fs::File::open(&dst)
        .ok()
        .and_then(bounded)
        .filter(|bytes| format!("{:x}", Sha256::digest(bytes)) == expected)
    {
        return parse(&bytes);
    }
    let response = backend::get_uncached(&format!("{root}changelog.json?sha={expected}")).ok()?;
    let bytes = bounded(response.into_reader())?;
    if format!("{:x}", Sha256::digest(&bytes)) != expected {
        return None;
    }
    let news = parse(&bytes)?;
    fs::create_dir_all(dst.parent()?).ok()?;
    let tmp = dst.with_extension(format!("{}.{}.tmp", std::process::id(), now));
    let mut file = fs::File::create_new(&tmp).ok()?;
    let written = file.write_all(&bytes).and_then(|_| file.sync_all());
    drop(file);
    if written.is_err() || replace(&tmp, &dst).is_err() {
        let _ = fs::remove_file(tmp);
    }
    Some(news)
}
