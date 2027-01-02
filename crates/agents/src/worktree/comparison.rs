use std::io::Read;
use std::path::Path;

use contracts::agent::{
    ChangedFile, ChangedFiles, ChangedStatus, CompareTarget, LineCounts, Unshown,
};
use rpc::{RpcError, code};

use super::{Git, Worktree, WorktreeError, failed, invalid};

pub(super) type PathAndBlob = (String, Option<String>, Option<String>);

impl Git {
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

    pub(super) fn list_paths_and_blobs(
        &self,
        dir: &Path,
        base: &str,
    ) -> Result<Vec<PathAndBlob>, RpcError> {
        let out = self
            .run_raw(
                dir,
                &[
                    "--no-optional-locks",
                    "diff",
                    "--no-color",
                    "--no-ext-diff",
                    "-M",
                    "--raw",
                    "-z",
                    base,
                ],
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
        let untracked = self
            .run(
                dir,
                &[
                    "--no-optional-locks",
                    "ls-files",
                    "-z",
                    "--others",
                    "--exclude-standard",
                ],
            )
            .map_err(failed)?;
        for path in untracked.split('\0').filter(|path| !path.is_empty()) {
            files.push(ChangedFile {
                path: path.to_owned(),
                status: ChangedStatus::Untracked,
                line: None,
                counts: None,
                blob: None,
                from: None,
                landed: false,
                parts: Vec::new(),
            });
        }
        files.retain(|file| !file.path.starts_with(".roundup/"));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.fill_blobs(dir, None, &mut files)?;
        Ok(files
            .into_iter()
            .map(|file| (file.path, file.from, file.blob))
            .collect())
    }

    pub(super) fn listed_against(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
    ) -> Result<Vec<ChangedFile>, RpcError> {
        let ends: Vec<&str> = std::iter::once(base).chain(end).collect();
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
                parts: Vec::new(),
            });
        }
        files.retain(|file| !file.path.starts_with(".roundup/"));
        files.sort_by(|a, b| a.path.cmp(&b.path));
        self.fill_blobs(dir, end, &mut files)?;
        Ok(files)
    }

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
            for file in hashed {
                file.blob = self.hash_path(dir, &file.path);
            }
        }
        Ok(())
    }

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

    pub(super) fn run_raw(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        let output = self.output(dir, args, None)?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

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

    pub fn compare_file(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        self.compare_file_from(dir, path, to, None)
    }

    pub(super) fn compare_file_from(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
        base: Option<&str>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        self.compare_file_at(dir, path, to, base, "HEAD")
    }

    pub(super) fn compare_file_at(
        &self,
        dir: &Path,
        path: &str,
        to: CompareTarget,
        base: Option<&str>,
        head: &str,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        use contracts::agent::FileComparison;
        let current = match to {
            CompareTarget::Tree => read_worktree_file(dir, path)?,
            CompareTarget::Branch => self.tree_side(dir, head, path)?,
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
        let old = self.tree_side(dir, &base, &old_path)?;
        let current = self.as_gitlink(dir, path, &old, current);
        if to == CompareTarget::Tree
            && status.is_none()
            && matches!(old, Side::Absent)
            && !matches!(current, Side::Absent)
        {
            status = Some(ChangedStatus::Untracked);
        }
        if matches!(old, Side::Absent) && matches!(current, Side::Absent) {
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

pub(super) enum Side {
    Absent,
    Bytes(Vec<u8>),
    Unshown(Unshown),
}

impl Git {
    pub(super) fn tree_side(&self, dir: &Path, rev: &str, path: &str) -> Result<Side, RpcError> {
        validate_comparison_path(path.trim_end_matches('/'))?;
        let entry = self
            .run(
                dir,
                &[
                    "--literal-pathspecs",
                    "ls-tree",
                    "-z",
                    "-l",
                    &format!("{rev}^{{commit}}"),
                    "--",
                    path.trim_end_matches('/'),
                ],
            )
            .map_err(|err| {
                if super::is_late(&err) {
                    self.slow(&err)
                } else {
                    invalid("unsafe_path", "not a commit in the checkout")
                }
            })?;
        let Some(meta) = entry.split('\t').next().filter(|meta| !meta.is_empty()) else {
            return Ok(Side::Absent);
        };
        let mut words = meta.split_whitespace();
        let (_mode, kind) = (words.next(), words.next());
        let oid = words
            .next()
            .ok_or_else(|| failed("missing blob revision"))?;
        match kind {
            Some("commit") => Ok(Side::Bytes(
                format!("Subproject commit {oid}\n").into_bytes(),
            )),
            Some("blob") => {
                let size: u64 = words
                    .next()
                    .and_then(|size| size.parse().ok())
                    .ok_or_else(|| failed("invalid tree entry"))?;
                if size > BUDGET {
                    return Ok(Side::Unshown(Unshown::Oversize));
                }
                let output = self
                    .output(dir, &["cat-file", "blob", oid], None)
                    .map_err(|err| self.slow(err))?;
                if !output.status.success() {
                    return Err(failed("cannot read Base blob"));
                }
                Ok(Side::Bytes(output.stdout))
            }
            _ => Ok(Side::Absent),
        }
    }

    pub(super) fn as_gitlink(&self, dir: &Path, path: &str, old: &Side, new: Side) -> Side {
        if !matches!(new, Side::Unshown(Unshown::Nested)) {
            return new;
        }
        let path = path.trim_end_matches('/');
        let kept = matches!(old, Side::Bytes(bytes) if bytes.starts_with(b"Subproject commit "));
        let staged = || {
            self.run(dir, &["--literal-pathspecs", "ls-files", "-s", "--", path])
                .ok()
                .and_then(|row| {
                    let mut words = row.split_whitespace();
                    (words.next() == Some("160000")).then(|| words.next().map(str::to_owned))?
                })
        };
        let Some(staged) = kept.then(String::new).or_else(staged) else {
            return new;
        };
        let head = self
            .run(&dir.join(path), &["rev-parse", "HEAD"])
            .ok()
            .filter(|head| !head.is_empty())
            .unwrap_or(staged);
        if head.is_empty() {
            return new;
        }
        Side::Bytes(format!("Subproject commit {head}\n").into_bytes())
    }
}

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

pub(super) fn numstat_row(row: &str) -> Option<LineCounts> {
    let mut parts = row.splitn(3, '\t');
    Some(LineCounts {
        added: parts.next()?.parse().ok()?,
        removed: parts.next()?.parse().ok()?,
    })
}

pub(super) const CONTENT_LIMIT: usize = 4 * 1024 * 1024;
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

pub(super) fn read_worktree_file(root: &Path, path: &str) -> Result<Side, RpcError> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use rustix::io::Errno;
    let path = path.trim_end_matches('/');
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
            Err(Errno::NOENT | Errno::NOTDIR) => return Ok(Side::Absent),
            Err(Errno::LOOP) if !last => return Ok(Side::Absent),
            Err(Errno::LOOP) => {
                return match std::fs::read_link(root.join(path)) {
                    Ok(target) => Ok(Side::Bytes(target.as_os_str().as_encoded_bytes().to_vec())),
                    Err(_) => Ok(Side::Absent),
                };
            }
            Err(Errno::ACCESS | Errno::PERM) => return Ok(Side::Unshown(Unshown::Permission)),
            Err(err) => return Err(invalid("unsafe_path", err)),
        };
        if !last {
            directory = fd;
            continue;
        }
        let file = std::fs::File::from(fd);
        let meta = file.metadata().map_err(failed)?;
        if meta.is_dir() {
            return Ok(Side::Unshown(Unshown::Nested));
        }
        if !meta.is_file() {
            return Err(invalid("unsafe_path", "not a regular file"));
        }
        let mut bytes = Vec::new();
        file.take(BUDGET + 1)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        if u64::try_from(bytes.len()).map_err(failed)? > BUDGET {
            return Ok(Side::Unshown(Unshown::Oversize));
        }
        return Ok(Side::Bytes(bytes));
    }
    Err(invalid("unsafe_path", "missing file"))
}

pub(super) fn file_content(side: Side) -> Result<contracts::agent::FileContent, RpcError> {
    use base64::Engine;
    use contracts::agent::FileContent;
    use sha2::{Digest, Sha256};
    let bytes = match side {
        Side::Absent => {
            return Ok(FileContent::Absent {
                revision: "absent".into(),
            });
        }
        Side::Unshown(why) => return Ok(FileContent::Unshown { why }),
        Side::Bytes(bytes) => bytes,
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
        return Ok(FileContent::Unshown {
            why: Unshown::Oversize,
        });
    }
    if bytes.contains(&0) {
        return Ok(FileContent::Binary { revision });
    }
    Ok(match String::from_utf8(bytes) {
        Ok(text) => FileContent::Text { revision, text },
        Err(_) => FileContent::Binary { revision },
    })
}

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

fn changed_name<'a>(fields: &mut impl Iterator<Item = &'a str>) -> Option<ChangedFile> {
    let letter = fields.next()?;
    changed_entry(letter, fields)
}

fn next_field<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (field, tail) = rest.split_once('\0')?;
    *rest = tail;
    Some(field)
}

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
        parts: Vec::new(),
    })
}
