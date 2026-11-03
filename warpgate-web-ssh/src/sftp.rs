//! SFTP over a web SSH session.
//!
//! The SFTP subsystem runs on a regular session channel of the session's [`RemoteClient`]
//! connection. That channel's output arrives through the shared event stream
//! (`RCEvent::Output`), so it is routed here instead of to the WebSocket, and fed to a
//! [`russh_sftp`] client through an in-memory duplex pipe (see [`run_bridge`]).
//!
//! [`RemoteClient`]: warpgate_protocol_ssh::RemoteClient

use std::collections::HashSet;

use bytes::{Bytes, BytesMut};
use poem_openapi::{Enum, Object};
use russh_sftp::client::SftpSession;
use russh_sftp::client::error::Error as SftpClientError;
pub use russh_sftp::client::fs::File as SftpFile;
use russh_sftp::client::fs::Metadata;
use russh_sftp::protocol::{FileType, OpenFlags, StatusCode};
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::zip_stream::{EntryMeta, ZipStreamWriter};

/// Recursion limit for recursive deletes, a guard against pathological trees.
const MAX_DELETE_DEPTH: usize = 64;
/// Buffer size of each direction of the in-memory pipe between the SSH channel and the
/// SFTP client.
pub(crate) const BRIDGE_BUFFER: usize = 256 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 30;
/// Name of the entry listing what a zip download left out.
pub const ZIP_NOTES_NAME: &str = "WARPGATE-ARCHIVE-ERRORS.txt";
/// Lines kept in [`ZIP_NOTES_NAME`]; further problems are only counted.
const ZIP_MAX_NOTES: usize = 1000;

#[derive(Enum, Debug, Clone, Copy, PartialEq, Eq)]
#[oai(rename_all = "lowercase")]
pub enum SftpEntryKind {
    File,
    Dir,
    Symlink,
    Other,
}

#[derive(Object, Debug, Clone)]
pub struct SftpEntry {
    pub name: String,
    pub kind: SftpEntryKind,
    pub size: u64,
    pub modified: Option<OffsetDateTime>,
    pub permissions: Option<u32>,
}

#[derive(Object, Debug, Clone)]
pub struct SftpListing {
    /// Canonical absolute path of the listed directory
    pub path: String,
    pub entries: Vec<SftpEntry>,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum SftpError {
    #[error("{0}")]
    NotFound(String),
    #[error("{0}")]
    PermissionDenied(String),
    #[error("{0}")]
    AlreadyExists(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("The SSH session is not connected")]
    NotConnected,
    #[error("{0}")]
    Internal(String),
}

impl SftpError {
    fn status_message(code: StatusCode, message: &str) -> String {
        if message.is_empty() {
            code.to_string()
        } else {
            message.to_owned()
        }
    }
}

impl From<SftpClientError> for SftpError {
    fn from(error: SftpClientError) -> Self {
        match error {
            SftpClientError::Status(status) => {
                let message = Self::status_message(status.status_code, &status.error_message);
                match status.status_code {
                    StatusCode::NoSuchFile => Self::NotFound(message),
                    StatusCode::PermissionDenied => Self::PermissionDenied(message),
                    StatusCode::Failure | StatusCode::BadMessage | StatusCode::OpUnsupported => {
                        Self::BadRequest(message)
                    }
                    StatusCode::Ok
                    | StatusCode::Eof
                    | StatusCode::NoConnection
                    | StatusCode::ConnectionLost => Self::Internal(message),
                }
            }
            error => Self::Internal(format!("SFTP error: {error}")),
        }
    }
}

impl From<std::io::Error> for SftpError {
    fn from(error: std::io::Error) -> Self {
        Self::Internal(format!("SFTP I/O error: {error}"))
    }
}

/// Rejects paths the SFTP wire format or remote server can't represent sensibly.
pub fn validate_path(path: &str) -> Result<&str, SftpError> {
    if path.is_empty() {
        return Err(SftpError::BadRequest("Path must not be empty".into()));
    }
    if path.contains('\0') {
        return Err(SftpError::BadRequest("Path must not contain NUL".into()));
    }
    Ok(path)
}

/// Last component of a remote (POSIX) path; `/` for the root.
pub fn basename(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { "" } else { "/" };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

/// Joins a remote directory path and an entry name.
pub fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else if parent.ends_with('/') {
        format!("{parent}{name}")
    } else {
        format!("{parent}/{name}")
    }
}

/// `.` / `..` entries, and names that could never be a real child.
fn is_pseudo_entry(name: &str) -> bool {
    matches!(name, "" | "." | "..") || name.contains('/')
}

const fn kind_of(file_type: FileType) -> SftpEntryKind {
    match file_type {
        FileType::Dir => SftpEntryKind::Dir,
        FileType::File => SftpEntryKind::File,
        FileType::Symlink => SftpEntryKind::Symlink,
        FileType::Other => SftpEntryKind::Other,
    }
}

pub fn entry_from_metadata(name: String, metadata: &Metadata) -> SftpEntry {
    let modified = metadata
        .mtime
        .and_then(|t| OffsetDateTime::from_unix_timestamp(i64::from(t)).ok());
    SftpEntry {
        name,
        kind: kind_of(metadata.file_type()),
        size: metadata.size.unwrap_or(0),
        modified,
        // the type bits are already conveyed by `kind`
        permissions: metadata.permissions.map(|p| p & 0o7777),
    }
}

/// Directories first, then by name.
fn sort_entries(entries: &mut [SftpEntry]) {
    entries.sort_by(|a, b| {
        (a.kind != SftpEntryKind::Dir)
            .cmp(&(b.kind != SftpEntryKind::Dir))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// Bounds of a zip download.
#[derive(Debug, Clone, Copy)]
pub struct ZipLimits {
    /// Entries (files and directories) in the archive; the walk stops at this many.
    pub max_entries: usize,
    /// Directory levels below a selected item; deeper directories are not descended into.
    pub max_depth: usize,
}

impl Default for ZipLimits {
    fn default() -> Self {
        Self {
            max_entries: 50_000,
            max_depth: MAX_DELETE_DEPTH,
        }
    }
}

/// A selected item of a zip download, resolved by [`SftpChannel::zip_selection`].
#[derive(Debug, Clone)]
pub struct ZipRoot {
    path: String,
    /// Path inside the archive; empty for `/`, whose children go to the top level
    name: String,
    metadata: Metadata,
}

/// What a finished zip download contains.
#[derive(Debug, Clone, Default)]
pub struct ZipSummary {
    /// Entries written, excluding [`ZIP_NOTES_NAME`]
    pub entries: usize,
    /// Uncompressed bytes of file data
    pub file_bytes: u64,
    /// Items left out because they couldn't be read
    pub skipped: usize,
    /// Whether [`ZipLimits`] cut the walk short
    pub truncated: bool,
}

/// Splits an absolute path into its components, rejecting `.`/`..` so that archive
/// names can be derived lexically.
fn absolute_components(path: &str) -> Result<Vec<&str>, SftpError> {
    let path = validate_path(path)?;
    if !path.starts_with('/') {
        return Err(SftpError::BadRequest(format!(
            "{path} is not an absolute path"
        )));
    }
    let components: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
    if components.iter().any(|c| matches!(*c, "." | "..")) {
        return Err(SftpError::BadRequest(format!(
            "{path} must not contain . or .. components"
        )));
    }
    Ok(components)
}

/// Archive names keep a little of the remote naming safe for any extractor: no
/// backslashes, which Windows tools treat as separators.
fn archive_name_component(name: &str) -> String {
    name.replace('\\', "_")
}

/// Pairs each selected path with its path inside the archive: relative to the
/// selection's deepest common parent directory. Duplicates are dropped.
fn zip_entry_names(paths: &[String]) -> Result<Vec<(String, String)>, SftpError> {
    let split = paths
        .iter()
        .map(|p| absolute_components(p))
        .collect::<Result<Vec<_>, _>>()?;
    let parent_len = |c: &Vec<&str>| c.len().saturating_sub(1);
    let mut common = split.first().map_or(0, parent_len);
    if let Some(first) = split.first() {
        for components in &split {
            common = common.min(parent_len(components)).min(
                first
                    .iter()
                    .zip(components)
                    .take_while(|(a, b)| a == b)
                    .count(),
            );
        }
    }
    let mut seen = HashSet::new();
    let mut result = Vec::new();
    for components in split {
        let path = format!("/{}", components.join("/"));
        if !seen.insert(path.clone()) {
            continue;
        }
        let name = components[common.min(components.len())..]
            .iter()
            .map(|c| archive_name_component(c))
            .collect::<Vec<_>>()
            .join("/");
        result.push((path, name));
    }
    Ok(result)
}

/// A default archive name (without `.zip`) for a selection.
pub fn default_zip_name(paths: &[String]) -> String {
    if let [single] = paths {
        return match basename(single) {
            "" | "/" => "root".into(),
            name => name.to_owned(),
        };
    }
    // the common parent: a selected path minus its archive name
    let parent = zip_entry_names(paths)
        .ok()
        .and_then(|names| names.into_iter().next())
        .map(|(path, name)| {
            path.strip_suffix(name.as_str())
                .unwrap_or(&path)
                .trim_end_matches('/')
                .to_owned()
        });
    match parent.as_deref().map(basename) {
        Some("" | "/") | None => "download".into(),
        Some(name) => name.to_owned(),
    }
}

/// A pending item of the zip walk.
struct ZipItem {
    path: String,
    name: String,
    metadata: Metadata,
    depth: usize,
}

/// Collects what a zip download leaves out.
#[derive(Default)]
struct ZipNotes {
    lines: Vec<String>,
    count: usize,
}

impl ZipNotes {
    fn push(&mut self, line: String) {
        self.count += 1;
        if self.lines.len() < ZIP_MAX_NOTES {
            self.lines.push(line);
        }
    }

    fn render(&self) -> String {
        let mut text = String::from("Some items could not be added to this archive:\n\n");
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        if self.count > self.lines.len() {
            text.push_str(&format!("... and {} more\n", self.count - self.lines.len()));
        }
        text
    }
}

fn entry_meta(metadata: &Metadata) -> EntryMeta {
    EntryMeta {
        mtime: metadata.mtime,
        mode: metadata.permissions.map(|p| p & 0o7777),
    }
}

/// Pumps bytes between the SSH channel and the SFTP client's end of a duplex pipe.
///
/// * `inbound` carries the channel's output (target → client); closing it (the channel
///   closed) ends the bridge.
/// * `outbound` is called with everything the SFTP client writes (client → target); it
///   returns `false` once the channel can no longer accept data.
///
/// Returns when either side is done or `alive` is cancelled, and cancels `alive` itself so
/// every holder of the token learns the channel is gone. Dropping `stream` on return makes
/// the SFTP client see EOF and fail any pending requests.
pub(crate) async fn run_bridge<S, F>(
    stream: S,
    mut inbound: mpsc::Receiver<Bytes>,
    outbound: F,
    alive: CancellationToken,
) where
    S: AsyncRead + AsyncWrite + Send + Unpin,
    F: Fn(Bytes) -> bool + Send,
{
    let (mut rd, mut wr) = tokio::io::split(stream);

    let pump_in = async {
        while let Some(data) = inbound.recv().await {
            if wr.write_all(&data).await.is_err() {
                break;
            }
        }
    };

    let pump_out = async {
        let mut buf = BytesMut::with_capacity(64 * 1024);
        loop {
            buf.reserve(64 * 1024);
            match rd.read_buf(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if !outbound(buf.split().freeze()) {
                        break;
                    }
                }
            }
        }
    };

    tokio::select! {
        () = pump_in => {}
        () = pump_out => {}
        () = alive.cancelled() => {}
    }
    alive.cancel();
}

/// A live SFTP subsystem channel and its client.
pub struct SftpChannel {
    channel_id: Uuid,
    sftp: SftpSession,
    alive: CancellationToken,
}

impl SftpChannel {
    pub(crate) fn new(channel_id: Uuid, sftp: SftpSession, alive: CancellationToken) -> Self {
        sftp.set_timeout(REQUEST_TIMEOUT_SECS);
        Self {
            channel_id,
            sftp,
            alive,
        }
    }

    pub(crate) fn client_config() -> russh_sftp::client::Config {
        russh_sftp::client::Config {
            request_timeout_secs: REQUEST_TIMEOUT_SECS,
            ..Default::default()
        }
    }

    pub const fn channel_id(&self) -> Uuid {
        self.channel_id
    }

    pub fn is_alive(&self) -> bool {
        !self.alive.is_cancelled()
    }

    /// Resolves a path to its canonical absolute form; empty → the home directory.
    pub async fn canonicalize(&self, path: Option<&str>) -> Result<String, SftpError> {
        let path = match path {
            None | Some("") => ".",
            Some(path) => validate_path(path)?,
        };
        Ok(self.sftp.canonicalize(path).await?)
    }

    pub async fn list(&self, path: Option<&str>) -> Result<SftpListing, SftpError> {
        let path = self.canonicalize(path).await?;
        let mut entries: Vec<SftpEntry> = self
            .sftp
            .read_dir(path.as_str())
            .await?
            .filter(|entry| !is_pseudo_entry(&entry.file_name()))
            .map(|entry| entry_from_metadata(entry.file_name(), &entry.metadata()))
            .collect();
        sort_entries(&mut entries);
        Ok(SftpListing { path, entries })
    }

    /// Follows symlinks, so the frontend can resolve where a link points; a dangling link
    /// is reported as the link itself.
    pub async fn stat(&self, path: &str) -> Result<SftpEntry, SftpError> {
        let path = validate_path(path)?;
        let metadata = match self.sftp.metadata(path).await {
            Ok(metadata) => metadata,
            Err(error) => match self.sftp.symlink_metadata(path).await {
                Ok(metadata) => metadata,
                Err(_) => return Err(error.into()),
            },
        };
        Ok(entry_from_metadata(basename(path).to_owned(), &metadata))
    }

    pub async fn mkdir(&self, path: &str) -> Result<(), SftpError> {
        let path = validate_path(path)?;
        Ok(self.sftp.create_dir(path).await?)
    }

    pub async fn rename(&self, from: &str, to: &str) -> Result<(), SftpError> {
        let from = validate_path(from)?;
        let to = validate_path(to)?;
        Ok(self.sftp.rename(from, to).await?)
    }

    /// Deletes a file, symlink or (recursively) a directory. Symlinks are never followed.
    pub async fn delete(&self, path: &str) -> Result<(), SftpError> {
        let path = validate_path(path)?;
        if matches!(path.trim_end_matches('/'), "" | "." | "..") {
            return Err(SftpError::BadRequest(format!("Refusing to delete {path}")));
        }
        self.delete_inner(path.to_owned(), 0).await
    }

    fn delete_inner(
        &self,
        path: String,
        depth: usize,
    ) -> futures::future::BoxFuture<'_, Result<(), SftpError>> {
        Box::pin(async move {
            let metadata = self.sftp.symlink_metadata(path.as_str()).await?;
            if metadata.file_type() != FileType::Dir {
                return Ok(self.sftp.remove_file(path).await?);
            }
            if depth >= MAX_DELETE_DEPTH {
                return Err(SftpError::BadRequest(format!(
                    "Directory tree too deep to delete: {path}"
                )));
            }
            let children: Vec<String> = self
                .sftp
                .read_dir(path.as_str())
                .await?
                .map(|entry| entry.file_name())
                .filter(|name| !is_pseudo_entry(name))
                .collect();
            for child in children {
                self.delete_inner(join_path(&path, &child), depth + 1)
                    .await?;
            }
            Ok(self.sftp.remove_dir(path).await?)
        })
    }

    async fn exists(&self, path: &str) -> Result<bool, SftpError> {
        match self.sftp.symlink_metadata(path).await {
            Ok(_) => Ok(true),
            Err(error) => match SftpError::from(error) {
                SftpError::NotFound(_) => Ok(false),
                error => Err(error),
            },
        }
    }

    /// Opens a regular file for streaming download; returns it with its size.
    pub async fn open_read(&self, path: &str) -> Result<(SftpFile, u64), SftpError> {
        let path = validate_path(path)?;
        let metadata = self.sftp.metadata(path).await?;
        if metadata.file_type() == FileType::Dir {
            return Err(SftpError::BadRequest(format!("{path} is a directory")));
        }
        let file = self.sftp.open(path).await?;
        // the size of the opened file, in case it changed in between
        let size = file
            .metadata()
            .await
            .ok()
            .and_then(|m| m.size)
            .or(metadata.size)
            .unwrap_or(0);
        Ok((file, size))
    }

    /// Resolves the selection of a zip download: every path must exist and be a file or
    /// directory. Selected symlinks are followed; links met while walking directories are
    /// not.
    pub async fn zip_selection(
        &self,
        paths: &[String],
        limits: ZipLimits,
    ) -> Result<Vec<ZipRoot>, SftpError> {
        if paths.is_empty() {
            return Err(SftpError::BadRequest("Nothing to download".into()));
        }
        if paths.len() > limits.max_entries {
            return Err(SftpError::BadRequest(format!(
                "Too many items selected (at most {})",
                limits.max_entries
            )));
        }
        let mut roots = Vec::new();
        for (path, name) in zip_entry_names(paths)? {
            let metadata = self.sftp.metadata(path.as_str()).await?;
            if !matches!(metadata.file_type(), FileType::Dir | FileType::File) {
                return Err(SftpError::BadRequest(format!(
                    "{path} is not a regular file or directory"
                )));
            }
            roots.push(ZipRoot {
                path,
                name,
                metadata,
            });
        }
        Ok(roots)
    }

    /// Records a per-item failure in `notes`, unless it means the channel is gone, which
    /// ends the download.
    fn note_failure(
        &self,
        notes: &mut ZipNotes,
        name: &str,
        error: SftpError,
    ) -> Result<(), SftpError> {
        match error {
            SftpError::NotFound(_) | SftpError::PermissionDenied(_) | SftpError::BadRequest(_)
                if self.is_alive() =>
            {
                notes.push(format!("{name}: {error}"));
                Ok(())
            }
            error => Err(error),
        }
    }

    /// Streams a zip archive of `roots` into `out`.
    ///
    /// Directories are walked without following symlinks; symlinks and special files
    /// inside them are left out. Items that can't be opened, and anything beyond
    /// `limits`, are listed in a [`ZIP_NOTES_NAME`] entry at the end. An error means the
    /// archive is incomplete (no central directory) and must not be presented as valid.
    pub async fn write_zip<W: AsyncWrite + Unpin>(
        &self,
        roots: Vec<ZipRoot>,
        out: W,
        limits: ZipLimits,
    ) -> Result<ZipSummary, SftpError> {
        let mut zip = ZipStreamWriter::new(out);
        let mut summary = ZipSummary::default();
        let mut notes = ZipNotes::default();
        let mut written_names = HashSet::new();
        let mut discovered = roots.len();
        let mut stack: Vec<ZipItem> = roots
            .into_iter()
            .rev()
            .map(|root| ZipItem {
                path: root.path,
                name: root.name,
                metadata: root.metadata,
                depth: 0,
            })
            .collect();

        while let Some(item) = stack.pop() {
            // `/` and a path inside it may both be selected
            if !item.name.is_empty() && !written_names.insert(item.name.clone()) {
                continue;
            }
            let meta = entry_meta(&item.metadata);
            if item.metadata.file_type() == FileType::File {
                let file = match self.sftp.open(item.path.as_str()).await {
                    Ok(file) => file,
                    Err(error) => {
                        self.note_failure(&mut notes, &item.name, error.into())?;
                        continue;
                    }
                };
                // the size of the opened file, in case it changed since the listing
                let size = file
                    .metadata()
                    .await
                    .ok()
                    .and_then(|m| m.size)
                    .or(item.metadata.size)
                    .unwrap_or(0);
                summary.file_bytes += zip
                    .add_file(&item.name, &meta, size, &mut file.take(size))
                    .await?;
                continue;
            }

            if !item.name.is_empty() {
                zip.add_dir(&item.name, &meta).await?;
            }
            if item.depth >= limits.max_depth {
                notes.push(format!(
                    "{}/: contents not included, nested deeper than {} levels",
                    item.name, limits.max_depth
                ));
                continue;
            }
            let listing = match self.sftp.read_dir(item.path.as_str()).await {
                Ok(listing) => listing,
                Err(error) => {
                    self.note_failure(&mut notes, &format!("{}/", item.name), error.into())?;
                    continue;
                }
            };
            let mut children: Vec<(String, Metadata)> = listing
                .filter(|entry| !is_pseudo_entry(&entry.file_name()))
                .map(|entry| (entry.file_name(), entry.metadata()))
                .filter(|(_, metadata)| {
                    matches!(metadata.file_type(), FileType::Dir | FileType::File)
                })
                .collect();
            children.sort_by(|a, b| a.0.cmp(&b.0));
            let room = limits.max_entries.saturating_sub(discovered);
            if children.len() > room {
                summary.truncated = true;
                children.truncate(room);
            }
            discovered += children.len();
            for (child, metadata) in children.into_iter().rev() {
                let name = archive_name_component(&child);
                stack.push(ZipItem {
                    path: join_path(&item.path, &child),
                    name: if item.name.is_empty() {
                        name
                    } else {
                        format!("{}/{name}", item.name)
                    },
                    metadata,
                    depth: item.depth + 1,
                });
            }
        }

        summary.entries = zip.entry_count();
        summary.skipped = notes.count;
        if summary.truncated {
            notes.push(format!(
                "The selection has more than {} items; the rest were not included",
                limits.max_entries
            ));
        }
        if notes.count > 0 {
            let text = notes.render();
            let meta = EntryMeta {
                mtime: OffsetDateTime::now_utc().unix_timestamp().try_into().ok(),
                mode: Some(0o644),
            };
            zip.add_file(
                ZIP_NOTES_NAME,
                &meta,
                text.len() as u64,
                &mut text.as_bytes(),
            )
            .await?;
        }
        zip.finish().await?;
        Ok(summary)
    }

    /// Streams `body` into a remote file, returning the number of bytes written.
    ///
    /// Without `overwrite`, an existing path is a conflict (checked up front and enforced
    /// with `O_EXCL`). A partially written file is removed on failure.
    pub async fn upload<R: AsyncRead + Unpin + Send>(
        &self,
        path: &str,
        body: &mut R,
        overwrite: bool,
    ) -> Result<u64, SftpError> {
        let path = validate_path(path)?;
        let conflict = || SftpError::AlreadyExists(format!("{path} already exists"));
        if let Ok(metadata) = self.sftp.metadata(path).await {
            if metadata.file_type() == FileType::Dir {
                return Err(SftpError::AlreadyExists(format!("{path} is a directory")));
            }
            if !overwrite {
                return Err(conflict());
            }
        }

        let flags = if overwrite {
            OpenFlags::CREATE | OpenFlags::TRUNCATE | OpenFlags::WRITE
        } else {
            OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE
        };
        let mut file = match self.sftp.open_with_flags(path, flags).await {
            Ok(file) => file,
            Err(error) => {
                let error = SftpError::from(error);
                // SFTPv3 has no "already exists" status; O_EXCL failures are generic
                if !overwrite
                    && matches!(error, SftpError::BadRequest(_))
                    && self.exists(path).await.unwrap_or(false)
                {
                    return Err(conflict());
                }
                return Err(error);
            }
        };

        let result = async {
            let written = tokio::io::copy(body, &mut file).await?;
            file.shutdown().await?;
            Ok::<_, std::io::Error>(written)
        }
        .await;

        match result {
            Ok(written) => Ok(written),
            Err(error) => {
                drop(file);
                let _ = self.sftp.remove_file(path).await;
                Err(error.into())
            }
        }
    }
}

impl Drop for SftpChannel {
    fn drop(&mut self) {
        self.alive.cancel();
    }
}

#[cfg(test)]
mod tests {
    use russh_sftp::protocol::Status;

    use super::*;

    fn status(code: StatusCode, message: &str) -> SftpClientError {
        SftpClientError::Status(Status {
            id: 1,
            status_code: code,
            error_message: message.into(),
            language_tag: "en".into(),
        })
    }

    #[test]
    fn maps_sftp_status_codes() {
        assert_eq!(
            SftpError::from(status(StatusCode::NoSuchFile, "nope")),
            SftpError::NotFound("nope".into())
        );
        assert_eq!(
            SftpError::from(status(StatusCode::PermissionDenied, "")),
            SftpError::PermissionDenied("Permission denied".into())
        );
        assert_eq!(
            SftpError::from(status(StatusCode::Failure, "Failure")),
            SftpError::BadRequest("Failure".into())
        );
        assert!(matches!(
            SftpError::from(status(StatusCode::ConnectionLost, "")),
            SftpError::Internal(_)
        ));
        assert!(matches!(
            SftpError::from(SftpClientError::Timeout),
            SftpError::Internal(_)
        ));
    }

    #[test]
    fn path_helpers() {
        assert_eq!(basename("/home/user/file.txt"), "file.txt");
        assert_eq!(basename("/home/user/dir/"), "dir");
        assert_eq!(basename("file"), "file");
        assert_eq!(basename("/"), "/");
        assert_eq!(basename("//"), "/");
        assert_eq!(basename(""), "");

        assert_eq!(join_path("/", "etc"), "/etc");
        assert_eq!(join_path("/home/user", "x"), "/home/user/x");
        assert_eq!(join_path("/home/user/", "x"), "/home/user/x");
        assert_eq!(join_path("", "x"), "x");

        assert!(validate_path("").is_err());
        assert!(validate_path("a\0b").is_err());
        assert_eq!(validate_path("/tmp"), Ok("/tmp"));

        assert!(is_pseudo_entry("."));
        assert!(is_pseudo_entry(".."));
        assert!(is_pseudo_entry("a/b"));
        assert!(!is_pseudo_entry(".bashrc"));
    }

    #[test]
    fn converts_metadata() {
        let mut metadata = Metadata::empty();
        metadata.size = Some(42);
        metadata.mtime = Some(1_700_000_000);
        metadata.permissions = Some(0o100_644);
        let entry = entry_from_metadata("a.txt".into(), &metadata);
        assert_eq!(entry.kind, SftpEntryKind::File);
        assert_eq!(entry.size, 42);
        assert_eq!(entry.permissions, Some(0o644));
        assert_eq!(
            entry.modified.map(OffsetDateTime::unix_timestamp),
            Some(1_700_000_000)
        );

        let mut metadata = Metadata::empty();
        metadata.permissions = Some(0o040_755);
        let entry = entry_from_metadata("d".into(), &metadata);
        assert_eq!(entry.kind, SftpEntryKind::Dir);
        assert_eq!(entry.modified, None);
    }

    #[test]
    fn sorts_directories_first() {
        let entry = |name: &str, kind| SftpEntry {
            name: name.into(),
            kind,
            size: 0,
            modified: None,
            permissions: None,
        };
        let mut entries = vec![
            entry("b", SftpEntryKind::File),
            entry("z", SftpEntryKind::Dir),
            entry("a", SftpEntryKind::Symlink),
            entry("c", SftpEntryKind::Dir),
        ];
        sort_entries(&mut entries);
        let names: Vec<_> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["c", "z", "a", "b"]);
    }

    #[tokio::test]
    async fn bridge_pumps_both_directions_and_ends_on_channel_close() {
        let (client_end, bridge_end) = tokio::io::duplex(1024);
        let (inbound_tx, inbound_rx) = mpsc::channel(4);
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel();
        let alive = CancellationToken::new();

        let bridge = tokio::spawn(run_bridge(
            bridge_end,
            inbound_rx,
            move |data| outbound_tx.send(data).is_ok(),
            alive.clone(),
        ));

        let (mut client_rd, mut client_wr) = tokio::io::split(client_end);

        // client → channel
        client_wr.write_all(b"request").await.unwrap();
        let mut sent = Vec::new();
        while sent.len() < 7 {
            sent.extend_from_slice(&outbound_rx.recv().await.unwrap());
        }
        assert_eq!(sent, b"request");

        // channel → client
        inbound_tx.send(Bytes::from_static(b"reply")).await.unwrap();
        let mut buf = [0u8; 5];
        client_rd.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"reply");

        // the channel closes: the bridge ends and the client sees EOF
        drop(inbound_tx);
        bridge.await.unwrap();
        assert!(alive.is_cancelled());
        let mut rest = Vec::new();
        assert_eq!(client_rd.read_to_end(&mut rest).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn bridge_ends_when_client_goes_away() {
        let (client_end, bridge_end) = tokio::io::duplex(1024);
        let (_inbound_tx, inbound_rx) = mpsc::channel::<Bytes>(4);
        let alive = CancellationToken::new();
        let bridge = tokio::spawn(run_bridge(bridge_end, inbound_rx, |_| true, alive.clone()));
        drop(client_end);
        bridge.await.unwrap();
        assert!(alive.is_cancelled());
    }

    const SFTP_SERVER: &str = "/usr/lib/openssh/sftp-server";

    /// An [`SftpChannel`] talking to a local OpenSSH `sftp-server` through [`run_bridge`],
    /// with the process's stdio standing in for the SSH channel.
    async fn local_sftp_channel(root: &std::path::Path) -> (SftpChannel, tokio::process::Child) {
        let mut child = tokio::process::Command::new(SFTP_SERVER)
            .arg("-d")
            .arg(root)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut stdout = child.stdout.take().unwrap();
        let mut stdin = child.stdin.take().unwrap();

        let (inbound_tx, inbound_rx) = mpsc::channel(SFTP_INBOUND_QUEUE_FOR_TESTS);
        tokio::spawn(async move {
            let mut buf = vec![0u8; 32 * 1024];
            loop {
                match stdout.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        if inbound_tx
                            .send(Bytes::copy_from_slice(&buf[..n]))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                }
            }
        });
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Bytes>();
        tokio::spawn(async move {
            while let Some(data) = outbound_rx.recv().await {
                if stdin.write_all(&data).await.is_err() {
                    break;
                }
            }
        });

        let (client_end, bridge_end) = tokio::io::duplex(BRIDGE_BUFFER);
        let alive = CancellationToken::new();
        tokio::spawn(run_bridge(
            bridge_end,
            inbound_rx,
            move |data| outbound_tx.send(data).is_ok(),
            alive.clone(),
        ));
        let sftp = SftpSession::new_with_config(client_end, SftpChannel::client_config())
            .await
            .unwrap();
        (SftpChannel::new(Uuid::new_v4(), sftp, alive), child)
    }

    const SFTP_INBOUND_QUEUE_FOR_TESTS: usize = 64;

    #[tokio::test]
    async fn operations_against_openssh_sftp_server() {
        if !std::path::Path::new(SFTP_SERVER).exists() {
            eprintln!("{SFTP_SERVER} not found, skipping");
            return;
        }
        let root = std::env::temp_dir().join(format!("warpgate-sftp-test-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let root_str = root.to_str().unwrap().to_owned();
        let (sftp, _child) = local_sftp_channel(&root).await;

        // empty path → start (home) directory, canonical
        let listing = sftp.list(None).await.unwrap();
        assert_eq!(listing.path, root_str);
        assert!(listing.entries.is_empty());

        // mkdir + upload
        let dir = join_path(&root_str, "dir");
        sftp.mkdir(&dir).await.unwrap();
        let file = join_path(&dir, "a.txt");
        let payload: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let written = sftp
            .upload(&file, &mut payload.as_slice(), false)
            .await
            .unwrap();
        assert_eq!(written, payload.len() as u64);
        assert_eq!(std::fs::read(root.join("dir/a.txt")).unwrap(), payload);

        // existing file without overwrite is a conflict; with overwrite it is replaced
        assert!(matches!(
            sftp.upload(&file, &mut &b"x"[..], false).await,
            Err(SftpError::AlreadyExists(_))
        ));
        sftp.upload(&file, &mut &b"short"[..], true).await.unwrap();
        assert_eq!(std::fs::read(root.join("dir/a.txt")).unwrap(), b"short");

        // stat + list
        let entry = sftp.stat(&file).await.unwrap();
        assert_eq!(entry.name, "a.txt");
        assert_eq!(entry.kind, SftpEntryKind::File);
        assert_eq!(entry.size, 5);
        assert!(entry.modified.is_some());
        let listing = sftp.list(Some(&root_str)).await.unwrap();
        assert_eq!(listing.entries.len(), 1);
        assert_eq!(listing.entries[0].name, "dir");
        assert_eq!(listing.entries[0].kind, SftpEntryKind::Dir);

        // download
        let (mut reader, size) = sftp.open_read(&file).await.unwrap();
        assert_eq!(size, 5);
        let mut contents = Vec::new();
        reader.read_to_end(&mut contents).await.unwrap();
        assert_eq!(contents, b"short");
        assert!(matches!(
            sftp.open_read(&dir).await,
            Err(SftpError::BadRequest(_))
        ));

        // rename, then recursive delete
        let renamed = join_path(&root_str, "renamed");
        sftp.rename(&dir, &renamed).await.unwrap();
        assert!(root.join("renamed/a.txt").exists());
        sftp.mkdir(&join_path(&renamed, "nested")).await.unwrap();
        sftp.delete(&renamed).await.unwrap();
        assert!(!root.join("renamed").exists());

        // error mapping
        assert!(matches!(
            sftp.stat(&join_path(&root_str, "missing")).await,
            Err(SftpError::NotFound(_))
        ));
        assert!(matches!(
            sftp.delete(&join_path(&root_str, "missing")).await,
            Err(SftpError::NotFound(_))
        ));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn derives_zip_entry_names() {
        let paths = |p: &[&str]| p.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let names = |p: &[&str]| {
            zip_entry_names(&paths(p))
                .unwrap()
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&["/home/u/dir"]), ["dir"]);
        assert_eq!(names(&["/home/u/a", "/home/u/b.txt/"]), ["a", "b.txt"]);
        assert_eq!(names(&["/home/u/a/x", "/home/u/b"]), ["a/x", "b"]);
        assert_eq!(names(&["/home/u/a", "/home/u//a"]), ["a"]);
        assert_eq!(names(&["/", "/etc"]), ["", "etc"]);
        assert_eq!(names(&["/home/u/back\\slash"]), ["back_slash"]);
        assert!(zip_entry_names(&paths(&["relative"])).is_err());
        assert!(zip_entry_names(&paths(&["/home/u/../x"])).is_err());
        assert!(zip_entry_names(&paths(&["/home/./x"])).is_err());

        assert_eq!(default_zip_name(&paths(&["/home/u/dir/"])), "dir");
        assert_eq!(default_zip_name(&paths(&["/"])), "root");
        assert_eq!(default_zip_name(&paths(&["/home/u/a", "/home/u/b"])), "u");
        assert_eq!(default_zip_name(&paths(&["/a", "/b"])), "download");
    }

    #[tokio::test]
    async fn zips_against_openssh_sftp_server() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        if !std::path::Path::new(SFTP_SERVER).exists() {
            eprintln!("{SFTP_SERVER} not found, skipping");
            return;
        }
        let root = std::env::temp_dir().join(format!("warpgate-sftp-zip-{}", Uuid::new_v4()));
        std::fs::create_dir_all(root.join("tree/sub/deeper")).unwrap();
        std::fs::create_dir_all(root.join("tree/empty")).unwrap();
        let root = root.canonicalize().unwrap();
        let big: Vec<u8> = (0..700_000u32).map(|i| (i % 253) as u8).collect();
        std::fs::write(root.join("tree/a.txt"), b"alpha").unwrap();
        std::fs::write(root.join("tree/sub/big.bin"), &big).unwrap();
        std::fs::write(root.join("tree/sub/deeper/c.txt"), b"gamma").unwrap();
        std::fs::set_permissions(
            root.join("tree/a.txt"),
            std::fs::Permissions::from_mode(0o751),
        )
        .unwrap();
        std::fs::write(root.join("outside.txt"), b"outside").unwrap();
        std::fs::write(root.join("single.txt"), b"single").unwrap();
        // links are never followed out of (or within) the tree
        symlink(root.join("outside.txt"), root.join("tree/link")).unwrap();
        symlink(&root, root.join("tree/loop")).unwrap();
        // a FIFO would block a reader forever
        let fifo = root.join("tree/fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let unreadable = root.join("tree/secret.txt");
        std::fs::write(&unreadable, b"secret").unwrap();
        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o000)).unwrap();
        let readable_as_root = std::fs::read(&unreadable).is_ok();

        let (sftp, _child) = local_sftp_channel(&root).await;
        let at = |rel: &str| root.join(rel).to_str().unwrap().to_owned();

        let zip = |paths: Vec<String>, limits: ZipLimits| {
            let sftp = &sftp;
            async move {
                let roots = sftp.zip_selection(&paths, limits).await?;
                let mut out = Vec::new();
                let summary = sftp.write_zip(roots, &mut out, limits).await?;
                Ok::<_, SftpError>((summary, crate::zip_stream::tests::read_archive(&out)))
            }
        };

        // a folder and a file next to it
        let (summary, entries) = zip(vec![at("tree"), at("single.txt")], ZipLimits::default())
            .await
            .unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.0.as_str()).collect();
        let mut expected = vec![
            "tree/",
            "tree/a.txt",
            "tree/empty/",
            "tree/sub/",
            "tree/sub/big.bin",
            "tree/sub/deeper/",
            "tree/sub/deeper/c.txt",
        ];
        if readable_as_root {
            expected.push("tree/secret.txt");
        }
        expected.push("single.txt");
        if !readable_as_root {
            expected.push(ZIP_NOTES_NAME);
        }
        assert_eq!(names, expected);
        let contents = |name: &str| {
            entries
                .iter()
                .find(|e| e.0 == name)
                .map(|e| e.1.clone())
                .unwrap()
        };
        assert_eq!(contents("tree/a.txt"), b"alpha");
        assert_eq!(contents("tree/sub/big.bin"), big);
        assert_eq!(contents("tree/sub/deeper/c.txt"), b"gamma");
        assert_eq!(contents("single.txt"), b"single");
        assert_eq!(
            entries.iter().find(|e| e.0 == "tree/a.txt").unwrap().2,
            Some(0o100_751)
        );
        assert!(!summary.truncated);
        assert_eq!(
            summary.file_bytes,
            5 + big.len() as u64 + 5 + 6 + if readable_as_root { 6 } else { 0 }
        );
        if !readable_as_root {
            assert_eq!(summary.skipped, 1);
            let notes = String::from_utf8(contents(ZIP_NOTES_NAME)).unwrap();
            assert!(notes.contains("tree/secret.txt"), "{notes}");
        }

        // limits: the walk stops and says so
        let (summary, entries) = zip(
            vec![at("tree/sub")],
            ZipLimits {
                max_entries: 2,
                max_depth: 64,
            },
        )
        .await
        .unwrap();
        assert!(summary.truncated);
        let names: Vec<_> = entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(names, ["sub/", "sub/big.bin", ZIP_NOTES_NAME]);

        let (_, entries) = zip(
            vec![at("tree/sub")],
            ZipLimits {
                max_entries: 100,
                max_depth: 1,
            },
        )
        .await
        .unwrap();
        let names: Vec<_> = entries.iter().map(|e| e.0.as_str()).collect();
        assert_eq!(
            names,
            ["sub/", "sub/big.bin", "sub/deeper/", ZIP_NOTES_NAME]
        );
        assert!(
            String::from_utf8(entries[3].1.clone())
                .unwrap()
                .contains("sub/deeper/: contents not included")
        );

        // the selection itself must exist
        assert!(matches!(
            zip(vec![at("missing")], ZipLimits::default()).await,
            Err(SftpError::NotFound(_))
        ));
        assert!(matches!(
            zip(vec![at("tree/fifo")], ZipLimits::default()).await,
            Err(SftpError::BadRequest(_))
        ));
        assert!(matches!(
            zip(vec![], ZipLimits::default()).await,
            Err(SftpError::BadRequest(_))
        ));

        std::fs::set_permissions(&unreadable, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}
