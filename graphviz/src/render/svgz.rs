//! The compressed svg device — C's `GVDEVICE_COMPRESSED_FORMAT` writer
use flate2::{Compress, Compression, Crc, FlushCompress, Status};
use std::io::{self, Write};
const fn os_code() -> u8 {
    if cfg!(windows) { 0x0b } else { 0x03 }
}
fn header() -> [u8; 10] {
    [0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, os_code()]
}
const DFALLOCATED: usize = 117;
const MAX_ROUNDS: u32 = 100;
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
        Ok(GzWriter {
            out,
            z: Compress::new(Compression::new(6), false),
            crc: Crc::new(),
            len: 0,
            buf: [0; DFALLOCATED],
        })
    }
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
