//! SFTP over a web SSH session.
//!
//! The SFTP subsystem runs on a regular session channel of the session's [`RemoteClient`]
//! connection. That channel's output arrives through the shared event stream
//! (`RCEvent::Output`), so it is routed here instead of to the WebSocket, and fed to a
//! [`russh_sftp`] client through an in-memory duplex pipe (see [`run_bridge`]).
//!
//! [`RemoteClient`]: warpgate_protocol_ssh::RemoteClient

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

/// Recursion limit for recursive deletes, a guard against pathological trees.
const MAX_DELETE_DEPTH: usize = 64;
/// Buffer size of each direction of the in-memory pipe between the SSH channel and the
/// SFTP client.
pub(crate) const BRIDGE_BUFFER: usize = 256 * 1024;
const REQUEST_TIMEOUT_SECS: u64 = 30;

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
}
