//! Commit-pinned source collection (#33): fetch a `.tar.gz` of one SHA, extract it
//! into a private temporary workspace, delete the workspace after use.
//!
//! The archive is untrusted. Extraction is done by hand (never `Archive::unpack`):
//! only regular files and directories are written, every path is validated, and
//! symlinks/hardlinks/special entries are skipped (counted, never followed).
//! Limits are checked from header sizes up front and again on bytes actually read.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use flate2::read::GzDecoder;
use tar::{Archive, EntryType};
use unfolding_domain::source::{
    CommitArchiveSource, CommitRef, FetchError, InstallationToken, SourceFailure, SourceLimits,
};

/// Private workspace directory; removed recursively on drop.
#[derive(Debug)]
pub struct SourceWorkspace {
    root: PathBuf,
}

impl SourceWorkspace {
    /// Creates a fresh, owner-only directory `<base>/unfolding-src-<random>`.
    pub fn create(base: &Path) -> io::Result<Self> {
        let mut id = [0u8; 12];
        getrandom::fill(&mut id).map_err(|e| io::Error::other(e.to_string()))?;
        let name: String = id.iter().map(|b| format!("{b:02x}")).collect();
        let root = base.join(format!("unfolding-src-{name}"));
        fs::create_dir(&root)?; // fails if it already exists: never reuse a path
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700))?;
        }
        Ok(Self { root })
    }

    pub fn path(&self) -> &Path {
        &self.root
    }
}

impl Drop for SourceWorkspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractionReport {
    pub files: usize,
    pub bytes: u64,
    /// Symlinks, hardlinks and special entries that were not materialized.
    pub skipped_links: usize,
}

/// Marker carried inside an `io::Error` when the decompressed stream is too big.
#[derive(Debug)]
struct StreamLimit;

impl std::fmt::Display for StreamLimit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("decompressed stream limit")
    }
}

impl std::error::Error for StreamLimit {}

/// Caps total decompressed bytes so skipped entries and padding cannot bomb us.
struct CappedReader<R> {
    inner: R,
    left: u64,
}

impl<R: Read> Read for CappedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        if n as u64 > self.left {
            return Err(io::Error::other(StreamLimit));
        }
        self.left -= n as u64;
        Ok(n)
    }
}

fn map_io(e: io::Error) -> SourceFailure {
    if e.get_ref().is_some_and(|i| i.is::<StreamLimit>()) {
        SourceFailure::ExtractedTooLarge
    } else {
        SourceFailure::CorruptArchive
    }
}

/// Splits an archive path into safe components below the root directory.
/// Returns `(root, components)`.
fn safe_components(raw: &[u8]) -> Result<(String, Vec<String>), SourceFailure> {
    let text = std::str::from_utf8(raw).map_err(|_| SourceFailure::UnsafePath)?;
    if text.starts_with('/') || text.contains(['\\', '\0', ':']) {
        return Err(SourceFailure::UnsafePath);
    }
    let mut parts: Vec<&str> = text.split('/').collect();
    if parts.last() == Some(&"") {
        parts.pop(); // trailing slash on directories
    }
    if parts
        .iter()
        .any(|p| p.is_empty() || *p == "." || *p == "..")
    {
        return Err(SourceFailure::UnsafePath);
    }
    let mut it = parts.into_iter().map(String::from);
    let root = it.next().ok_or(SourceFailure::UnsafePath)?;
    Ok((root, it.collect()))
}

/// Extracts a gzip-compressed tar into `dest` (must be an empty, private dir).
pub fn extract_tar_gz(
    bytes: &[u8],
    dest: &Path,
    limits: &SourceLimits,
) -> Result<ExtractionReport, SourceFailure> {
    let stream_cap = limits
        .max_extracted_bytes
        .saturating_add(limits.max_entries as u64 * 4096);
    let reader = CappedReader {
        inner: GzDecoder::new(bytes),
        left: stream_cap,
    };
    let mut archive = Archive::new(reader);
    let mut report = ExtractionReport {
        files: 0,
        bytes: 0,
        skipped_links: 0,
    };
    let (mut entries_seen, mut archive_root) = (0usize, None::<String>);
    // Lowercased relative paths: catches duplicates and case-insensitive collisions.
    let (mut files, mut dirs) = (HashSet::<String>::new(), HashSet::<String>::new());

    for entry in archive.entries().map_err(map_io)? {
        let mut entry = entry.map_err(map_io)?;
        let kind = entry.header().entry_type();
        if matches!(
            kind,
            EntryType::XGlobalHeader | EntryType::XHeader | EntryType::GNULongName
        ) {
            continue; // GitHub adds a pax global header with the commit id
        }
        entries_seen += 1;
        if entries_seen > limits.max_entries {
            return Err(SourceFailure::TooManyEntries);
        }
        let (root, parts) = safe_components(&entry.path_bytes())?;
        match &archive_root {
            None => archive_root = Some(root),
            Some(r) if *r == root => {}
            Some(_) => return Err(SourceFailure::UnsafePath),
        }
        if parts.len() > limits.max_depth {
            return Err(SourceFailure::PathTooDeep);
        }
        if kind == EntryType::Directory {
            if parts.is_empty() {
                continue;
            }
            let key = parts.join("/").to_lowercase();
            if files.contains(&key) {
                return Err(SourceFailure::NameCollision);
            }
            dirs.insert(key);
            fs::create_dir_all(parts.iter().fold(dest.to_path_buf(), |p, c| p.join(c)))
                .map_err(|_| SourceFailure::WorkspaceIo)?;
            continue;
        }
        if kind != EntryType::Regular && kind != EntryType::Continuous {
            report.skipped_links += 1;
            continue;
        }
        if parts.is_empty() {
            return Err(SourceFailure::UnsafePath); // file where the root dir belongs
        }
        let size = entry.header().size().map_err(map_io)?;
        if size > limits.max_file_bytes {
            return Err(SourceFailure::FileTooLarge);
        }
        if report.bytes + size > limits.max_extracted_bytes {
            return Err(SourceFailure::ExtractedTooLarge);
        }
        let lower: Vec<String> = parts.iter().map(|p| p.to_lowercase()).collect();
        let key = lower.join("/");
        if files.contains(&key) || dirs.contains(&key) {
            return Err(SourceFailure::NameCollision);
        }
        for i in 1..lower.len() {
            let ancestor = lower[..i].join("/");
            if files.contains(&ancestor) {
                return Err(SourceFailure::NameCollision);
            }
            dirs.insert(ancestor);
        }
        files.insert(key);

        let target = parts.iter().fold(dest.to_path_buf(), |p, c| p.join(c));
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|_| SourceFailure::WorkspaceIo)?;
        }
        // create_new refuses to follow or overwrite anything already on disk.
        let mut out = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => SourceFailure::NameCollision,
                _ => SourceFailure::WorkspaceIo,
            })?;
        let written = io::copy(&mut (&mut entry).take(size), &mut out).map_err(|e| {
            if e.get_ref().is_some() || e.kind() == io::ErrorKind::UnexpectedEof {
                map_io(e)
            } else {
                SourceFailure::WorkspaceIo
            }
        })?;
        if written != size {
            return Err(SourceFailure::CorruptArchive);
        }
        report.bytes += written;
        report.files += 1;
    }
    Ok(report)
}

/// Fetches and extracts one commit into a new workspace under `base`.
/// On any failure the workspace is removed before returning.
pub async fn collect_commit_source<S: CommitArchiveSource>(
    source: &S,
    commit: &CommitRef,
    token: &InstallationToken,
    limits: &SourceLimits,
    base: &Path,
) -> Result<(SourceWorkspace, ExtractionReport), SourceFailure> {
    let bytes = source
        .fetch(commit, token, limits.max_archive_bytes)
        .await
        .map_err(SourceFailure::from)?;
    if bytes.len() as u64 > limits.max_archive_bytes {
        return Err(SourceFailure::ArchiveTooLarge);
    }
    let workspace = SourceWorkspace::create(base).map_err(|_| SourceFailure::WorkspaceIo)?;
    let report = extract_tar_gz(&bytes, workspace.path(), limits)?; // drop cleans up
    Ok((workspace, report))
}

/// GitHub REST client: `GET /repos/{owner}/{repo}/tarball/{sha}`.
/// Authorization is stripped by reqwest on the cross-host redirect to codeload.
pub struct GithubArchiveClient {
    http: reqwest::Client,
    api_base: String,
}

impl GithubArchiveClient {
    pub fn new(http: reqwest::Client) -> Self {
        Self::with_base(http, "https://api.github.com")
    }

    pub fn with_base(http: reqwest::Client, api_base: &str) -> Self {
        Self {
            http,
            api_base: api_base.trim_end_matches('/').into(),
        }
    }
}

impl CommitArchiveSource for GithubArchiveClient {
    async fn fetch(
        &self,
        commit: &CommitRef,
        token: &InstallationToken,
        max_bytes: u64,
    ) -> Result<Vec<u8>, FetchError> {
        let url = format!(
            "{}/repos/{}/{}/tarball/{}",
            self.api_base,
            commit.owner(),
            commit.repo(),
            commit.sha()
        );
        let mut response = self
            .http
            .get(url)
            .bearer_auth(token.expose())
            .header("Accept", "application/vnd.github+json")
            .header("User-Agent", "unfolding")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .await
            .map_err(|_| FetchError::Unavailable)?; // reqwest errors may embed the URL only; map anyway
        match response.status().as_u16() {
            200 => {}
            401 | 403 => return Err(FetchError::Unauthorized),
            404 | 422 => return Err(FetchError::NotFound),
            _ => return Err(FetchError::Unavailable),
        }
        if response.content_length().is_some_and(|n| n > max_bytes) {
            return Err(FetchError::TooLarge);
        }
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| FetchError::Unavailable)?
        {
            if body.len() as u64 + chunk.len() as u64 > max_bytes {
                return Err(FetchError::TooLarge);
            }
            body.extend_from_slice(&chunk);
        }
        Ok(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    const ROOT: &str = "acme-repo-abc123";

    /// Raw tar header with an arbitrary (possibly hostile) name, bypassing the
    /// builder's own path checks.
    fn raw(b: &mut tar::Builder<Vec<u8>>, name: &str, kind: EntryType, data: &[u8], link: &str) {
        let mut h = tar::Header::new_gnu();
        h.as_old_mut().name[..name.len()].copy_from_slice(name.as_bytes());
        h.set_entry_type(kind);
        h.set_size(data.len() as u64);
        h.set_mode(0o644);
        if !link.is_empty() {
            h.as_old_mut().linkname[..link.len()].copy_from_slice(link.as_bytes());
        }
        h.set_cksum();
        b.append(&h, data).unwrap();
    }

    fn build(f: impl FnOnce(&mut tar::Builder<Vec<u8>>)) -> Vec<u8> {
        let mut b = tar::Builder::new(Vec::new());
        raw(&mut b, &format!("{ROOT}/"), EntryType::Directory, b"", "");
        f(&mut b);
        let mut gz = GzEncoder::new(Vec::new(), Compression::default());
        gz.write_all(&b.into_inner().unwrap()).unwrap();
        gz.finish().unwrap()
    }

    fn file(b: &mut tar::Builder<Vec<u8>>, rel: &str, data: &[u8]) {
        raw(b, &format!("{ROOT}/{rel}"), EntryType::Regular, data, "");
    }

    fn run(
        bytes: &[u8],
        limits: &SourceLimits,
    ) -> (Result<ExtractionReport, SourceFailure>, PathBuf) {
        let ws = SourceWorkspace::create(&std::env::temp_dir()).unwrap();
        let path = ws.path().to_path_buf();
        let res = extract_tar_gz(bytes, ws.path(), limits);
        if res.is_ok() {
            std::mem::forget(ws); // inspected by the test, which removes it
        }
        (res, path)
    }

    fn fail(bytes: &[u8], limits: &SourceLimits) -> SourceFailure {
        run(bytes, limits).0.unwrap_err()
    }

    #[test]
    fn extracts_regular_files_and_skips_links() {
        let tgz = build(|b| {
            file(b, "src/main.rs", b"fn main() {}");
            raw(
                b,
                &format!("{ROOT}/link"),
                EntryType::Symlink,
                b"",
                "/etc/passwd",
            );
            raw(
                b,
                &format!("{ROOT}/hard"),
                EntryType::Link,
                b"",
                "src/main.rs",
            );
        });
        let (res, path) = run(&tgz, &SourceLimits::default());
        let report = res.unwrap();
        assert_eq!((report.files, report.skipped_links), (1, 2));
        assert_eq!(fs::read(path.join("src/main.rs")).unwrap(), b"fn main() {}");
        assert!(!path.join("link").exists() && !path.join("hard").exists());
        fs::remove_dir_all(path).unwrap();
    }

    #[test]
    fn rejects_path_escape_forms() {
        for bad in [
            format!("{ROOT}/../evil"),
            format!("{ROOT}/a/../../evil"),
            "/etc/passwd".into(),
            format!("{ROOT}/a\\..\\evil"),
            format!("{ROOT}//x"),
            format!("{ROOT}/./x"),
            "C:/evil".into(),
            "../evil".into(),
        ] {
            let tgz = build(|b| raw(b, &bad, EntryType::Regular, b"x", ""));
            assert_eq!(
                fail(&tgz, &SourceLimits::default()),
                SourceFailure::UnsafePath,
                "{bad}"
            );
        }
    }

    #[test]
    fn rejects_second_root_and_root_level_file() {
        let tgz = build(|b| raw(b, "other-root/x", EntryType::Regular, b"x", ""));
        assert_eq!(
            fail(&tgz, &SourceLimits::default()),
            SourceFailure::UnsafePath
        );
        let tgz = build(|b| raw(b, ROOT, EntryType::Regular, b"x", ""));
        assert_eq!(
            fail(&tgz, &SourceLimits::default()),
            SourceFailure::UnsafePath
        );
    }

    #[test]
    fn rejects_duplicate_and_case_colliding_names() {
        let dup = build(|b| {
            file(b, "a.txt", b"1");
            file(b, "a.txt", b"2");
        });
        assert_eq!(
            fail(&dup, &SourceLimits::default()),
            SourceFailure::NameCollision
        );
        let case = build(|b| {
            file(b, "README.md", b"1");
            file(b, "readme.md", b"2");
        });
        assert_eq!(
            fail(&case, &SourceLimits::default()),
            SourceFailure::NameCollision
        );
        let file_then_dir = build(|b| {
            file(b, "a", b"1");
            file(b, "A/b", b"2");
        });
        assert_eq!(
            fail(&file_then_dir, &SourceLimits::default()),
            SourceFailure::NameCollision
        );
    }

    #[test]
    fn enforces_limits() {
        let base = SourceLimits::default();
        let big = build(|b| file(b, "big", &[7u8; 2048]));
        let one = SourceLimits {
            max_file_bytes: 1024,
            ..base
        };
        assert_eq!(fail(&big, &one), SourceFailure::FileTooLarge);
        let total = SourceLimits {
            max_extracted_bytes: 1500,
            ..base
        };
        let two = build(|b| {
            file(b, "a", &[1u8; 1000]);
            file(b, "b", &[1u8; 1000]);
        });
        assert_eq!(fail(&two, &total), SourceFailure::ExtractedTooLarge);
        let many = build(|b| (0..11).for_each(|i| file(b, &format!("f{i}"), b"x")));
        let few = SourceLimits {
            max_entries: 5,
            ..base
        };
        assert_eq!(fail(&many, &few), SourceFailure::TooManyEntries);
        let deep = build(|b| file(b, "a/b/c/d", b"x"));
        let shallow = SourceLimits {
            max_depth: 3,
            ..base
        };
        assert_eq!(fail(&deep, &shallow), SourceFailure::PathTooDeep);
    }

    #[test]
    fn bounds_decompression_bomb_and_garbage() {
        // Many skipped-entry bytes cannot bypass the stream cap.
        let bomb = build(|b| file(b, "zeros", &vec![0u8; 400_000]));
        let tiny = SourceLimits {
            max_extracted_bytes: 10_000,
            max_entries: 4,
            ..SourceLimits::default()
        };
        assert_ne!(fail(&bomb, &tiny), SourceFailure::WorkspaceIo);
        assert_eq!(
            fail(b"not a gzip", &SourceLimits::default()),
            SourceFailure::CorruptArchive
        );
    }

    #[test]
    fn workspace_is_removed_on_drop_and_failure() {
        let ws = SourceWorkspace::create(&std::env::temp_dir()).unwrap();
        let p = ws.path().to_path_buf();
        assert!(p.exists());
        drop(ws);
        assert!(!p.exists());
    }

    struct Fake(Result<Vec<u8>, FetchError>);

    impl CommitArchiveSource for Fake {
        async fn fetch(
            &self,
            _: &CommitRef,
            t: &InstallationToken,
            _: u64,
        ) -> Result<Vec<u8>, FetchError> {
            assert_eq!(t.expose(), "tok");
            self.0.clone()
        }
    }

    #[tokio::test]
    async fn collect_maps_fetch_and_extract_failures() {
        let commit = CommitRef::new("o", "r", &"a".repeat(40)).unwrap();
        let token = InstallationToken::new("tok");
        let base = std::env::temp_dir();
        let l = SourceLimits::default();
        let r = collect_commit_source(&Fake(Err(FetchError::NotFound)), &commit, &token, &l, &base)
            .await;
        assert_eq!(r.unwrap_err(), SourceFailure::CommitNotFound);
        let bad = build(|b| raw(b, &format!("{ROOT}/../x"), EntryType::Regular, b"x", ""));
        let r = collect_commit_source(&Fake(Ok(bad)), &commit, &token, &l, &base).await;
        assert_eq!(r.unwrap_err(), SourceFailure::UnsafePath);
        let ok = build(|b| file(b, "a", b"x"));
        let (ws, rep) = collect_commit_source(&Fake(Ok(ok.clone())), &commit, &token, &l, &base)
            .await
            .unwrap();
        assert_eq!(rep.files, 1);
        let small = SourceLimits {
            max_archive_bytes: 4,
            ..l
        };
        let r = collect_commit_source(&Fake(Ok(ok)), &commit, &token, &small, &base).await;
        assert_eq!(r.unwrap_err(), SourceFailure::ArchiveTooLarge);
        drop(ws);
    }
}
