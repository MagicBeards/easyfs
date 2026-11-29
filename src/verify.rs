//! Checking an image against the directory it was packed from.
//!
//! `easy-fs-fuse` copies a source directory into an image, and a mistake in that
//! copy is invisible: the kernel boots, then fails to load a program, and the
//! failure looks exactly like a kernel bug. The usual causes are a stale binary
//! in the source directory, a program that was never rebuilt for the target, or a
//! packer pointed at the wrong directory.
//!
//! Comparing the image against the directory it was meant to hold answers that
//! directly. Every file is compared by content, not only by size, because a
//! rebuild that changes nothing about the length is the common case.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use crate::format::InodeType;
use crate::image::Image;

/// How one path differs between the image and the directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MismatchKind {
    /// The directory has it, the image does not.
    MissingInImage,
    /// The image has it, the directory does not.
    ExtraInImage,
    /// One side is a file, the other a directory.
    TypeDiffers,
    /// Both are files, with different lengths.
    SizeDiffers,
    /// Both are files, the same length, different bytes.
    ContentDiffers,
}

impl MismatchKind {
    /// A short stable identifier, for `--json` and for matching in scripts.
    pub fn code(self) -> &'static str {
        match self {
            MismatchKind::MissingInImage => "missing-in-image",
            MismatchKind::ExtraInImage => "extra-in-image",
            MismatchKind::TypeDiffers => "type-differs",
            MismatchKind::SizeDiffers => "size-differs",
            MismatchKind::ContentDiffers => "content-differs",
        }
    }

    /// One sentence describing what the difference means.
    pub fn describe(self) -> &'static str {
        match self {
            MismatchKind::MissingInImage => "present in the directory but not in the image",
            MismatchKind::ExtraInImage => "present in the image but not in the directory",
            MismatchKind::TypeDiffers => "a file on one side and a directory on the other",
            MismatchKind::SizeDiffers => "different lengths",
            MismatchKind::ContentDiffers => "same length, different contents",
        }
    }
}

/// One path that does not match.
#[derive(Debug, Clone)]
pub struct Mismatch {
    /// Path relative to the root, slash-separated, without a leading slash.
    pub path: String,
    /// What kind of difference it is.
    pub kind: MismatchKind,
    /// Length on the image side, when it is a file.
    pub image_size: Option<u32>,
    /// Length on the directory side, when it is a file.
    pub dir_size: Option<u64>,
}

/// Why a verification could not be completed.
#[derive(Debug)]
pub enum VerifyError {
    /// The image could not be read.
    Image(crate::format::Error),
    /// The directory could not be read.
    Io {
        /// The path that failed.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
}

impl fmt::Display for VerifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            VerifyError::Image(error) => write!(f, "{error}"),
            VerifyError::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for VerifyError {}

impl From<crate::format::Error> for VerifyError {
    fn from(error: crate::format::Error) -> Self {
        VerifyError::Image(error)
    }
}

/// What a path is, on either side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    File,
    Dir,
}

/// Paths are reported with a leading slash, the same shape `diff` uses, so a
/// consumer can switch between the two commands without reshaping keys. The
/// internal maps stay unprefixed because joining an absolute path would discard
/// the directory being compared against.
fn display_path(path: &str) -> String {
    format!("/{path}")
}

/// Compare an image against the directory it was packed from.
///
/// Returns every path that does not match, sorted by path. An empty result means
/// the image holds exactly the files the directory holds, with the same contents.
pub fn verify(image: &Image, dir: &Path) -> Result<Vec<Mismatch>, VerifyError> {
    let image_side = image_entries(image)?;
    let dir_side = dir_entries(dir)?;

    let mut mismatches = Vec::new();
    for (path, (kind, size)) in &image_side {
        match dir_side.get(path) {
            None => mismatches.push(Mismatch {
                path: display_path(path),
                kind: MismatchKind::ExtraInImage,
                image_size: (*kind == Kind::File).then_some(*size as u32),
                dir_size: None,
            }),
            Some((dir_kind, dir_size)) => {
                if kind != dir_kind {
                    mismatches.push(Mismatch {
                        path: display_path(path),
                        kind: MismatchKind::TypeDiffers,
                        image_size: (*kind == Kind::File).then_some(*size as u32),
                        dir_size: (*dir_kind == Kind::File).then_some(*dir_size),
                    });
                } else if *kind == Kind::File && size != dir_size {
                    mismatches.push(Mismatch {
                        path: display_path(path),
                        kind: MismatchKind::SizeDiffers,
                        image_size: Some(*size as u32),
                        dir_size: Some(*dir_size),
                    });
                }
            }
        }
    }

    for (path, (kind, size)) in &dir_side {
        if !image_side.contains_key(path) {
            mismatches.push(Mismatch {
                path: display_path(path),
                kind: MismatchKind::MissingInImage,
                image_size: None,
                dir_size: (*kind == Kind::File).then_some(*size),
            });
        }
    }

    // Same-length files are compared byte for byte. Doing this in a second pass
    // keeps the map comparison above readable and costs one extra read of the
    // image, which is in memory already.
    for (path, (kind, _)) in &image_side {
        if *kind != Kind::File {
            continue;
        }
        let Some((Kind::File, _)) = dir_side.get(path) else {
            continue;
        };
        if mismatches
            .iter()
            .any(|m| m.path == display_path(path) && m.kind == MismatchKind::SizeDiffers)
        {
            continue;
        }
        let image_bytes = image_bytes_at(image, path)?;
        let dir_bytes = std::fs::read(dir.join(path)).map_err(|source| VerifyError::Io {
            path: dir.join(path),
            source,
        })?;
        if image_bytes != dir_bytes {
            mismatches.push(Mismatch {
                path: display_path(path),
                kind: MismatchKind::ContentDiffers,
                image_size: Some(image_bytes.len() as u32),
                dir_size: Some(dir_bytes.len() as u64),
            });
        }
    }

    mismatches.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(mismatches)
}

fn image_entries(image: &Image) -> Result<BTreeMap<String, (Kind, u64)>, VerifyError> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(0u32, String::new())];
    while let Some((inode, prefix)) = stack.pop() {
        for entry in image.read_dir(inode)? {
            let path = if prefix.is_empty() {
                entry.name.clone()
            } else {
                format!("{prefix}/{}", entry.name)
            };
            match entry.kind {
                InodeType::Dir => {
                    out.insert(path.clone(), (Kind::Dir, 0));
                    stack.push((entry.inode, path));
                }
                InodeType::File => {
                    out.insert(path, (Kind::File, entry.size as u64));
                }
            }
        }
    }
    Ok(out)
}

fn dir_entries(dir: &Path) -> Result<BTreeMap<String, (Kind, u64)>, VerifyError> {
    let mut out = BTreeMap::new();
    let mut stack = vec![(dir.to_path_buf(), String::new())];
    while let Some((current, prefix)) = stack.pop() {
        let read = std::fs::read_dir(&current).map_err(|source| VerifyError::Io {
            path: current.clone(),
            source,
        })?;
        for entry in read {
            let entry = entry.map_err(|source| VerifyError::Io {
                path: current.clone(),
                source,
            })?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let file_type = entry.file_type().map_err(|source| VerifyError::Io {
                path: entry.path(),
                source,
            })?;
            if file_type.is_dir() {
                out.insert(path.clone(), (Kind::Dir, 0));
                stack.push((entry.path(), path));
            } else if file_type.is_file() {
                let size = entry
                    .metadata()
                    .map_err(|source| VerifyError::Io {
                        path: entry.path(),
                        source,
                    })?
                    .len();
                out.insert(path, (Kind::File, size));
            }
            // Symlinks and special files are not representable in this format,
            // so they are not counted as missing from the image.
        }
    }
    Ok(out)
}

fn image_bytes_at(image: &Image, path: &str) -> Result<Vec<u8>, VerifyError> {
    let inode = image.resolve(path)?;
    Ok(image.read_file(inode)?)
}
