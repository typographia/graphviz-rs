//! Paged container layout: code pages vs. string/resource pages.
//!
//! The flat chunk container (`ir::encode_container`) is split into fixed-size
//! pages (16 KiB / 32 KiB / 64 KiB).  Pages that overlap the interned symbol
//! blob are classified as [`PageKind::Resources`]; every other page is
//! [`PageKind::Code`].  Resource pages are stored after code pages and the
//! page table keeps each page's original offset, so reassembly is exact.
//!
//! 16 KiB is the default: Apple Silicon uses 16 KiB VM pages, so a 16 KiB
//! mapping keeps a string lookup from pulling a 64 KiB page into cache/VM.
//! Larger pages reduce table entries for very large module blobs; the page
//! size is explicit in the header, never inferred at read time.

use crate::ir::ChunkError;

const PAGE_MAGIC: [u8; 4] = *b"DRPG";
const PAGE_VERSION: u16 = 1;
const HEADER_LEN: usize = 32;
const ENTRY_LEN: usize = 20;
const CONTAINER_MAGIC: [u8; 4] = *b"DRCN";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PageSize {
    #[default]
    P16K,
    P32K,
    P64K,
}

impl PageSize {
    pub const ALL: [PageSize; 3] = [PageSize::P16K, PageSize::P32K, PageSize::P64K];

    pub fn bytes(self) -> usize {
        match self {
            PageSize::P16K => 16 * 1024,
            PageSize::P32K => 32 * 1024,
            PageSize::P64K => 64 * 1024,
        }
    }

    pub fn from_bytes(bytes: usize) -> Option<PageSize> {
        match bytes {
            16384 => Some(PageSize::P16K),
            32768 => Some(PageSize::P32K),
            65536 => Some(PageSize::P64K),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            PageSize::P16K => "16k",
            PageSize::P32K => "32k",
            PageSize::P64K => "64k",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum PageKind {
    Code = 1,
    Resources = 2,
}

impl PageKind {
    fn from_u8(value: u8) -> Result<PageKind, ChunkError> {
        match value {
            1 => Ok(PageKind::Code),
            2 => Ok(PageKind::Resources),
            _ => Err(ChunkError::BadColumnBlock),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageEntry {
    pub kind: PageKind,
    pub page_index: u32,
    pub stored_offset: u32,
    pub len: u32,
    pub original_offset: u32,
}

#[derive(Clone, Debug)]
pub struct PagedContainer {
    page_size: PageSize,
    entries: Vec<PageEntry>,
    bytes: Vec<u8>,
    total_len: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PageError {
    TooShort,
    BadMagic,
    UnsupportedVersion(u16),
    BadPageSize(u32),
    BadTable,
}

impl std::fmt::Display for PageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PageError::TooShort => write!(f, "paged container is shorter than its header"),
            PageError::BadMagic => write!(f, "paged container magic mismatch"),
            PageError::UnsupportedVersion(v) => {
                write!(f, "unsupported paged container version {v}")
            }
            PageError::BadPageSize(v) => write!(f, "unsupported page size {v}"),
            PageError::BadTable => write!(f, "malformed page table"),
        }
    }
}

impl std::error::Error for PageError {}

impl From<ChunkError> for PageError {
    fn from(_: ChunkError) -> Self {
        PageError::BadTable
    }
}

/// Encode `container` bytes into paged form.  The symbol blob range is read
/// from the flat container header (`strings_offset..chunks_offset`); when the
/// input is not a flat chunk container every page is code.
pub fn encode_paged(container: &[u8], page_size: PageSize) -> Result<PagedContainer, PageError> {
    let (resource_start, resource_end) =
        if container.len() >= 28 && container[0..4] == CONTAINER_MAGIC {
            let strings =
                u32::from_le_bytes([container[20], container[21], container[22], container[23]])
                    as usize;
            let chunks =
                u32::from_le_bytes([container[24], container[25], container[26], container[27]])
                    as usize;
            if strings <= chunks && chunks <= container.len() {
                (strings, chunks)
            } else {
                (0, 0)
            }
        } else {
            (0, 0)
        };
    let page_bytes = page_size.bytes();
    let page_count = container.len().div_ceil(page_bytes).max(1);
    let has_resources = resource_end > resource_start;
    let mut entries = Vec::with_capacity(page_count);
    let mut code_pages = Vec::new();
    let mut resource_pages = Vec::new();
    for index in 0..page_count {
        let start = index * page_bytes;
        let end = (start + page_bytes).min(container.len());
        let is_resource = has_resources && start < resource_end && end > resource_start;
        let page = &container[start..end];
        if is_resource {
            resource_pages.push((index, start, page));
        } else {
            code_pages.push((index, start, page));
        }
    }
    let code_bytes: usize = code_pages.iter().map(|(_, _, page)| page.len()).sum();
    let resource_bytes: usize = resource_pages.iter().map(|(_, _, page)| page.len()).sum();
    let pages_start = HEADER_LEN + page_count * ENTRY_LEN;
    let mut stored_cursor = pages_start;
    for (index, original_offset, page) in &code_pages {
        entries.push(PageEntry {
            kind: PageKind::Code,
            page_index: *index as u32,
            stored_offset: stored_cursor as u32,
            len: page.len() as u32,
            original_offset: *original_offset as u32,
        });
        stored_cursor += page.len();
    }
    for (index, original_offset, page) in &resource_pages {
        entries.push(PageEntry {
            kind: PageKind::Resources,
            page_index: *index as u32,
            stored_offset: stored_cursor as u32,
            len: page.len() as u32,
            original_offset: *original_offset as u32,
        });
        stored_cursor += page.len();
    }
    let total_len = stored_cursor;
    let mut bytes = Vec::with_capacity(total_len);
    bytes.extend_from_slice(&PAGE_MAGIC);
    bytes.extend_from_slice(&PAGE_VERSION.to_le_bytes());
    bytes.push(1);
    bytes.push(0);
    bytes.extend_from_slice(&(page_bytes as u32).to_le_bytes());
    bytes.extend_from_slice(&(page_count as u32).to_le_bytes());
    bytes.extend_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    bytes.extend_from_slice(&(container.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&(code_bytes as u32).to_le_bytes());
    bytes.extend_from_slice(&(resource_bytes as u32).to_le_bytes());
    debug_assert_eq!(bytes.len(), HEADER_LEN);
    for entry in &entries {
        bytes.push(entry.kind as u8);
        bytes.extend_from_slice(&[0, 0, 0]);
        bytes.extend_from_slice(&entry.page_index.to_le_bytes());
        bytes.extend_from_slice(&entry.stored_offset.to_le_bytes());
        bytes.extend_from_slice(&entry.len.to_le_bytes());
        bytes.extend_from_slice(&entry.original_offset.to_le_bytes());
    }
    debug_assert_eq!(bytes.len(), pages_start);
    for (_, _, page) in &code_pages {
        bytes.extend_from_slice(page);
    }
    for (_, _, page) in &resource_pages {
        bytes.extend_from_slice(page);
    }
    Ok(PagedContainer {
        page_size,
        entries,
        bytes,
        total_len: container.len(),
    })
}

impl PagedContainer {
    pub fn from_bytes(bytes: &[u8]) -> Result<PagedContainer, PageError> {
        if bytes.len() < HEADER_LEN {
            return Err(PageError::TooShort);
        }
        if bytes[0..4] != PAGE_MAGIC {
            return Err(PageError::BadMagic);
        }
        let version = u16::from_le_bytes([bytes[4], bytes[5]]);
        if version != PAGE_VERSION {
            return Err(PageError::UnsupportedVersion(version));
        }
        let page_bytes = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        let page_size =
            PageSize::from_bytes(page_bytes as usize).ok_or(PageError::BadPageSize(page_bytes))?;
        let page_count = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        let total_len = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]) as usize;
        let table_end = HEADER_LEN + page_count * ENTRY_LEN;
        if table_end > bytes.len() {
            return Err(PageError::BadTable);
        }
        let mut entries = Vec::with_capacity(page_count);
        for index in 0..page_count {
            let base = HEADER_LEN + index * ENTRY_LEN;
            let kind = PageKind::from_u8(bytes[base])?;
            let page_index = u32::from_le_bytes([
                bytes[base + 4],
                bytes[base + 5],
                bytes[base + 6],
                bytes[base + 7],
            ]);
            let stored_offset = u32::from_le_bytes([
                bytes[base + 8],
                bytes[base + 9],
                bytes[base + 10],
                bytes[base + 11],
            ]);
            let len = u32::from_le_bytes([
                bytes[base + 12],
                bytes[base + 13],
                bytes[base + 14],
                bytes[base + 15],
            ]);
            let original_offset = u32::from_le_bytes([
                bytes[base + 16],
                bytes[base + 17],
                bytes[base + 18],
                bytes[base + 19],
            ]);
            let stored_end = stored_offset as usize + len as usize;
            if stored_end > bytes.len() {
                return Err(PageError::BadTable);
            }
            entries.push(PageEntry {
                kind,
                page_index,
                stored_offset,
                len,
                original_offset,
            });
        }
        Ok(PagedContainer {
            page_size,
            entries,
            bytes: bytes.to_vec(),
            total_len,
        })
    }

    pub fn page_size(&self) -> PageSize {
        self.page_size
    }

    pub fn entries(&self) -> &[PageEntry] {
        &self.entries
    }

    pub fn page_count(&self) -> usize {
        self.entries.len()
    }

    pub fn resource_pages(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.kind == PageKind::Resources)
            .count()
    }

    pub fn code_pages(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.kind == PageKind::Code)
            .count()
    }

    pub fn total_len(&self) -> usize {
        self.total_len
    }

    pub fn byte_len(&self) -> usize {
        self.bytes.len()
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Read an arbitrary byte range from the original flat container without
    /// assembling it: only the pages overlapping the range are touched.  This
    /// is the code/resource page-table read path (e.g. loading the symbol blob
    /// alone from resource pages while code pages stay unmapped).
    pub fn read_original(&self, offset: usize, len: usize) -> Result<Vec<u8>, PageError> {
        let end = offset.checked_add(len).ok_or(PageError::BadTable)?;
        if end > self.total_len {
            return Err(PageError::BadTable);
        }
        let mut out = vec![0u8; len];
        if len == 0 {
            return Ok(out);
        }
        for entry in &self.entries {
            let page_start = entry.original_offset as usize;
            let page_end = page_start + entry.len as usize;
            let from = offset.max(page_start);
            let to = end.min(page_end);
            if from >= to {
                continue;
            }
            let stored = entry.stored_offset as usize + (from - page_start);
            out[from - offset..to - offset]
                .copy_from_slice(&self.bytes[stored..stored + (to - from)]);
        }
        Ok(out)
    }

    /// Reassemble the flat container bytes (exact inverse of `encode_paged`).
    pub fn assemble(&self) -> Vec<u8> {
        let mut out = vec![0u8; self.total_len];
        for entry in &self.entries {
            let start = entry.stored_offset as usize;
            let end = start + entry.len as usize;
            let target = entry.original_offset as usize;
            out[target..target + entry.len as usize].copy_from_slice(&self.bytes[start..end]);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Attr, Module, Operation, StorageModule, Type};

    fn container() -> Vec<u8> {
        let mut module = Module::new(vec![]);
        for i in 0..300 {
            let mut op = Operation::new("diagram.node");
            op.attrs.insert("id".into(), Attr::str(format!("node-{i}")));
            op.attrs
                .insert("label".into(), Attr::str(format!("label {i}")));
            op.results.push((i + 1, Type::new("diagram.node")));
            module.ops.push(op);
        }
        StorageModule::from_model(&module).unwrap().to_container()
    }

    #[test]
    fn paged_roundtrip_for_all_page_sizes() {
        let flat = container();
        for size in PageSize::ALL {
            let paged = encode_paged(&flat, size).unwrap();
            assert_eq!(paged.assemble(), flat);
            let parsed = PagedContainer::from_bytes(paged.as_bytes()).unwrap();
            assert_eq!(parsed.page_size(), size);
            assert_eq!(parsed.assemble(), flat);
            assert!(parsed.page_count() > 0);
        }
    }

    #[test]
    fn resource_pages_are_separated_after_code_pages() {
        let flat = container();
        let paged = encode_paged(&flat, PageSize::P16K).unwrap();
        let mut saw_resource = false;
        for entry in paged.entries() {
            if entry.kind == PageKind::Resources {
                saw_resource = true;
            } else {
                assert!(!saw_resource, "code page after a resource page");
            }
        }
        assert!(saw_resource, "expected at least one symbol/resource page");
        assert_eq!(
            paged.code_pages() + paged.resource_pages(),
            paged.page_count()
        );
    }
    #[test]
    fn storage_module_exposes_paged_container() {
        let module = Module::new(vec![
            Operation::new("diagram.document")
                .with_attr("kind", Attr::str("dot"))
                .with_result(1, Type::new("diagram.document")),
        ]);
        let storage = StorageModule::from_model(&module).unwrap();
        let paged = storage.to_paged_container(PageSize::P32K).unwrap();
        assert_eq!(paged.page_size(), PageSize::P32K);
        assert_eq!(paged.assemble(), storage.to_container());
    }
}
