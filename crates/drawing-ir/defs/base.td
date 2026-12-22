// Drawing IR ODS-like TableGen base schema (adapted from the dendro-ir
// TableGen pattern: real TableGen classes/let/dag/anonymous records parsed
// by llvm-tblgen --dump-json; the Rust backend emits schema_gen.rs).
//
// This mirrors the subset of MLIR OpBase.td the unified Drawing IR needs
// without pulling in MLIR's C++ runtime.  Generated Rust is committed, so
// normal builds do not need LLVM; regeneration uses llvm-tblgen from PATH.

def ins;
def outs;
def region;
def successor;

class Dialect<string name> {
  string dialectName = name;
}

class Type<string name> {
  string typeName = name;
  string summary = "";
}

class Attr<string name> {
  string attrName = name;
  string summary = "";
}

class Trait<string name> {
  string traitName = name;
}

class Variadic<Type t> : Type<"variadic"> {
  Type elem = t;
}

class Optional<Type t> : Type<"optional"> {
  Type elem = t;
}

class AnyOf<list<Type> ts> : Type<"anyof"> {
  list<Type> alts = ts;
}

class ListAttr<Attr a> : Attr<"list"> {
  Attr elem = a;
}

class OptionalAttr<Attr a> : Attr<"optional"> {
  Attr elem = a;
}

class DefaultValuedAttr<Attr a, string default> : Attr<"default"> {
  Attr elem = a;
  string defaultValue = default;
}

// Enumerated string attr.  A closed enum rejects undeclared values; an open
// enum documents the known values but accepts others (extensible
// vocabularies such as package kinds).
class EnumAttr<string name, list<string> values = [], bit open = 0> : Attr<name> {
  list<string> enumValues = values;
  bit openWorld = open;
}

// Structured (dictionary) attr with a declared key schema.  Each key is a
// `(key "name", kind, required)` dag where kind is a primitive ("str",
// "i64", "f64", "bool", "bytes", "list", "dict", "any") or the name of an
// EnumAttr.  Closed structs reject undeclared keys; `open = 1` documents the
// known keys but still allows others.
class StructAttr<string name, list<dag> keys = [], bit open = 0> : Attr<name> {
  list<dag> keySchema = keys;
  bit openWorld = open;
}
def key;

// Layout algorithm registry entry (defs/algorithms.td).  `family` groups
// algorithms by technique; `options` is a list of `(opt "name", kind, default)`
// dags using the same kind vocabulary as StructAttr keys; `requires` /
// `provides` name graph capabilities the algorithm consumes / produces;
// `provider` is the graphviz-rs feature that implements it ("core" for
// always-built engines, "" = registered but not implemented).  Closed
// algorithms reject options they do not declare.
//
// `layoutSchedule` declares the algorithm as an ordered layout sub-schedule
// (T-064).  Each entry is `(schedPass "name")`, optionally followed by
// `(schedOpt "key", "value")` dags, or `(schedNested "anchor", ...entries)`
// where anchor is module/page/cluster/component.  An empty schedule means
// the algorithm is one atomic layout pass.
class Algorithm<string name, string family, list<string> aliases = [],
                list<dag> options = [], list<string> requires = [],
                list<string> provides = [], string provider = "", bit open = 0,
                bit continuity = 0, list<dag> layoutSchedule = []> {
  string algName = name;
  string algFamily = family;
  string summary = "";
  list<string> aliasNames = aliases;
  list<dag> optionSchema = options;
  list<string> requiresCaps = requires;
  list<string> providesCaps = provides;
  string providerFeature = provider;
  bit openWorld = open;
  // T-093/T-097: the engine can consume the previous revision's layout chunk
  // and reuse geometry for surviving elements (GOAL.md D-04 tier 3).
  bit supportsContinuity = continuity;
  list<dag> schedule = layoutSchedule;
}
def opt;
// Schedule entry operators (T-064): schedPass, schedNested and schedOpt are
// dags decoded by drawing-ir-tblgen into AlgorithmScheduleEntry.
def schedPass;
def schedNested;
def schedOpt;

// Reference to a registered algorithm.  The generator fills the value list
// with every registered Algorithm name, so there is one source of truth.
class AlgorithmRefAttr<string name> : Attr<name> {
  bit algorithmRef = 1;
}

// Traits encode lowering/ownership semantics; emitted into OpInfo.
def Pure : Trait<"Pure">;
def Effectful : Trait<"Effectful">;
def Terminator : Trait<"Terminator">;
def Region : Trait<"Region">;
def Symbol : Trait<"Symbol">;
def Geometry : Trait<"Geometry">;
def Scene : Trait<"Scene">;
def Presentation : Trait<"Presentation">;
def SemanticMetadata : Trait<"SemanticMetadata">;
def Planning : Trait<"Planning">;
def Lowerable : Trait<"Lowerable">;

// Op interfaces are declared membership sets, not inferred from the op name.
// Ops list interfaces explicitly via the `interfaces` argument of `Op`; the
// generator emits marker traits, per-op impl markers and a name -> set dispatch
// table into schema_gen.rs (T-024).
class OpInterface<string name> {
  string interfaceName = name;
  string summary = "";
}

def IdentifiedOp : OpInterface<"IdentifiedOp"> {
  let summary = "op carries a stable element/identity key (`id`)";
}
def ElementOp : OpInterface<"ElementOp"> {
  let summary = "op denotes a graph element (node, edge or cluster)";
}
def GeometricOp : OpInterface<"GeometricOp"> {
  let summary = "op carries or produces geometric data (box, spline, size)";
}
def LayeredOp : OpInterface<"LayeredOp"> {
  let summary = "op participates in layer ordering/compositing";
}

// Marker operands used in dag fields (same spelling as MLIR ODS).
def AnyRegion;
def AnySuccessor;

class Op<Dialect d, string mnemonic, list<Trait> traits = [],
         list<OpInterface> interfaces = []> {
  Dialect dialect = d;
  string opName = mnemonic;
  list<Trait> opTraits = traits;
  list<OpInterface> opInterfaces = interfaces;
  dag arguments = (ins);
  dag results = (outs);
  dag regions = (region);
  dag successors = (successor);
  string assemblyFormat = "";
  string portability = "portable";
  bit hasVerifier = 0;
}
