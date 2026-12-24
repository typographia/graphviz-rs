//! Shared layout-schedule scope helpers (T-065).
use drawing_ir::pass::{Anchor, AnchorKind, PassError};

pub(crate) struct ScopeHasher {
    hash: u64,
}

impl ScopeHasher {
    pub(crate) fn new(tag: &[u8]) -> Self {
        let mut out = ScopeHasher {
            hash: 0xcbf29ce484222325,
        };
        out.bytes(tag);
        out
    }

    pub(crate) fn bytes(&mut self, bytes: &[u8]) {
        const PRIME: u64 = 0x100000001b3;
        for &byte in bytes {
            self.hash ^= u64::from(byte);
            self.hash = self.hash.wrapping_mul(PRIME);
        }
    }

    pub(crate) fn u64(&mut self, value: u64) {
        self.bytes(&value.to_le_bytes());
    }

    #[cfg_attr(
        not(feature = "layout-dot"),
        allow(dead_code, reason = "used by dot schedule hash")
    )]
    pub(crate) fn i32(&mut self, value: i32) {
        self.bytes(&value.to_le_bytes());
    }

    pub(crate) fn bool(&mut self, value: bool) {
        self.bytes(&[u8::from(value)]);
    }

    pub(crate) fn finish(&self) -> u64 {
        self.hash
    }
}

pub(crate) fn module_anchor_children(kind: AnchorKind) -> Vec<Anchor> {
    match kind {
        AnchorKind::Module => vec![Anchor::Module],
        _ => Vec::new(),
    }
}

pub(crate) fn with_module_anchor<S>(
    scope: &mut S,
    anchor: &Anchor,
    f: &mut dyn FnMut(&mut S) -> Result<(), PassError>,
) -> Result<bool, PassError> {
    match anchor {
        Anchor::Module => {
            f(scope)?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

pub(crate) fn record_failure<T: std::fmt::Debug>(
    slot: &mut Option<T>,
    pass: &str,
    failure: T,
) -> Result<(), PassError> {
    let message = format!("{failure:?}");
    *slot = Some(failure);
    Err(PassError::Failed {
        pass: pass.to_string(),
        message,
    })
}
