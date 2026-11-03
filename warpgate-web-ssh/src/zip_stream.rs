//! A minimal streaming ZIP writer.
//!
//! Entries are written front to back without seeking: file entries carry a data
//! descriptor after their (DEFLATE-compressed) data, and the central directory is
//! written by [`ZipStreamWriter::finish`]. Only the central directory records stay in
//! memory (a few dozen bytes per entry); file data is compressed chunk by chunk, with the
//! CPU work moved off the async runtime via `spawn_blocking`.
//!
//! Zip64 is used where needed: for files whose size may exceed 4 GiB (decided up front
//! from the size hint, since the local header must announce it), for entries starting
//! past 4 GiB into the archive, and for the end-of-central-directory record of large
//! archives.

use std::io;

use bytes::{Bytes, BytesMut};
use flate2::{Compress, Compression, Crc, FlushCompress, Status};
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const LOCAL_FILE_HEADER_SIG: u32 = 0x0403_4b50;
const DATA_DESCRIPTOR_SIG: u32 = 0x0807_4b50;
const CENTRAL_DIRECTORY_SIG: u32 = 0x0201_4b50;
const ZIP64_EOCD_SIG: u32 = 0x0606_4b50;
const ZIP64_EOCD_LOCATOR_SIG: u32 = 0x0706_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;

/// Bit 3: sizes and CRC follow the data in a data descriptor.
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
/// Bit 11: names are UTF-8.
const FLAG_UTF8: u16 = 1 << 11;

const METHOD_STORE: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

const VERSION_DEFAULT: u16 = 20;
const VERSION_ZIP64: u16 = 45;
/// "Version made by": UNIX (upper byte), so readers apply the mode bits in the external
/// attributes.
const MADE_BY: u16 = (3 << 8) | VERSION_ZIP64;

const EXTRA_ZIP64: u16 = 0x0001;
const EXTRA_EXTENDED_TIMESTAMP: u16 = 0x5455;

const MAX_U16: u64 = 0xFFFF;
const MAX_U32: u64 = 0xFFFF_FFFF;
/// Files at least this large get Zip64 local headers: DEFLATE output can be slightly
/// larger than its input, so leave headroom below the 4 GiB limit.
const ZIP64_SIZE_THRESHOLD: u64 = 0xF000_0000;

/// Uncompressed bytes handed to the compressor at once.
const CHUNK_SIZE: usize = 256 * 1024;

const S_IFREG: u32 = 0o100_000;
const S_IFDIR: u32 = 0o040_000;
const MSDOS_DIR_ATTR: u32 = 0x10;

/// Attributes of an archive entry.
#[derive(Debug, Clone, Default)]
pub struct EntryMeta {
    /// Modification time (UNIX seconds)
    pub mtime: Option<u32>,
    /// Permission bits (`0o7777`)
    pub mode: Option<u32>,
}

struct CentralRecord {
    name: Vec<u8>,
    flags: u16,
    method: u16,
    dos_time: u16,
    dos_date: u16,
    crc: u32,
    compressed: u64,
    uncompressed: u64,
    offset: u64,
    external_attrs: u32,
    mtime: Option<u32>,
}

pub struct ZipStreamWriter<W> {
    out: W,
    offset: u64,
    records: Vec<CentralRecord>,
    level: Compression,
    /// Use Zip64 records even when not needed (tests).
    force_zip64: bool,
}

impl<W: AsyncWrite + Unpin> ZipStreamWriter<W> {
    pub fn new(out: W) -> Self {
        Self {
            out,
            offset: 0,
            records: Vec::new(),
            // Archives are built on the fly for interactive downloads: favour throughput.
            level: Compression::fast(),
            force_zip64: false,
        }
    }

    /// Bytes written so far.
    pub const fn bytes_written(&self) -> u64 {
        self.offset
    }

    pub const fn entry_count(&self) -> usize {
        self.records.len()
    }

    async fn write(&mut self, data: &[u8]) -> io::Result<()> {
        self.out.write_all(data).await?;
        self.offset += data.len() as u64;
        Ok(())
    }

    /// Adds a directory entry; a trailing `/` is appended to `name` if missing.
    pub async fn add_dir(&mut self, name: &str, meta: &EntryMeta) -> io::Result<()> {
        let mut name = name.to_owned();
        if !name.ends_with('/') {
            name.push('/');
        }
        let mode = meta.mode.unwrap_or(0o755) & 0o7777;
        let record = CentralRecord {
            name: name.into_bytes(),
            flags: FLAG_UTF8,
            method: METHOD_STORE,
            dos_time: 0,
            dos_date: 0,
            crc: 0,
            compressed: 0,
            uncompressed: 0,
            offset: self.offset,
            external_attrs: ((S_IFDIR | mode) << 16) | MSDOS_DIR_ATTR,
            mtime: meta.mtime,
        };
        self.write_local_header(record, false).await
    }

    /// Adds a file entry, streaming and compressing everything `reader` yields.
    ///
    /// `size_hint` is the expected size; it only decides whether the entry needs Zip64
    /// headers, so the reader must not yield (much) more than that — wrap it in
    /// [`AsyncReadExt::take`]. Returns the number of uncompressed bytes stored.
    pub async fn add_file<R: AsyncRead + Unpin>(
        &mut self,
        name: &str,
        meta: &EntryMeta,
        size_hint: u64,
        reader: &mut R,
    ) -> io::Result<u64> {
        let zip64 = size_hint >= ZIP64_SIZE_THRESHOLD || self.force_zip64;
        let mode = meta.mode.unwrap_or(0o644) & 0o7777;
        let mut record = CentralRecord {
            name: name.as_bytes().to_vec(),
            flags: FLAG_UTF8 | FLAG_DATA_DESCRIPTOR,
            method: METHOD_DEFLATE,
            dos_time: 0,
            dos_date: 0,
            crc: 0,
            compressed: 0,
            uncompressed: 0,
            offset: self.offset,
            external_attrs: (S_IFREG | mode) << 16,
            mtime: meta.mtime,
        };
        // the local header is written before the data, so the record's sizes are still 0
        let local = CentralRecord {
            name: record.name.clone(),
            ..record
        };
        self.write_local_header(local, zip64).await?;

        let mut crc = Crc::new();
        let mut compress = Compress::new(self.level, false);
        let mut buf = BytesMut::with_capacity(CHUNK_SIZE);
        let mut uncompressed = 0u64;
        let mut compressed = 0u64;
        loop {
            buf.clear();
            while buf.len() < CHUNK_SIZE {
                buf.reserve(CHUNK_SIZE - buf.len());
                if reader.read_buf(&mut buf).await? == 0 {
                    break;
                }
            }
            let finish = buf.len() < CHUNK_SIZE;
            let chunk = buf.split().freeze();
            crc.update(&chunk);
            uncompressed += chunk.len() as u64;
            let (state, output) = deflate_chunk(compress, chunk, finish).await?;
            compress = state;
            compressed += output.len() as u64;
            self.write(&output).await?;
            if finish {
                break;
            }
        }

        if !zip64 && (compressed > MAX_U32 || uncompressed > MAX_U32) {
            return Err(io::Error::other(format!(
                "{name} grew past 4 GiB while being archived"
            )));
        }

        record.crc = crc.sum();
        record.compressed = compressed;
        record.uncompressed = uncompressed;
        let mut descriptor = Vec::with_capacity(24);
        put_u32(&mut descriptor, DATA_DESCRIPTOR_SIG);
        put_u32(&mut descriptor, record.crc);
        if zip64 {
            put_u64(&mut descriptor, compressed);
            put_u64(&mut descriptor, uncompressed);
        } else {
            put_u32(&mut descriptor, compressed as u32);
            put_u32(&mut descriptor, uncompressed as u32);
        }
        self.write(&descriptor).await?;
        self.records.push(record);
        Ok(uncompressed)
    }

    async fn write_local_header(
        &mut self,
        mut record: CentralRecord,
        zip64: bool,
    ) -> io::Result<()> {
        let (dos_time, dos_date) = dos_datetime(record.mtime);
        record.dos_time = dos_time;
        record.dos_date = dos_date;

        let mut extra = Vec::new();
        if zip64 {
            // sizes follow in the data descriptor; the local header's copies are zero
            put_u16(&mut extra, EXTRA_ZIP64);
            put_u16(&mut extra, 16);
            put_u64(&mut extra, 0);
            put_u64(&mut extra, 0);
        }
        if let Some(mtime) = record.mtime {
            put_extended_timestamp(&mut extra, mtime);
        }

        let mut header = Vec::with_capacity(30 + record.name.len() + extra.len());
        put_u32(&mut header, LOCAL_FILE_HEADER_SIG);
        put_u16(
            &mut header,
            if zip64 {
                VERSION_ZIP64
            } else {
                VERSION_DEFAULT
            },
        );
        put_u16(&mut header, record.flags);
        put_u16(&mut header, record.method);
        put_u16(&mut header, record.dos_time);
        put_u16(&mut header, record.dos_date);
        put_u32(&mut header, record.crc);
        let size = if zip64 { MAX_U32 as u32 } else { 0 };
        put_u32(&mut header, size);
        put_u32(&mut header, size);
        put_u16(&mut header, len_u16(record.name.len())?);
        put_u16(&mut header, len_u16(extra.len())?);
        header.extend_from_slice(&record.name);
        header.extend_from_slice(&extra);
        self.write(&header).await?;

        if record.flags & FLAG_DATA_DESCRIPTOR == 0 {
            // complete as written (directories)
            self.records.push(record);
        }
        Ok(())
    }

    /// Writes the central directory and returns the underlying writer, flushed.
    pub async fn finish(mut self) -> io::Result<W> {
        let cd_offset = self.offset;
        let records = std::mem::take(&mut self.records);
        for record in &records {
            let mut extra = Vec::new();
            let mut zip64 = Vec::new();
            let uncompressed = clamp_u32(record.uncompressed, &mut zip64);
            let compressed = clamp_u32(record.compressed, &mut zip64);
            let offset = clamp_u32(record.offset, &mut zip64);
            if !zip64.is_empty() {
                put_u16(&mut extra, EXTRA_ZIP64);
                put_u16(&mut extra, len_u16(zip64.len())?);
                extra.extend_from_slice(&zip64);
            }
            if let Some(mtime) = record.mtime {
                put_extended_timestamp(&mut extra, mtime);
            }

            let mut header = Vec::with_capacity(46 + record.name.len() + extra.len());
            put_u32(&mut header, CENTRAL_DIRECTORY_SIG);
            put_u16(&mut header, MADE_BY);
            put_u16(
                &mut header,
                if zip64.is_empty() && record.flags & FLAG_DATA_DESCRIPTOR == 0 {
                    VERSION_DEFAULT
                } else {
                    // a file entry may have used a Zip64 local header
                    VERSION_ZIP64
                },
            );
            put_u16(&mut header, record.flags);
            put_u16(&mut header, record.method);
            put_u16(&mut header, record.dos_time);
            put_u16(&mut header, record.dos_date);
            put_u32(&mut header, record.crc);
            put_u32(&mut header, compressed);
            put_u32(&mut header, uncompressed);
            put_u16(&mut header, len_u16(record.name.len())?);
            put_u16(&mut header, len_u16(extra.len())?);
            put_u16(&mut header, 0); // comment length
            put_u16(&mut header, 0); // disk number start
            put_u16(&mut header, 0); // internal attributes
            put_u32(&mut header, record.external_attrs);
            put_u32(&mut header, offset);
            header.extend_from_slice(&record.name);
            header.extend_from_slice(&extra);
            self.write(&header).await?;
        }
        let cd_size = self.offset - cd_offset;
        let count = records.len() as u64;

        let needs_zip64 =
            count >= MAX_U16 || cd_size >= MAX_U32 || cd_offset >= MAX_U32 || self.force_zip64;
        let mut tail = Vec::with_capacity(98);
        if needs_zip64 {
            let zip64_eocd_offset = self.offset;
            put_u32(&mut tail, ZIP64_EOCD_SIG);
            put_u64(&mut tail, 44); // size of the remaining record
            put_u16(&mut tail, MADE_BY);
            put_u16(&mut tail, VERSION_ZIP64);
            put_u32(&mut tail, 0); // this disk
            put_u32(&mut tail, 0); // disk with the central directory
            put_u64(&mut tail, count);
            put_u64(&mut tail, count);
            put_u64(&mut tail, cd_size);
            put_u64(&mut tail, cd_offset);

            put_u32(&mut tail, ZIP64_EOCD_LOCATOR_SIG);
            put_u32(&mut tail, 0); // disk with the zip64 EOCD
            put_u64(&mut tail, zip64_eocd_offset);
            put_u32(&mut tail, 1); // total disks
        }
        let count16 = if needs_zip64 {
            MAX_U16 as u16
        } else {
            count as u16
        };
        put_u32(&mut tail, EOCD_SIG);
        put_u16(&mut tail, 0); // this disk
        put_u16(&mut tail, 0); // disk with the central directory
        put_u16(&mut tail, count16);
        put_u16(&mut tail, count16);
        put_u32(
            &mut tail,
            if needs_zip64 {
                MAX_U32 as u32
            } else {
                cd_size as u32
            },
        );
        put_u32(
            &mut tail,
            if needs_zip64 {
                MAX_U32 as u32
            } else {
                cd_offset as u32
            },
        );
        put_u16(&mut tail, 0); // comment length
        self.write(&tail).await?;
        self.out.flush().await?;
        Ok(self.out)
    }
}

/// Compresses `input` on the blocking pool, returning the compressor state for the next
/// chunk. With `finish`, the stream is terminated.
async fn deflate_chunk(
    mut compress: Compress,
    input: Bytes,
    finish: bool,
) -> io::Result<(Compress, Vec<u8>)> {
    tokio::task::spawn_blocking(move || {
        let flush = if finish {
            FlushCompress::Finish
        } else {
            FlushCompress::None
        };
        let mut output = Vec::with_capacity(input.len() / 2 + 1024);
        let mut consumed = 0usize;
        loop {
            if output.capacity() - output.len() < 1024 {
                output.reserve(64 * 1024);
            }
            let before = compress.total_in();
            let status = compress
                .compress_vec(&input[consumed..], &mut output, flush)
                .map_err(io::Error::other)?;
            consumed += (compress.total_in() - before) as usize;
            let done = if finish {
                status == Status::StreamEnd
            } else {
                // all input taken and the compressor stopped short of filling the output
                consumed == input.len() && output.len() < output.capacity()
            };
            if done {
                break;
            }
        }
        Ok((compress, output))
    })
    .await
    .map_err(io::Error::other)?
}

/// Sets the Zip64 extra field's copy of `value` aside if it doesn't fit the 32-bit
/// field, returning what goes into that field.
fn clamp_u32(value: u64, zip64: &mut Vec<u8>) -> u32 {
    if value >= MAX_U32 {
        put_u64(zip64, value);
        MAX_U32 as u32
    } else {
        value as u32
    }
}

fn put_extended_timestamp(extra: &mut Vec<u8>, mtime: u32) {
    put_u16(extra, EXTRA_EXTENDED_TIMESTAMP);
    put_u16(extra, 5);
    extra.push(1); // mtime present
    put_u32(extra, mtime);
}

/// MS-DOS time and date (UTC, clamped to the format's 1980–2107 range).
fn dos_datetime(mtime: Option<u32>) -> (u16, u16) {
    let Some(datetime) = mtime.and_then(|t| OffsetDateTime::from_unix_timestamp(t.into()).ok())
    else {
        // 1980-01-01 00:00
        return (0, (1 << 5) | 1);
    };
    let year = datetime.year().clamp(1980, 2107);
    if year != datetime.year() {
        return if year == 1980 {
            (0, (1 << 5) | 1)
        } else {
            ((23 << 11) | (59 << 5) | 29, (127 << 9) | (12 << 5) | 31)
        };
    }
    let time = (u16::from(datetime.hour()) << 11)
        | (u16::from(datetime.minute()) << 5)
        | (u16::from(datetime.second()) / 2);
    let date = (((year - 1980) as u16) << 9)
        | (u16::from(u8::from(datetime.month())) << 5)
        | u16::from(datetime.day());
    (time, date)
}

fn len_u16(len: usize) -> io::Result<u16> {
    u16::try_from(len).map_err(|_| io::Error::other("ZIP header field too long"))
}

fn put_u16(buf: &mut Vec<u8>, value: u16) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u32(buf: &mut Vec<u8>, value: u32) {
    buf.extend_from_slice(&value.to_le_bytes());
}

fn put_u64(buf: &mut Vec<u8>, value: u64) {
    buf.extend_from_slice(&value.to_le_bytes());
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::{Cursor, Read};

    use super::*;

    /// Reads an archive back: `(name, contents, unix mode)` per entry, in order.
    pub(crate) fn read_archive(data: &[u8]) -> Vec<(String, Vec<u8>, Option<u32>)> {
        let mut archive = zip::ZipArchive::new(Cursor::new(data)).unwrap();
        (0..archive.len())
            .map(|i| {
                let mut file = archive.by_index(i).unwrap();
                let mut contents = Vec::new();
                file.read_to_end(&mut contents).unwrap();
                (file.name().to_owned(), contents, file.unix_mode())
            })
            .collect()
    }

    fn payload(len: usize) -> Vec<u8> {
        // compressible but not trivially so
        (0..len)
            .map(|i| (((i * 7) % 251) ^ (i >> 10)) as u8)
            .collect()
    }

    async fn build(force_zip64: bool) -> Vec<u8> {
        let mut writer = ZipStreamWriter::new(Vec::new());
        writer.force_zip64 = force_zip64;
        let meta = EntryMeta {
            mtime: Some(1_700_000_000),
            mode: Some(0o750),
        };
        writer.add_dir("dir", &meta).await.unwrap();
        let big = payload(CHUNK_SIZE * 2 + 123);
        let stored = writer
            .add_file(
                "dir/big.bin",
                &EntryMeta::default(),
                big.len() as u64,
                &mut big.as_slice(),
            )
            .await
            .unwrap();
        assert_eq!(stored, big.len() as u64);
        writer
            .add_file("empty", &meta, 0, &mut &b""[..])
            .await
            .unwrap();
        writer
            .add_file("ünïcode.txt", &meta, 5, &mut &b"hello"[..])
            .await
            .unwrap();
        assert_eq!(writer.entry_count(), 4);
        writer.finish().await.unwrap()
    }

    #[tokio::test]
    async fn writes_readable_archives() {
        for force_zip64 in [false, true] {
            let data = build(force_zip64).await;
            let entries = read_archive(&data);
            let names: Vec<_> = entries.iter().map(|e| e.0.as_str()).collect();
            assert_eq!(names, ["dir/", "dir/big.bin", "empty", "ünïcode.txt"]);
            assert_eq!(entries[0].2, Some(S_IFDIR | 0o750));
            assert_eq!(entries[1].1, payload(CHUNK_SIZE * 2 + 123));
            assert_eq!(entries[1].2, Some(S_IFREG | 0o644));
            assert!(entries[2].1.is_empty());
            assert_eq!(entries[3].1, b"hello");
            assert_eq!(entries[3].2, Some(S_IFREG | 0o750));
            // the payload compresses
            assert!(data.len() < CHUNK_SIZE * 2);
        }
    }

    #[tokio::test]
    async fn uses_zip64_records_only_when_needed() {
        let has = |data: &[u8], sig: u32| data.windows(4).any(|w| w == sig.to_le_bytes());
        let plain = build(false).await;
        assert!(!has(&plain, ZIP64_EOCD_SIG));
        let zip64 = build(true).await;
        assert!(has(&zip64, ZIP64_EOCD_SIG));
        assert!(has(&zip64, ZIP64_EOCD_LOCATOR_SIG));
    }

    #[test]
    fn converts_dos_datetime() {
        // 2023-11-14 22:13:20 UTC
        let (time, date) = dos_datetime(Some(1_700_000_000));
        assert_eq!(time, (22 << 11) | (13 << 5) | 10);
        assert_eq!(date, ((2023 - 1980) << 9) | (11 << 5) | 14);
        assert_eq!(dos_datetime(None), (0, (1 << 5) | 1));
        assert_eq!(dos_datetime(Some(0)), (0, (1 << 5) | 1));
    }
}
