# Changelog

Notable changes, newest first. This project follows
[Semantic Versioning](https://semver.org/spec/v2.0.0.html): the command line is
the public interface, so a flag being removed or changing meaning is a breaking
change.

## 0.6.0 — 2026-11-29

### Added

- `easyfs verify <img> <dir>`: compares an image against the directory it was
  packed from, by path and by content. Reports a file the directory lost, a file
  the image never got, a file replaced by a directory, a length change, and a
  same-length change of contents. Exits non-zero on any difference, and takes
  `--json`.
- `verify`, `Mismatch`, `MismatchKind` and `VerifyError` in the library API.

### Notes

- This closes the last question the tool could not answer: `ls`, `file` and
  `check` describe the image, `diff` compares two images, and `df` reports usage,
  but none of them can say whether the image holds the binaries you just built.
  A packer pointed at the wrong directory, or a program that was never rebuilt
  for the target, produces a boot failure that looks exactly like a kernel bug.
- `docs/TROUBLESHOOTING.md` now opens with it, because it can end the
  investigation before any of the other steps are worth running.
- Paths in `verify` output carry a leading slash, matching `diff`, so a consumer
  can move between the two without reshaping keys.

## 0.5.0 — 2026-11-23

### Added

- `easyfs df <img>`: how much of the image is in use — inodes, data blocks, and
  bytes, from the bitmaps. `--json` too. `stat` reports the geometry; this
  reports the usage, which is the question after packing a set of programs.
- `Image::inode_usage` and `Image::data_block_usage` in the library API.
- `CONTRIBUTING.md`.

### Notes

- Usage counts allocation, not reachability. An inode leaked by a packer counts
  as used; `check` is what distinguishes a leak from a file.

## 0.4.1 — 2026-11-23

### Fixed

- `check` printed the path twice in its text output — once as a prefix and once
  inside the message (`/hello.txt: /hello.txt (inode 1) is …`). The message
  already names the file, so the prefix is gone. `--json` is unchanged.

### Added

- `docs/ARTICLE.md`: the write-up of what the tool is for, in Chinese and English,
  ready to publish anywhere.

## 0.4.0 — 2026-11-23

### Added

- `docs/FORMAT.md`: a byte-level description of the on-disk format — region
  layout, superblock, inode record, bitmap bit order, block addressing, directory
  entries, maximum file size, and the constraints a writer must satisfy. It ends
  with a 40-line Python reader that parses an image without this crate.
- `--json` on `ls`, `stat`, `check`, `file` and `diff`.
- `ls --inode` shows inode numbers in the text listing.

### Changed

- `check` findings now carry the path as well as the inode, and the message names
  the file (`/hello.txt`) rather than only the inode number.

### Fixed

- CI extracts the Python reader from `docs/FORMAT.md` and diffs its output
  against `easyfs ls`, so the format description cannot drift from the
  implementation without failing the build.

## 0.3.0 — 2026-11-23

### Added

- `easyfs file <img> <path>`: ELF class, byte order and machine, or "not ELF".
- `easyfs diff <a> <b>`: what changed between two images, by path and content.
- `easyfs check --payload`: validates the identification fields of every file
  that starts with the ELF magic. A malformed header is an error; a valid ELF for
  another machine is a warning.

## 0.2.0 — 2026-11-23

### Added

- `easyfs check <img>`: walks the tree from the root and compares it against the
  bitmaps. Reports inconsistent geometry, unallocated inodes and blocks that are
  still referenced, blocks claimed twice, pointers outside the data area, size
  and block-count mismatches, out-of-range directory entries, and leaked inodes
  and blocks. Exits non-zero on an error.
- Prebuilt binaries for Linux (x86_64, aarch64), macOS (x86_64, aarch64) and
  Windows (x86_64), with a sha256 beside each archive.
- `README.zh-CN.md`.

## 0.1.0 — 2026-11-23

First release.

### Added

- `ls`, `cat`, `tree`, `extract`, `stat`.
- The `Image` library API: open an image, resolve a path, read a file, list a
  directory.
