//! Dedicated disk-writer thread.
//!
//! Network tasks never block on disk: they send `(offset, bytes)` into a
//! bounded channel (that bound *is* the backpressure / memory cap) and this
//! thread performs positioned writes. The writer is the only component that
//! records which ranges are on disk, so a checkpoint can never claim bytes
//! that were not written. `Sync` requests fsync the data first, then return
//! the written set: checkpoint ⇒ data durable.

use bytes::Bytes;
use std::{fs::File, future::Future, io, thread};
use tokio::sync::{mpsc, oneshot};
use velocity_core::{ByteRange, RangeSet};

pub enum Msg {
    Data { offset: u64, data: Bytes },
    Sync(oneshot::Sender<io::Result<RangeSet>>),
    Finish(oneshot::Sender<io::Result<RangeSet>>),
}

pub struct WriterHandle {
    pub tx: mpsc::Sender<Msg>,
    join: Option<thread::JoinHandle<()>>,
}

impl WriterHandle {
    pub fn spawn(file: File, already: RangeSet, capacity: usize) -> Self {
        let (tx, mut rx) = mpsc::channel::<Msg>(capacity.max(2));
        let join = thread::Builder::new()
            .name("velocity-writer".into())
            .spawn(move || {
                let mut written = already;
                let mut failed: Option<io::Error> = None;
                while let Some(m) = rx.blocking_recv() {
                    match m {
                        Msg::Data { offset, data } => {
                            if failed.is_none() {
                                match write_all_at(&file, &data, offset) {
                                    Ok(()) => written
                                        .insert(ByteRange::new(offset, offset + data.len() as u64)),
                                    Err(e) => failed = Some(e),
                                }
                            }
                        }
                        Msg::Sync(reply) | Msg::Finish(reply) if failed.is_some() => {
                            let e = failed.as_ref().unwrap();
                            let _ = reply.send(Err(io::Error::new(e.kind(), e.to_string())));
                        }
                        Msg::Sync(reply) => {
                            let _ = reply.send(file.sync_data().map(|_| written.clone()));
                        }
                        Msg::Finish(reply) => {
                            let _ = reply.send(file.sync_all().map(|_| written.clone()));
                            break;
                        }
                    }
                }
            })
            .expect("spawn writer thread");
        Self {
            tx,
            join: Some(join),
        }
    }

    /// Does not borrow the handle, so that it can run beside the download.
    pub fn sync(&self) -> impl Future<Output = io::Result<RangeSet>> + Send + 'static {
        let writer = self.tx.clone();
        async move {
            let (tx, rx) = oneshot::channel();
            writer
                .send(Msg::Sync(tx))
                .await
                .map_err(|_| io::Error::other("writer gone"))?;
            rx.await.map_err(|_| io::Error::other("writer gone"))?
        }
    }

    pub async fn finish(mut self) -> io::Result<RangeSet> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Msg::Finish(tx))
            .await
            .map_err(|_| io::Error::other("writer gone"))?;
        let r = rx.await.map_err(|_| io::Error::other("writer gone"))?;
        if let Some(j) = self.join.take() {
            let _ = tokio::task::spawn_blocking(move || j.join()).await;
        }
        r
    }
}

#[cfg(unix)]
pub fn write_all_at(file: &File, buf: &[u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.write_all_at(buf, offset)
}

#[cfg(windows)]
pub fn write_all_at(file: &File, mut buf: &[u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match file.seek_write(buf, offset) {
            Ok(0) => {
                return Err(io::Error::new(
                    io::ErrorKind::WriteZero,
                    "failed to write whole buffer",
                ))
            }
            Ok(n) => {
                buf = &buf[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(unix)]
pub fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    file.read_exact_at(buf, offset)
}

#[cfg(windows)]
pub fn read_exact_at(file: &File, mut buf: &mut [u8], mut offset: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match file.seek_read(buf, offset) {
            Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "short read")),
            Ok(n) => {
                buf = &mut buf[n..];
                offset += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
