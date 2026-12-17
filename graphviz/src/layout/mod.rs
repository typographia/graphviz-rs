//! The engine contract (RULEBOOK §6, Ruling P25): one pluggable trait every
//! The wasm/web build compiles only the engines its API exposes (dot and
//! nop); the remaining layout engines are native-only.
#[cfg(not(target_family = "wasm"))]
pub(crate) mod circo;
pub mod dot;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod fdp;
pub mod neato;
pub mod nop;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod osage;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod patchwork;
pub(crate) mod sfdp;
pub mod support;
#[cfg(not(target_family = "wasm"))]
pub(crate) mod twopi;
use crate::cgraph::model::Graph;
use std::borrow::Cow;
pub trait LayoutEngine {
    fn layout(&self, g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure>;
    fn cleanup(&self, g: &mut Graph);
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub level: DiagLevel,
    pub text: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiagLevel {
    Warn = 0,
    Err = 1,
    Raw = 2,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diagnostics {
    records: Vec<Diag>,
}
impl Diagnostics {
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
    pub fn iter(&self) -> impl Iterator<Item = &Diag> {
        self.records.iter()
    }
    pub fn max_level(&self) -> Option<DiagLevel> {
        self.records
            .iter()
            .map(|d| d.level)
            .filter(|l| *l != DiagLevel::Raw)
            .max()
    }
    pub fn record(&mut self, level: DiagLevel, text: impl Into<String>) {
        self.records.push(Diag {
            level,
            text: text.into(),
        });
    }
    pub fn record_count_only(&mut self, level: DiagLevel) {
        self.records.push(Diag {
            level,
            text: String::new(),
        });
    }
    pub fn record_prev(&mut self, text: &str) {
        match self.records.last_mut() {
            Some(diag) => diag.text.push_str(text),
            None => self.record(DiagLevel::Warn, text),
        }
    }
    pub fn flush_stderr(&mut self) -> Option<DiagLevel> {
        for d in &self.records {
            if d.text.is_empty() {
                continue;
            }
            match d.level {
                DiagLevel::Err => crate::common::err_stderr(&d.text),
                DiagLevel::Warn => crate::common::warn_stderr(&d.text),
                DiagLevel::Raw => crate::common::raw_stderr(&d.text),
            }
        }
        let max = self.max_level();
        self.records.clear();
        max
    }
    pub fn flush_stderr_keep_level(&mut self) {
        if let Some(level) = self.flush_stderr() {
            self.record_count_only(level);
        }
    }
    pub fn reset(&mut self) -> Option<DiagLevel> {
        let max = self.max_level();
        self.records.clear();
        max
    }
}
#[derive(Default)]
pub struct LayoutCtx {
    pub verbose: i32,
    pub diagnostics: Diagnostics,
    pub concentrate: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub struct NopDiagnostics {
    pub bad_pos: Vec<(String, String)>,
    pub port_warnings: Vec<String>,
    pub no_pos: Option<(String, String)>,
    pub pre: Vec<(crate::layout::DiagLevel, String)>,
}
#[derive(Clone, Debug, PartialEq)]
pub enum LayoutFailure {
    Nop(Box<NopDiagnostics>),
    Unimplemented(&'static str),
    UnimplementedFeature {
        feature: &'static str,
        anchor: &'static str,
    },
    Aborted {
        message: Cow<'static, str>,
        anchor: &'static str,
    },
}
