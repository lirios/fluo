// SPDX-FileCopyrightText: 2026 Pier Luigi Fiorini
// SPDX-License-Identifier: GPL-3.0-or-later

//! Icons and sounds that applications pass to the portal, written where the
//! notification server and the shell can read them.

use std::{
    fs::{self, File},
    io,
    os::{
        fd::OwnedFd,
        unix::fs::{DirBuilderExt, FileExt},
    },
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

use fluo_xdg::base_dirs;

/// The largest icon or sound taken from an application
const MAX_FILE_SIZE: u64 = 16 << 20;

/// A directory of the backend's in the runtime directory. There is one, as
/// making it empties it.
pub(crate) struct Files {
    dir: Option<PathBuf>,
    next: AtomicU64,
}

impl Files {
    pub(crate) fn new() -> Self {
        let dir = base_dirs::runtime_dir().map(|dir| dir.join("xdg-desktop-portal-fluo"));
        if let Some(dir) = &dir {
            // Left over from an earlier run
            let _ = fs::remove_dir_all(dir);
            if let Err(error) = fs::DirBuilder::new().mode(0o700).create(dir) {
                eprintln!("Cannot keep the files of applications: {error}");
                return Self {
                    dir: None,
                    next: AtomicU64::new(0),
                };
            }
        }
        Self {
            dir,
            next: AtomicU64::new(0),
        }
    }

    /// Copies what `fd` holds to a file of its own
    pub(crate) fn store(&self, fd: OwnedFd) -> io::Result<PathBuf> {
        self.write(&read_all(&File::from(fd))?)
    }

    /// Writes `bytes` to a file of its own, named after what they look like
    pub(crate) fn write(&self, bytes: &[u8]) -> io::Result<PathBuf> {
        let dir = self
            .dir
            .as_ref()
            .ok_or_else(|| io::Error::other("XDG_RUNTIME_DIR is not set"))?;
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(too_large());
        }
        let number = self.next.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{number}.{}", extension(bytes)));
        fs::write(&path, bytes)?;
        Ok(path)
    }
}

fn too_large() -> io::Error {
    io::Error::other("the file is too large")
}

// From the start, wherever the shared offset is
fn read_all(file: &File) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let read = file.read_at(&mut buffer, bytes.len() as u64)?;
        if read == 0 {
            return Ok(bytes);
        }
        bytes.extend_from_slice(&buffer[..read]);
        if bytes.len() as u64 > MAX_FILE_SIZE {
            return Err(too_large());
        }
    }
}

fn extension(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"\xFF\xD8\xFF") {
        "jpg"
    } else if bytes.starts_with(b"OggS") {
        "ogg"
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE") {
        "wav"
    } else if String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).contains("<svg") {
        "svg"
    } else {
        "bin"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_file_types() {
        assert_eq!(extension(b"\x89PNG\r\n"), "png");
        assert_eq!(extension(b"\xFF\xD8\xFF\xE0"), "jpg");
        assert_eq!(extension(b"<?xml?><svg xmlns=\"\"/>"), "svg");
        assert_eq!(extension(b"OggS\0"), "ogg");
        assert_eq!(extension(b"RIFF\0\0\0\0WAVEfmt "), "wav");
        assert_eq!(extension(b"?"), "bin");
    }
}
