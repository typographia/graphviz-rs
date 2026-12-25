//! Generic text → Drawing IR frontend contract and registry.
//!
//! Different text2graph / drawing toolkits (DOT, D2, Mermaid, PlantUML,
//! Penrose, PaperDraw, TextUSM, ...) implement [`TextFrontend`] and register
//! with a [`FrontendRegistry`].  Frontends are pure parsers/lowerers into the
//! shared Drawing IR; layout engines and render backends consume the verified
//! IR without knowing the source syntax.
//!
//! Invariants enforced by the registry façade:
//! - frontend ids and aliases are matched case-insensitively after trimming;
//! - registration is atomic and rejects duplicate names/aliases;
//! - every parsed module passes [`crate::verify_at_boundary`] before being returned
//!   (fail-closed: syntactically parsed but schema-invalid IR never escapes).

use crate::model::{Module, Span};
use crate::verify::VerifiedModule;
use std::collections::BTreeMap;
use std::fmt;

/// Options passed to a text frontend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontendOptions {
    /// Require deterministic output (same source + options → same IR).
    pub deterministic: bool,
    /// Reject unsupported constructs instead of silently ignoring them.
    pub strict: bool,
}

impl Default for FrontendOptions {
    fn default() -> Self {
        FrontendOptions {
            deterministic: true,
            strict: true,
        }
    }
}

/// Structured frontend failure with optional source location.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FrontendError {
    pub frontend: String,
    pub message: String,
    pub span: Option<Span>,
}

impl FrontendError {
    pub fn new(frontend: impl Into<String>, message: impl Into<String>) -> Self {
        FrontendError {
            frontend: frontend.into(),
            message: message.into(),
            span: None,
        }
    }

    pub fn at(frontend: impl Into<String>, message: impl Into<String>, span: Span) -> Self {
        FrontendError {
            frontend: frontend.into(),
            message: message.into(),
            span: Some(span),
        }
    }
}

impl fmt::Display for FrontendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.frontend)?;
        if let Some(span) = &self.span {
            match &span.file {
                Some(file) => write!(f, ":{file}:{}:{}", span.line, span.column)?,
                None => write!(f, ":{}:{}", span.line, span.column)?,
            }
        }
        write!(f, ": {}", self.message)
    }
}

impl std::error::Error for FrontendError {}

/// A text2ir frontend: source notation → Drawing IR operations.
///
/// Implementations must be pure (no filesystem/network/global state),
/// deterministic when `options.deterministic` is true, and must not return
/// panics for malformed input (return [`FrontendError`] instead).
pub trait TextFrontend {
    /// Canonical frontend id (e.g. `"dot"`, `"mermaid"`, `"d2"`, `"penrose"`).
    fn id(&self) -> &'static str;

    /// Optional aliases (fence names, spelling variants).
    fn aliases(&self) -> &'static [&'static str] {
        &[]
    }

    /// Target Drawing IR dialect family, e.g. `"diagram"`, `"penrose"`,
    /// `"paperdraw"` or `"pipeline"`.
    fn dialect(&self) -> &'static str;

    /// Parse `source` into Drawing IR operations.
    fn parse(&self, source: &str, options: &FrontendOptions) -> Result<Module, FrontendError>;

    /// Parse `source` and return a verified module token.
    ///
    /// The default verifies the module returned by [`TextFrontend::parse`] at
    /// the trust boundary.  Built-in frontends that already verify their
    /// output override this method so the boundary check runs exactly once.
    fn parse_verified(
        &self,
        source: &str,
        options: &FrontendOptions,
    ) -> Result<VerifiedModule<'static>, FrontendError> {
        let module = self.parse(source, options)?;
        VerifiedModule::verify(module).map_err(|errors| {
            let details = errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            FrontendError::new(
                self.id(),
                format!("frontend produced invalid Drawing IR: {details}"),
            )
        })
    }
}

fn normalize(name: &str) -> String {
    name.trim().to_ascii_lowercase()
}

/// Registry of text2ir frontends addressed by canonical id or alias.
#[derive(Default)]
pub struct FrontendRegistry {
    entries: Vec<Box<dyn TextFrontend>>,
    index: BTreeMap<String, usize>,
}

impl FrontendRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a frontend atomically. Rejects empty or duplicate names.
    pub fn register(&mut self, frontend: Box<dyn TextFrontend>) -> Result<(), FrontendError> {
        let canonical_id = frontend.id();
        if normalize(canonical_id).is_empty() {
            return Err(FrontendError::new(
                canonical_id,
                "frontend id must not be empty",
            ));
        }
        let mut keys: Vec<String> = Vec::new();
        for name in std::iter::once(frontend.id()).chain(frontend.aliases().iter().copied()) {
            let key = normalize(name);
            if key.is_empty() {
                return Err(FrontendError::new(
                    canonical_id,
                    "frontend alias must not be empty",
                ));
            }
            if self.index.contains_key(&key) {
                return Err(FrontendError::new(
                    canonical_id,
                    format!("frontend name '{name}' is already registered"),
                ));
            }
            if keys.contains(&key) {
                return Err(FrontendError::new(
                    canonical_id,
                    format!("frontend name '{name}' is duplicated in its own registration"),
                ));
            }
            keys.push(key);
        }
        let pos = self.entries.len();
        for key in keys {
            self.index.insert(key, pos);
        }
        self.entries.push(frontend);
        Ok(())
    }

    /// Resolve a canonical id or alias (case-insensitive, trimmed).
    pub fn resolve(&self, name: &str) -> Option<&dyn TextFrontend> {
        self.index
            .get(&normalize(name))
            .and_then(|&pos| self.entries.get(pos).map(|entry| entry.as_ref()))
    }

    /// Canonical ids of all registered frontends, sorted.
    pub fn canonical_ids(&self) -> Vec<&'static str> {
        let mut ids: Vec<&'static str> = self.entries.iter().map(|f| f.id()).collect();
        ids.sort_unstable();
        ids
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Parse `source` through the named frontend and verify the resulting IR.
    pub fn parse(
        &self,
        name: &str,
        source: &str,
        options: &FrontendOptions,
    ) -> Result<Module, FrontendError> {
        self.parse_verified(name, source, options)
            .map(VerifiedModule::into_module)
    }

    /// Parse `source` through the named frontend and return a verified module
    /// token.  Built-in frontends that verify their own output run the
    /// boundary check exactly once; custom frontends use the trait default.
    pub fn parse_verified(
        &self,
        name: &str,
        source: &str,
        options: &FrontendOptions,
    ) -> Result<VerifiedModule<'static>, FrontendError> {
        let Some(frontend) = self.resolve(name) else {
            let mut available = self.canonical_ids();
            available.sort_unstable();
            let list = if available.is_empty() {
                "<none>".to_string()
            } else {
                available.join(", ")
            };
            return Err(FrontendError::new(
                name,
                format!("unknown text2ir frontend '{name}'; available: {list}"),
            ));
        };
        frontend.parse_verified(source, options)
    }
}

/// Convenience facade: parse with default [`FrontendOptions`] and verify.
pub fn text_to_ir(
    registry: &FrontendRegistry,
    name: &str,
    source: &str,
) -> Result<Module, FrontendError> {
    registry.parse(name, source, &FrontendOptions::default())
}
