//! Checking an image against the directory it was packed from.

mod common;

use std::path::{Path, PathBuf};

use common::{Builder, DATA_AREA_START};
use easyfs::{Image, MismatchKind};

/// Build a one-directory image holding the given files as (name, contents).
fn image_with(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut b = Builder::new();

    let mut entries: Vec<(u32, &str)> = Vec::new();
    for (index, (name, _)) in files.iter().enumerate() {
        entries.push((index as u32 + 1, name));
    }
    let dir_bytes = entries.len() * 32;
    let dir_blocks = dir_bytes.div_ceil(512).max(1);
    b.write_inode(0, true, dir_bytes as u32, &[DATA_AREA_START], 0);
    b.mark_inode(0);
    b.dir_entries(DATA_AREA_START, &entries);
    for offset in 0..dir_blocks {
        b.mark_data_block(DATA_AREA_START + offset as u32);
    }

    for (index, (_, contents)) in files.iter().enumerate() {
        let inode = index as u32 + 1;
        let block = DATA_AREA_START + dir_blocks as u32 + index as u32;
        b.write_inode(inode, false, contents.len() as u32, &[block], 0);
        b.write_block(block, contents);
        b.mark_inode(inode);
        b.mark_data_block(block);
    }

    b.finish()
}

/// A scratch directory that removes itself, so a failing assertion does not
/// leave debris behind in the system temp directory.
struct Scratch(PathBuf);

impl Scratch {
    fn new(label: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("easyfs-verify-{}-{label}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Scratch(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }

    fn write(&self, relative: &str, contents: &[u8]) {
        let target = self.0.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(target, contents).unwrap();
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn kinds(mismatches: &[easyfs::Mismatch]) -> Vec<(&str, MismatchKind)> {
    mismatches
        .iter()
        .map(|m| (m.path.as_str(), m.kind))
        .collect()
}

#[test]
fn matching_directory_has_no_differences() {
    let image =
        Image::from_bytes(image_with(&[("one.txt", b"same"), ("two.txt", b"other")])).unwrap();
    let dir = Scratch::new("match");
    dir.write("one.txt", b"same");
    dir.write("two.txt", b"other");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert!(mismatches.is_empty(), "unexpected: {mismatches:?}");
}

#[test]
fn a_same_length_edit_is_caught_by_content() {
    let image = Image::from_bytes(image_with(&[("one.txt", b"aaaa")])).unwrap();
    let dir = Scratch::new("content");
    dir.write("one.txt", b"bbbb");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert_eq!(
        kinds(&mismatches),
        vec![("/one.txt", MismatchKind::ContentDiffers)]
    );
    assert_eq!(mismatches[0].image_size, Some(4));
    assert_eq!(mismatches[0].dir_size, Some(4));
}

#[test]
fn a_length_change_is_reported_as_a_size_difference() {
    let image = Image::from_bytes(image_with(&[("one.txt", b"short")])).unwrap();
    let dir = Scratch::new("size");
    dir.write("one.txt", b"much longer");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert_eq!(
        kinds(&mismatches),
        vec![("/one.txt", MismatchKind::SizeDiffers)]
    );
    assert_eq!(mismatches[0].image_size, Some(5));
    assert_eq!(mismatches[0].dir_size, Some(11));
}

#[test]
fn a_file_the_directory_lost_is_reported_as_extra_in_the_image() {
    let image = Image::from_bytes(image_with(&[("one.txt", b"x")])).unwrap();
    let dir = Scratch::new("extra");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert_eq!(
        kinds(&mismatches),
        vec![("/one.txt", MismatchKind::ExtraInImage)]
    );
    assert_eq!(mismatches[0].image_size, Some(1));
    assert_eq!(mismatches[0].dir_size, None);
}

#[test]
fn a_file_the_image_never_got_is_reported_as_missing() {
    let image = Image::from_bytes(image_with(&[])).unwrap();
    let dir = Scratch::new("missing");
    dir.write("one.txt", b"x");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert_eq!(
        kinds(&mismatches),
        vec![("/one.txt", MismatchKind::MissingInImage)]
    );
    assert_eq!(mismatches[0].image_size, None);
    assert_eq!(mismatches[0].dir_size, Some(1));
}

#[test]
fn a_file_in_place_of_a_directory_is_a_type_difference() {
    let image = Image::from_bytes(image_with(&[("sub", b"x")])).unwrap();
    let dir = Scratch::new("type");
    std::fs::create_dir_all(dir.path().join("sub")).unwrap();

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    assert_eq!(
        kinds(&mismatches),
        vec![("/sub", MismatchKind::TypeDiffers)]
    );
}

#[test]
fn every_path_is_reported_once_and_sorted() {
    let image = Image::from_bytes(image_with(&[("b.txt", b"1"), ("a.txt", b"1")])).unwrap();
    let dir = Scratch::new("sorted");
    dir.write("c.txt", b"1");

    let mismatches = easyfs::verify::verify(&image, dir.path()).unwrap();
    let paths: Vec<&str> = mismatches.iter().map(|m| m.path.as_str()).collect();
    assert_eq!(paths, vec!["/a.txt", "/b.txt", "/c.txt"]);
}
