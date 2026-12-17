//! Runtime value-passing Drawing IR model (hand-written, schema validated by
//! llvm-tblgen-generated tables).  Operations/values are arena/indexed by
//! deterministic numeric ids in the textual/bitcode layers; Rust APIs use
//! owned structures for clarity and zero-dependency builds.

use std::collections::BTreeMap;

pub type ValueId = u32;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub file: Option<String>,
    pub line: u32,
    pub column: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Named(String),
}

impl Type {
    pub fn new(name: impl Into<String>) -> Type {
        Type::Named(name.into())
    }
    pub fn name(&self) -> &str {
        match self {
            Type::Named(name) => name,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Attr {
    Unit,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    /// Raw bytes: carries non-UTF-8 payloads (DOT labels/ids are arbitrary
    /// bytes in Graphviz; embedded media; opaque bodies) without lossy
    /// conversion.  Prints as `bytes"…"`, never equal to a `Str`.
    Bytes(Vec<u8>),
    Type(Type),
    Array(Vec<Attr>),
    Dict(BTreeMap<String, Attr>),
}

impl Attr {
    pub fn bytes(value: impl Into<Vec<u8>>) -> Attr {
        Attr::Bytes(value.into())
    }
    pub fn str(value: impl Into<String>) -> Attr {
        Attr::Str(value.into())
    }
    pub fn int(value: i64) -> Attr {
        Attr::Int(value)
    }
    pub fn float(value: f64) -> Attr {
        Attr::Float(value)
    }
    pub fn bool(value: bool) -> Attr {
        Attr::Bool(value)
    }
    pub fn dict(entries: impl IntoIterator<Item = (&'static str, Attr)>) -> Attr {
        let mut map = BTreeMap::new();
        for (k, v) in entries {
            map.insert(k.to_string(), v);
        }
        Attr::Dict(map)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Operation {
    pub name: String,
    pub operands: Vec<ValueId>,
    pub operand_types: Vec<Type>,
    pub results: Vec<(ValueId, Type)>,
    pub attrs: BTreeMap<String, Attr>,
    pub regions: Vec<Region>,
    pub successors: Vec<u32>,
    pub span: Option<Span>,
}

impl Operation {
    pub fn new(name: impl Into<String>) -> Operation {
        Operation {
            name: name.into(),
            ..Operation::default()
        }
    }
    pub fn with_attr(mut self, key: impl Into<String>, value: Attr) -> Operation {
        self.attrs.insert(key.into(), value);
        self
    }
    pub fn with_result(mut self, id: ValueId, ty: Type) -> Operation {
        self.results.push((id, ty));
        self
    }
    pub fn with_operand(mut self, id: ValueId, ty: Type) -> Operation {
        self.operands.push(id);
        self.operand_types.push(ty);
        self
    }
    pub fn with_region(mut self, ops: Vec<Operation>) -> Operation {
        self.regions.push(Region { ops });
        self
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    pub ops: Vec<Operation>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Module {
    pub ops: Vec<Operation>,
}

impl Module {
    pub fn new(ops: Vec<Operation>) -> Module {
        Module { ops }
    }

    pub fn visit(&self, mut f: impl FnMut(&Operation)) {
        fn walk(ops: &[Operation], f: &mut impl FnMut(&Operation)) {
            for op in ops {
                f(op);
                for region in &op.regions {
                    walk(&region.ops, f);
                }
            }
        }
        walk(&self.ops, &mut f);
    }

    pub fn clear_spans(&mut self) {
        fn walk(ops: &mut [Operation]) {
            for op in ops {
                op.span = None;
                for region in &mut op.regions {
                    walk(&mut region.ops);
                }
            }
        }
        walk(&mut self.ops);
    }
}
