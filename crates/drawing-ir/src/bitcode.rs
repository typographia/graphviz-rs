//! Legacy serialization entry points now backed by the chunk container
//! (T-016).
//!
//! `encode`/`decode` keep their historical names for API compatibility, but
//! the wire format is the arena-native chunk container from
//! [`crate::ir::encode_container`]: directory + symbol blob + raw chunk bytes.
//! Chunks are stored in wire order and decoded by borrowing without `unsafe`;
//! header schema hash mismatches fail closed.
//!
//! The bitstream reader/writer was only used by tests and in-memory callers
//! once the chunk container landed, so it is replaced rather than maintained
//! as a second serialization format.

use crate::ir::{ContainerView, StorageModule};
use crate::model::Module;
use crate::verify::{
    VerifiedModule, VerifiedModuleError, VerifyError, verify_at_boundary,
    verify_storage_at_boundary,
};

/// Container magic (kept under the historical `bitcode::MAGIC` name).
pub const MAGIC: [u8; 4] = *b"DRCN";
/// Version of this entry-point contract.  The chunk container itself carries
/// its own version field and schema hash in its header.
pub const FORMAT_VERSION: u32 = 2;
const MIN_READ_FORMAT_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VersionPolicy {
    pub current: u32,
    pub min_read: u32,
}
impl VersionPolicy {
    pub const fn new(current: u32, min_read: u32) -> Self {
        Self { current, min_read }
    }
    pub fn can_read(self, version: u32) -> bool {
        version >= self.min_read && version <= self.current
    }
}
pub const VERSION_POLICY: VersionPolicy =
    VersionPolicy::new(FORMAT_VERSION, MIN_READ_FORMAT_VERSION);

fn invalid_ir(verb: &str, errors: &[VerifyError]) -> String {
    format!(
        "refusing to {verb} invalid Drawing IR: {}",
        errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")
    )
}

/// Serialize a module into the chunk container after chunk-backed boundary
/// verification.  The flat chunk storage is validated directly instead of
/// walking the owned attribute tree a second time.
pub fn encode(module: &Module) -> Result<Vec<u8>, String> {
    let storage = match StorageModule::from_model(module) {
        Ok(storage) => storage,
        Err(error) => {
            if let Err(errors) = verify_at_boundary(module) {
                return Err(invalid_ir("encode", &errors));
            }
            return Err(error.to_string());
        }
    };
    if let Err(errors) = verify_storage_at_boundary(&storage) {
        return Err(invalid_ir("encode", &errors));
    }
    Ok(storage.to_container())
}

/// Decode a chunk container back into an owned module after chunk-backed
/// boundary verification (fail-closed on semantically invalid containers).
pub fn decode(bytes: &[u8]) -> Result<Module, String> {
    if bytes.len() < MAGIC.len() || bytes[..MAGIC.len()] != MAGIC {
        return Err("bitcode: bad magic".to_string());
    }
    let view = ContainerView::parse(bytes).map_err(|error| format!("bitcode: {error}"))?;
    match VerifiedModule::from_container(&view) {
        Ok(verified) => Ok(verified.into_module()),
        Err(VerifiedModuleError::Invalid(errors)) => Err(invalid_ir("decode", &errors)),
        Err(VerifiedModuleError::Decode(error)) => Err(format!("bitcode: {error}")),
    }
}
