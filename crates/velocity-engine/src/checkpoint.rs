//! Checkpoint files and target-path resolution.

use std::{
    io,
    path::{Path, PathBuf},
};
use velocity_core::{Checkpoint, RangeSet, RemoteInfo};

pub const PART_SUFFIX: &str = ".velocity.part";
pub const CKPT_SUFFIX: &str = ".velocity.json";

#[derive(Debug, Clone)]
pub struct Paths {
    pub final_path: PathBuf,
    pub part: PathBuf,
    pub checkpoint: PathBuf,
}

impl Paths {
    pub fn for_final(final_path: PathBuf) -> Self {
        let s = final_path.as_os_str().to_owned();
        let mut part = s.clone();
        part.push(PART_SUFFIX);
        let mut ck = s;
        ck.push(CKPT_SUFFIX);
        Self {
            final_path,
            part: part.into(),
            checkpoint: ck.into(),
        }
    }
}

/// `name.ext` → `name (2).ext` until nothing (final or partial) exists.
pub fn unique_final(dir: &Path, name: &str) -> PathBuf {
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let taken = |p: &Path| p.exists() || Paths::for_final(p.to_path_buf()).part.exists();
    let first = dir.join(name);
    if !taken(&first) {
        return first;
    }
    for n in 2..10_000 {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if !taken(&p) {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", uuid::Uuid::new_v4()))
}

pub fn load(path: &Path) -> Option<Checkpoint> {
    let data = std::fs::read(path).ok()?;
    serde_json::from_slice(&data).ok()
}

/// Atomically replace the checkpoint file (write temp, then rename).
pub fn save(path: &Path, cp: &Checkpoint) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, serde_json::to_vec(cp).map_err(io::Error::other)?)?;
    std::fs::rename(&tmp, path)
}

/// Decide what can be trusted from a checkpoint. Never trusts the checkpoint
/// blindly: the source must be unchanged and the partial file must be large
/// enough to actually contain the ranges it claims.
#[derive(Debug, PartialEq)]
pub enum Reconciled {
    Resume(RangeSet),
    Restart(&'static str),
}

pub fn reconcile(cp: Option<&Checkpoint>, part_len: Option<u64>, now: &RemoteInfo) -> Reconciled {
    let Some(cp) = cp else {
        return Reconciled::Restart("no checkpoint");
    };
    let Some(part_len) = part_len else {
        return Reconciled::Restart("partial file missing");
    };
    if !now.accepts_ranges {
        return Reconciled::Restart("server does not support ranges");
    }
    if !cp.remote.same_content_as(now) {
        return Reconciled::Restart("remote content changed");
    }
    if cp.remote.etag.is_none() && cp.remote.last_modified.is_none() {
        return Reconciled::Restart(
            "no validator (ETag/Last-Modified) to prove content is unchanged",
        );
    }
    let mut done = cp.completed.clone();
    done.truncate(part_len.min(now.total_bytes.unwrap_or(u64::MAX)));
    Reconciled::Resume(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use velocity_core::ByteRange;

    fn remote(etag: &str) -> RemoteInfo {
        RemoteInfo {
            final_url: "u".into(),
            total_bytes: Some(1000),
            accepts_ranges: true,
            etag: Some(etag.into()),
            last_modified: None,
            content_type: None,
            suggested_filename: None,
        }
    }

    #[test]
    fn reconcile_rules() {
        let cp = Checkpoint {
            version: 1,
            url: "u".into(),
            remote: remote("\"a\""),
            completed: RangeSet::from_ranges([ByteRange::new(0, 600), ByteRange::new(800, 1000)]),
            updated_at_ms: 0,
        };
        assert_eq!(
            reconcile(Some(&cp), None, &remote("\"a\"")),
            Reconciled::Restart("partial file missing")
        );
        assert_eq!(
            reconcile(Some(&cp), Some(1000), &remote("\"b\"")),
            Reconciled::Restart("remote content changed")
        );
        // file shorter than claims: trust only what is physically there
        match reconcile(Some(&cp), Some(500), &remote("\"a\"")) {
            Reconciled::Resume(s) => assert_eq!(s.ranges(), &[ByteRange::new(0, 500)]),
            r => panic!("{r:?}"),
        }
        match reconcile(Some(&cp), Some(1000), &remote("\"a\"")) {
            Reconciled::Resume(s) => assert_eq!(s.covered(), 800),
            r => panic!("{r:?}"),
        }
    }

    #[test]
    fn unique_names() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(unique_final(d.path(), "a.zip"), d.path().join("a.zip"));
        std::fs::write(d.path().join("a.zip"), b"x").unwrap();
        assert_eq!(unique_final(d.path(), "a.zip"), d.path().join("a (2).zip"));
        std::fs::write(d.path().join("a (2).zip.velocity.part"), b"x").unwrap();
        assert_eq!(unique_final(d.path(), "a.zip"), d.path().join("a (3).zip"));
    }
}
