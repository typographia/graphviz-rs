//! The compressed svg device — C's `GVDEVICE_COMPRESSED_FORMAT` writer
//! (gvdevice.c:160-186, :182-250, :341-386) wrapped around the svg core.
//!
//! `-Tsvgz` is not a renderer: `gvrender_core_svg.c:823-840` registers it as a
//! *device* (`svgz:svg`) whose dependency is the svg render plugin, so the
//! bytes are the svg core's page run through a gzip container.  C builds that
//! container by hand rather than calling `gzopen`:
//!
//! * a fixed 10-byte header `1f 8b 08 00 00000000 00 <os>` — the mtime is
//!   zeroed, so the output is reproducible (gvdevice.c:42-44);
//! * `deflateInit2(z, Z_DEFAULT_COMPRESSION, Z_DEFLATED, -MAX_WBITS,
//!   MAX_MEM_LEVEL, Z_DEFAULT_STRATEGY)` — raw deflate, level 6, memLevel 8,
//!   no zlib wrapper (:170-180);
//! * the CRC-32 of the *uncompressed* stream and its length, little-endian,
//!   as the 8-byte trailer (:371-386).
//!
//! The stream is per *job*, and C finalizes a job per graph, so a two-graph
//! input is two concatenated gzip members (probed: `-Tsvgz` on a file with
//! two digraphs yields exactly two members, and `-o` takes only the first —
//! the second member lands on stdout, like every other format).
//!
//! # The 117-byte output buffer, and why large pages fail
//!
//! `gvwrite` (:189-192) sizes its deflate output buffer from
//! `deflateBound(z, len)` of the *largest single write*, and `gvwrite` is
//! called once per `gvputs`/`gvprintf`/`gvputc`.  Every data-dependent string
//! the svg core emits goes through the per-character XML escaper or a
//! per-number printer, so the longest single write is a fixed literal of 109
//! bytes and the buffer is `deflateBound(109) + 1 = 116 + 1 = 117` — probed
//! constant across the corpus, all ten engines, a 500-character label and a
//! 300-character URL.
//!
//! `gvdevice_finalize` (:341-370) then flushes the stream with that buffer in a
//! loop capped at 101 rounds:
//!
//! ```c
//! while ((ret = deflate (z, Z_FINISH)) == Z_OK && (cnt++ <= 100)) {
//!     gvwrite_no_z(job, df, (size_t)(z->next_out - df));
//!     z->next_out = df;
//!     z->avail_out = dfallocated;
//! }
//! if (ret != Z_STREAM_END) { errorfn("deflation finish problem %d cnt=%d"); exit(1); }
//! ```
//!
//! so a page whose remaining deflate output exceeds 101 × 117 = 11817 bytes is
//! truncated at exactly that offset and the run exits 1 with
//! `Error: deflation finish problem 0 cnt=102`.  That is not a corner case:
//! every corpus graph past ~12 KB of compressed page hits it (`NaN.gv`,
//! `polypoly.gv`, `arrows.gv`, `awilliams.gv`, and a 300-node graph).  The port
//! reproduces the cap, the truncation and the message.
//!
//! # Backend
//!
//! zlib's *container* and *accounting* are reproduced exactly; zlib's deflate
//! *body* is not, and no Rust encoder can make it so.  The reference calls
//! `deflateInit2` with `MAX_MEM_LEVEL`, which is 9, while flate2 hardcodes
//! memLevel 8 (ffi/c.rs's `mz_deflateInit2` call); memLevel decides
//! `lit_bufsize`, hence where blocks are cut, and a C probe of the same input
//! at 8 and 9 diverges at byte 5653 of a 7189-byte body while 9 matches the
//! reference exactly.  flate2's own backends cannot be asked for 9, and
//! miniz_oxide and zlib-rs each choose different matches even at the same
//! level.  So the port guarantees the header, the trailer and the decompressed
//! payload, and the sweep counts those legs as `REF_EQUIV`; only a build that
//! linked the C zlib could close the last gap.
//!
//! Chunking, by contrast, does not matter: zlib only emits a block when its
//! pending buffer fills or on `Z_FINISH`, and feeding the whole page at once
//! and feeding it in `gvwrite`-sized pieces produce the same stream (probed at
//! 1, 4, 16, 109 and one-shot chunk sizes: all five agree).
use std::io::{self, Write};

use flate2::{Compress, Compression, Crc, FlushCompress, Status};

/// `z_file_header` (gvdevice.c:42-44): magic, `Z_DEFLATED`, zero flags, zero
/// mtime, zero xflags, then `OS_CODE`.  zlib's `zutil.h` defines `OS_CODE` as
/// `0x0b` on Windows and `0x03` everywhere else, and gvdevice.c only supplies
/// a fallback, so the byte follows the build's platform.
const fn os_code() -> u8 {
    if cfg!(windows) { 0x0b } else { 0x03 }
}

fn header() -> [u8; 10] {
    [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, os_code()]
}

/// `dfallocated`: `deflateBound(109) + 1` (gvdevice.c:189-192).  See the
/// module comment for why the largest single write is 109 bytes.
const DFALLOCATED: usize = 117;

/// The rounds `gvdevice_finalize` allows before it gives up (:355).
const MAX_ROUNDS: u32 = 100;

/// The gzip member C writes for one job: header, raw deflate, CRC-32 + length.
///
/// Construction writes the header, because C writes it in
/// `gvdevice_initialize` — before the renderer has produced a byte, so a page
/// that draws nothing still leaves a complete empty member behind.
pub struct GzWriter<'a> {
    out: &'a mut dyn Write,
    z: Compress,
    crc: Crc,
    len: u64,
    buf: [u8; DFALLOCATED],
}

impl<'a> GzWriter<'a> {
    pub fn new(out: &'a mut dyn Write) -> io::Result<GzWriter<'a>> {
        out.write_all(&header())?;
        // Z_DEFAULT_COMPRESSION is level 6, MAX_MEM_LEVEL is 8 (flate2's
        // default memLevel), and `false` selects the raw deflate stream,
        // i.e. windowBits -MAX_WBITS.
        Ok(GzWriter {
            out,
            z: Compress::new(Compression::new(6), false),
            crc: Crc::new(),
            len: 0,
            buf: [0; DFALLOCATED],
        })
    }

    /// `gvwrite`'s deflate loop (:207-236): hand the encoder the next slice of
    /// input with a 117-byte output buffer, write whatever it produced, repeat
    /// until the slice is consumed.
    fn deflate_some(&mut self, input: &[u8]) -> io::Result<usize> {
        let before_in = self.z.total_in();
        let before_out = self.z.total_out();
        let status = self
            .z
            .compress(input, &mut self.buf, FlushCompress::None)
            .map_err(|e| io::Error::other(format!("deflation problem: {e}")))?;
        debug_assert_eq!(status, Status::Ok);
        let produced = (self.z.total_out() - before_out) as usize;
        if produced > 0 {
            self.out.write_all(&self.buf[..produced])?;
        }
        Ok((self.z.total_in() - before_in) as usize)
    }

    /// `gvdevice_finalize` (:341-386): flush under the 101-round cap, then
    /// append `crc` and `total_in` as two little-endian words.  A stream that
    /// does not finish inside the cap is truncated exactly where the loop
    /// stopped, and the caller reports C's `deflation finish problem`.
    pub fn finish(mut self) -> io::Result<()> {
        let mut cnt: u32 = 0;
        let mut done = false;
        loop {
            let before_out = self.z.total_out();
            let status = self
                .z
                .compress(&[], &mut self.buf, FlushCompress::Finish)
                .map_err(|e| io::Error::other(format!("deflation finish problem: {e}")))?;
            let produced = (self.z.total_out() - before_out) as usize;
            if status != Status::Ok {
                done = status == Status::StreamEnd;
                // the loop leaves the last chunk in the buffer; C writes it
                // after the loop (:366), and only on success
                if done {
                    self.out.write_all(&self.buf[..produced])?;
                }
                break;
            }
            let room = cnt <= MAX_ROUNDS;
            cnt += 1;
            if !room {
                break;
            }
            self.out.write_all(&self.buf[..produced])?;
        }
        if !done {
            return Err(io::Error::other(format!(
                "deflation finish problem 0 cnt={cnt}"
            )));
        }
        let mut trailer = [0u8; 8];
        trailer[..4].copy_from_slice(&self.crc.sum().to_le_bytes());
        trailer[4..].copy_from_slice(&(self.len as u32).to_le_bytes());
        self.out.write_all(&trailer)
    }
}

impl Write for GzWriter<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.crc.update(buf);
        self.len += buf.len() as u64;
        let mut pos = 0;
        while pos < buf.len() {
            pos += self.deflate_some(&buf[pos..])?;
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}
