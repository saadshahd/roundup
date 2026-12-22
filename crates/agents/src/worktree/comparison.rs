//! Worktree comparison reads against the branch merge base, without changing files.

use std::io::Read;
use std::path::Path;

use contracts::agent::{ChangedFile, ChangedFiles, ChangedStatus, CompareTarget, LineCounts};
use rpc::{RpcError, code};

use super::{Git, Worktree, WorktreeError, failed, invalid};

impl Git {
    /// U7672a: the files the Worktree differs in from the remote's main at its merge base with
    /// HEAD, outside `.roundup/`, sorted by path: the working tree for `Tree`, HEAD's commit for
    /// `Branch`. Runs no command that writes.
    pub fn changed_files(
        &self,
        worktree: &Worktree,
        to: CompareTarget,
    ) -> Result<ChangedFiles, RpcError> {
        if !worktree.path.is_dir() {
            return Err(WorktreeError::Missing(worktree.path.display().to_string()).into());
        }
        let base = self.comparison_base(&worktree.path)?;
        let end = (to == CompareTarget::Branch).then_some("HEAD");
        Ok(ChangedFiles {
            files: self.files_against(&worktree.path, &base, end)?,
        })
    }

    /// `listed_against`, each file marked `landed` (LR8672) when the remote's main holds its change.
    pub(super) fn files_against(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
    ) -> Result<Vec<ChangedFile>, RpcError> {
        let mut files = self.listed_against(dir, base, end)?;
        if let Ok((reference, _)) = self.base_inputs(dir)
            && reference.starts_with("origin/")
        {
            self.mark_landed(dir, base, end, &reference, &mut files);
        }
        Ok(files)
    }

    /// The files `dir`'s working tree (or its `end` commit) differs in from `base`, outside
    /// `.roundup/`, sorted by path, none marked `landed`: the read for a caller that ignores the
    /// mark, which costs git children per file. A commit end lists no untracked file.
    pub(super) fn listed_against(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
    ) -> Result<Vec<ChangedFile>, RpcError> {
        let ends: Vec<&str> = std::iter::once(base).chain(end).collect();
        // One run reads names, counts and hunks: git writes the raw records, then the numstat
        // records (both NUL-delimited, one of each per changed file), then the -U0 patch.
        let out = self
            .run_raw(
                dir,
                &[
                    &[
                        "--no-optional-locks",
                        "diff",
                        "--no-color",
                        "--no-ext-diff",
                        "-M",
                        "--raw",
                        "--numstat",
                        "-z",
                        "-U0",
                        "-p",
                    ][..],
                    &ends[..],
                ]
                .concat(),
            )
            .map_err(failed)?;
        let mut rest = out.as_str();
        let mut files = Vec::new();
        while rest.starts_with(':') {
            let meta = next_field(&mut rest).unwrap_or_default();
            let letter = meta.split_whitespace().last().unwrap_or_default();
            let mut fields = std::iter::from_fn(|| next_field(&mut rest));
            files.extend(changed_entry(letter, &mut fields));
        }
        for file in &mut files {
            // `added\tremoved\tpath`, or an empty path and the two names for a rename.
            let row = next_field(&mut rest).unwrap_or_default();
            if row.ends_with('\t') {
                next_field(&mut rest);
                next_field(&mut rest);
            }
            file.counts = numstat_row(row);
        }
        let mut sections = rest.split("\ndiff --git ").map(first_changed_line);
        for file in &mut files {
            let line = sections.next().flatten();
            file.line = if file.status == ChangedStatus::Deleted || file.counts.is_none() {
                None
            } else {
                line
            };
        }
        let untracked = if end.is_some() {
            String::new()
        } else {
            self.run(
                dir,
                &[
                    "--no-optional-locks",
                    "ls-files",
                    "-z",
                    "--others",
                    "--exclude-standard",
                ],
            )
            .map_err(failed)?
        };
        for path in untracked.split('\0').filter(|path| !path.is_empty()) {
            let text = untracked_text(&dir.join(path));
            files.push(ChangedFile {
                path: path.to_owned(),
                status: ChangedStatus::Untracked,
                line: text.is_some().then_some(1),
                counts: text.map(|added| LineCounts { added, removed: 0 }),
                blob: None,
                from: None,
                landed: false,
            });
        }
        files.retain(|file| !file.path.starts_with(".roundup/"));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.fill_blobs(dir, end, &mut files)?;
        Ok(files)
    }

    /// U7673a, U7673b: each file's `blob`, git's id of the To side, from one process: the tree
    /// read for a commit end, `hash-object --stdin-paths` for the working tree.
    fn fill_blobs(
        &self,
        dir: &Path,
        end: Option<&str>,
        files: &mut [ChangedFile],
    ) -> Result<(), RpcError> {
        let mut links = Vec::new();
        let mut hashed: Vec<&mut ChangedFile> = files
            .iter_mut()
            .filter(|file| {
                file.status != ChangedStatus::Deleted
                    && !file.path.contains('\n')
                    && (end.is_some()
                        || std::fs::symlink_metadata(dir.join(&file.path))
                            .is_ok_and(|meta| !meta.is_dir()))
            })
            .collect();
        if end.is_none() {
            let (symlinks, regular): (Vec<_>, Vec<_>) = hashed.into_iter().partition(|file| {
                std::fs::symlink_metadata(dir.join(&file.path))
                    .is_ok_and(|meta| meta.file_type().is_symlink())
            });
            hashed = regular;
            links = symlinks;
        }
        for file in links {
            file.blob = self.hash_link(dir, &file.path);
        }
        if end.is_none() {
            hashed.retain_mut(|file| match self.kept_blob(dir, &file.path) {
                Some(blob) => {
                    file.blob = Some(blob);
                    false
                }
                None => true,
            });
        }
        if hashed.is_empty() {
            return Ok(());
        }
        let paths: String = hashed
            .iter()
            .map(|file| match end {
                Some(end) => format!("{end}:{}\n", file.path),
                None => format!("{}\n", file.path),
            })
            .collect();
        let args: &[&str] = match end {
            Some(_) => &[
                "--no-optional-locks",
                "cat-file",
                "--batch-check=%(objectname)",
            ],
            None => &["--no-optional-locks", "hash-object", "--stdin-paths"],
        };
        let out = self.output(dir, args, Some(&paths)).map_err(failed)?;
        if out.status.success() {
            let ids = String::from_utf8_lossy(&out.stdout);
            for (file, id) in hashed.iter_mut().zip(ids.lines()) {
                file.blob = (!id.ends_with(" missing")).then(|| id.to_owned());
                if let (None, Some(blob)) = (end, &file.blob) {
                    self.keep_blob(dir, &file.path, blob);
                }
            }
        } else if end.is_some() {
            return Err(failed(String::from_utf8_lossy(&out.stderr).trim()));
        } else {
            // U7673c: a file gone since the listing has no id; the others keep theirs.
            for file in hashed {
                file.blob = self.hash_path(dir, &file.path);
            }
        }
        Ok(())
    }

    /// U7673c: the id of one working-tree path, `None` when git cannot read it.
    pub(super) fn hash_path(&self, dir: &Path, path: &str) -> Option<String> {
        let out = self
            .output(
                dir,
                &["--no-optional-locks", "hash-object", "--stdin-paths"],
                Some(&format!("{path}\n")),
            )
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// U7673c: git stores a symlink as the blob of its link text, so that text is hashed, never
    /// the target's bytes.
    fn hash_link(&self, dir: &Path, path: &str) -> Option<String> {
        let text = std::fs::read_link(dir.join(path)).ok()?;
        let out = self
            .output(
                dir,
                &["--no-optional-locks", "hash-object", "--stdin"],
                Some(&text.to_string_lossy()),
            )
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    }

    /// U7672a, U7960a: the merge base of the remote's main (else the local default branch) with
    /// HEAD. It is kept per checkout, HEAD commit and reference commit, all read on every call,
    /// so a moved HEAD or remote main always computes a new one.
    pub(super) fn comparison_base(&self, dir: &Path) -> Result<String, RpcError> {
        self.head_and_base(dir).map(|(_, base)| base)
    }

    pub(super) fn head_and_base(&self, dir: &Path) -> Result<(String, String), RpcError> {
        let (reference, ids) = self.base_inputs(dir)?;
        let head = ids.lines().next().unwrap_or_default().to_owned();
        let key = (dir.to_path_buf(), ids);
        if let Some(base) = self
            .bases
            .lock()
            .ok()
            .and_then(|bases| bases.get(&key).cloned())
        {
            return Ok((head, base));
        }
        let base = self
            .run(dir, &["merge-base", &reference, &head])
            .map_err(failed)?;
        if let Ok(mut bases) = self.bases.lock() {
            if bases.len() >= 64 {
                bases.clear();
            }
            bases.insert(key, base.clone());
        }
        Ok((head, base))
    }

    /// `run`'s stdout, whole: the records of a `-z` read end in a NUL, which a trim would not touch
    /// but a path's own edge whitespace it would.
    pub(super) fn run_raw(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        let output = self.output(dir, args, None)?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// The reference to compare with and the commits of HEAD and of that reference.
    fn base_inputs(&self, dir: &Path) -> Result<(String, String), RpcError> {
        if let Some(kept) = self.kept_inputs(dir) {
            return Ok(kept);
        }
        let read = self.read_base_inputs(dir)?;
        self.keep_inputs(dir, &read);
        Ok(read)
    }

    fn read_base_inputs(&self, dir: &Path) -> Result<(String, String), RpcError> {
        let ids = |reference: &str| self.run(dir, &["rev-parse", "HEAD", reference]);
        if let Ok(full) = self.run(
            dir,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        ) && full.starts_with("origin/")
            && let Ok(ids) = ids(&full)
        {
            return Ok((full, ids));
        }
        let (_, reference) = self
            .default_branch(dir)
            .ok_or_else(|| failed("no default branch"))?;
        let ids = ids(&reference).map_err(failed)?;
        Ok((reference, ids))
    }

    /// U2540a, U7672a: the same merge base as changed_files, paired with the exact bytes of the
    /// working tree (`Tree`) or of HEAD's commit (`Branch`).
    pub fn compare_file(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        self.compare_file_from(dir, path, to, None)
    }

    /// U8041b: `compare_file` against the commit `base` a listing named; `None` takes the merge base.
    pub(super) fn compare_file_from(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
        base: Option<&str>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        self.compare_file_at(dir, path, to, base, "HEAD")
    }

    /// `compare_file_from` with `head` as the commit the `Branch` side reads, in place of HEAD.
    pub(super) fn compare_file_at(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
        base: Option<&str>,
        head: &str,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        use contracts::agent::FileComparison;
        // Validate and open before Git: no untracked-content sniffing may follow an escaping link.
        let current = match to {
            CompareTarget::Tree => read_worktree_file(dir, path)?,
            CompareTarget::Branch => {
                validate_comparison_path(path)?;
                self.read_head_file(dir, head, path)?
            }
        };
        let base = match base {
            Some(base) => base.to_owned(),
            None => self.comparison_base(dir)?,
        };
        let end = (to == CompareTarget::Branch).then_some(head);
        let ends: Vec<&str> = std::iter::once(base.as_str()).chain(end).collect();
        let names = self
            .run(
                dir,
                &[
                    "--no-optional-locks",
                    "diff",
                    "--no-ext-diff",
                    "--no-textconv",
                    "-M",
                    "--name-status",
                    "-z",
                ]
                .iter()
                .chain(&ends)
                .copied()
                .collect::<Vec<_>>(),
            )
            .map_err(failed)?;
        let mut fields = names.split('\0').filter(|s| !s.is_empty());
        let mut status = None;
        let mut old_path = path.to_owned();
        while let Some(file) = changed_name(&mut fields) {
            if file.path == path {
                status = Some(file.status);
                old_path = file.from.unwrap_or_else(|| path.to_owned());
            }
        }
        // Literal pathspec prevents a filename containing Git magic from selecting other blobs.
        validate_comparison_path(&old_path)?;
        let entry = self
            .run(
                dir,
                &[
                    "--literal-pathspecs",
                    "ls-tree",
                    "-z",
                    &base,
                    "--",
                    &old_path,
                ],
            )
            .map_err(failed)?;
        let old = if entry.is_empty() {
            None
        } else {
            let metadata = entry
                .split('\t')
                .next()
                .ok_or_else(|| failed("invalid tree entry"))?;
            let mut words = metadata.split_whitespace();
            let mode = words.next();
            let kind = words.next();
            let oid = words
                .next()
                .ok_or_else(|| failed("missing blob revision"))?;
            if kind != Some("blob") || mode == Some("120000") {
                return Err(invalid("unsafe_path", "not a regular Base file"));
            }
            let size: u64 = self
                .run(dir, &["cat-file", "-s", oid])
                .map_err(failed)?
                .parse()
                .map_err(failed)?;
            if size > BUDGET {
                return Err(failed("comparison content exceeds the 16 MiB read budget"));
            }
            let output = self
                .output(dir, &["cat-file", "blob", oid], None)
                .map_err(failed)?;
            if !output.status.success() {
                return Err(failed("cannot read Base blob"));
            }
            Some(output.stdout)
        };
        if to == CompareTarget::Tree && status.is_none() && old.is_none() && current.is_some() {
            status = Some(ChangedStatus::Untracked);
        }
        if old.is_none() && current.is_none() {
            return Err(RpcError::new(code::NOT_FOUND, "file_missing"));
        }
        Ok(FileComparison {
            base,
            old_path,
            new_path: path.to_owned(),
            status,
            old: file_content(old)?,
            new: file_content(current)?,
        })
    }
}

impl Git {
    /// The bytes of `path` in the commit `head`; none when it has no regular file there.
    fn read_head_file(
        &self,
        dir: &Path,
        head: &str,
        path: &str,
    ) -> Result<Option<Vec<u8>>, RpcError> {
        let object = format!("{head}:{path}");
        let Ok(kind) = self.run(dir, &["cat-file", "-t", &object]) else {
            return Ok(None);
        };
        if kind != "blob" {
            return Err(invalid("unsafe_path", "not a regular file"));
        }
        let size: u64 = self
            .run(dir, &["cat-file", "-s", &object])
            .map_err(failed)?
            .parse()
            .map_err(failed)?;
        if size > BUDGET {
            return Err(failed("comparison content exceeds the 16 MiB read budget"));
        }
        let output = self
            .output(dir, &["cat-file", "blob", &object], None)
            .map_err(failed)?;
        Ok(output.status.success().then_some(output.stdout))
    }
}

/// The new-side first line of the first hunk of one `git diff -U0` section; `None` for a binary
/// file, 1 for a change with no hunk (a pure rename or mode change).
pub(super) fn first_changed_line(section: &str) -> Option<u32> {
    if section
        .lines()
        .any(|line| line.starts_with("Binary files "))
    {
        return None;
    }
    let Some(hunk) = section.lines().find(|line| line.starts_with("@@ ")) else {
        return Some(1);
    };
    let new_side = hunk.split_whitespace().find(|part| part.starts_with('+'))?;
    let start = new_side.trim_start_matches('+').split(',').next()?;
    Some(start.parse::<u32>().ok()?.max(1))
}

/// The line count of an untracked text file, `None` for a binary one (a NUL in its first 8000
/// bytes, git's rule) or one that cannot be read. Streams the file; nothing of it is returned.
fn untracked_text(path: &Path) -> Option<u32> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let (mut lines, mut last) = (0u32, b'\n');
    for (at, byte) in file.bytes().enumerate() {
        let byte = byte.ok()?;
        if byte == 0 && at < 8000 {
            return None;
        }
        lines += u32::from(byte == b'\n');
        last = byte;
    }
    Some(lines + u32::from(last != b'\n'))
}

/// One `git diff --numstat` row's counts; `None` for a binary file (`-\t-\t`).
pub(super) fn numstat_row(row: &str) -> Option<LineCounts> {
    let mut parts = row.splitn(3, '\t');
    Some(LineCounts {
        added: parts.next()?.parse().ok()?,
        removed: parts.next()?.parse().ok()?,
    })
}

const CONTENT_LIMIT: usize = 4 * 1024 * 1024;
/// The runner's output budget: the most one side's bytes a read holds, which an image over
/// `CONTENT_LIMIT` is read within so its size is exact (U7694a).
const BUDGET: u64 = 16 * 1024 * 1024;

fn validate_comparison_path(path: &str) -> Result<(), RpcError> {
    if path.is_empty()
        || path.split('/').any(|part| {
            part.is_empty() || part == "." || part == ".." || part == ".git" || part == ".roundup"
        })
        || Path::new(path).is_absolute()
        || path.contains('\0')
    {
        return Err(invalid("unsafe_path", "expected a relative Worktree file"));
    }
    Ok(())
}

pub(super) fn read_worktree_file(root: &Path, path: &str) -> Result<Option<Vec<u8>>, RpcError> {
    use rustix::fs::{Mode, OFlags, open, openat};
    validate_comparison_path(path)?;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut directory = open(root, flags | OFlags::DIRECTORY, Mode::empty())
        .map_err(|err| RpcError::from(WorktreeError::Missing(err.to_string())))?;
    let mut parts = path.split('/').peekable();
    while let Some(part) = parts.next() {
        let last = parts.peek().is_none();
        let opened = openat(
            &directory,
            part,
            if last {
                flags
            } else {
                flags | OFlags::DIRECTORY
            },
            Mode::empty(),
        );
        let fd = match opened {
            Ok(fd) => fd,
            Err(rustix::io::Errno::NOENT) => return Ok(None),
            Err(err) => return Err(invalid("unsafe_path", err)),
        };
        if !last {
            directory = fd;
            continue;
        }
        let file = std::fs::File::from(fd);
        if !file.metadata().map_err(failed)?.is_file() {
            return Err(invalid("unsafe_path", "not a regular file"));
        }
        let mut bytes = Vec::new();
        file.take(BUDGET + 1)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        if u64::try_from(bytes.len()).map_err(failed)? > BUDGET {
            return Err(failed("comparison content exceeds the 16 MiB read budget"));
        }
        return Ok(Some(bytes));
    }
    Err(invalid("unsafe_path", "missing file"))
}

/// U2540a, U7694a: what one side's bytes are. Content decides, never a name: text is UTF-8
/// without NUL, a PNG, JPEG, GIF or WebP signature is an `Image` (its `data` left out over
/// `CONTENT_LIMIT`), other bytes are `Binary`; any other side over the limit fails.
pub(super) fn file_content(
    bytes: Option<Vec<u8>>,
) -> Result<contracts::agent::FileContent, RpcError> {
    use base64::Engine;
    use contracts::agent::FileContent;
    use sha2::{Digest, Sha256};
    let Some(bytes) = bytes else {
        return Ok(FileContent::Absent {
            revision: "absent".into(),
        });
    };
    let revision = format!("sha256:{:x}", Sha256::digest(&bytes));
    let mime = if bytes.contains(&0) || std::str::from_utf8(&bytes).is_err() {
        image_mime(&bytes)
    } else {
        None
    };
    if let Some(mime) = mime {
        let over = bytes.len() > CONTENT_LIMIT;
        return Ok(FileContent::Image {
            revision,
            mime: mime.into(),
            size: u32::try_from(bytes.len()).map_err(failed)?,
            data: (!over).then(|| base64::engine::general_purpose::STANDARD.encode(&bytes)),
        });
    }
    if bytes.len() > CONTENT_LIMIT {
        return Err(failed("comparison content exceeds 4 MiB"));
    }
    if bytes.contains(&0) {
        return Ok(FileContent::Binary { revision });
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => FileContent::Text { revision, text },
        Err(_) => FileContent::Binary { revision },
    })
}

/// The MIME type of the four formats the webview decodes, from the bytes' header.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    use imagesize::ImageType;
    match imagesize::image_type(bytes).ok()? {
        ImageType::Png => Some("image/png"),
        ImageType::Jpeg => Some("image/jpeg"),
        ImageType::Gif => Some("image/gif"),
        ImageType::Webp => Some("image/webp"),
        _ => None,
    }
}

/// Both readers consume Git's same NUL-delimited name-status records.
fn changed_name<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<ChangedFile> {
    let letter = fields.next()?;
    changed_entry(letter, fields)
}

/// The next NUL-terminated field of `rest`, which then starts after it.
fn next_field<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (field, tail) = rest.split_once('\0')?;
    *rest = tail;
    Some(field)
}

/// One record whose status `letter` is read: its paths follow in `fields`.
fn changed_entry<'a>(
    letter: &str,
    fields: &mut impl Iterator<Item = &'a str>,
) -> Option<ChangedFile> {
    let from = if letter.starts_with('R') || letter.starts_with('C') {
        Some(fields.next()?.to_owned())
    } else {
        None
    };
    let path = fields.next()?.to_owned();
    let status = match letter.as_bytes().first() {
        Some(b'A') => ChangedStatus::Added,
        Some(b'D') => ChangedStatus::Deleted,
        Some(b'R' | b'C') => ChangedStatus::Renamed,
        _ => ChangedStatus::Modified,
    };
    Some(ChangedFile {
        path,
        status,
        line: None,
        counts: None,
        blob: None,
        from,
        landed: false,
    })
}
