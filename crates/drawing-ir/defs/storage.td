// Internal chunk record layouts (T-023).  The generator emits typed column
// specs and per-record read/write accessors used by the chunk container.
class StorageRecord<string name, list<dag> cols, string kind> {
  string recordName = name;
  list<dag> columnSchema = cols;
  string chunkKind = kind;
}
def col;

def OperationRecord : StorageRecord<"Operation", [
    (col "name", "symbol"),
    (col "span_file", "symbol"),
    (col "span_line", "u32"),
    (col "span_col", "u32"),
    (col "has_span", "bool"),
    (col "operand_start", "u32"),
    (col "operand_count", "u32"),
    (col "operand_type_start", "u32"),
    (col "operand_type_count", "u32"),
    (col "result_start", "u32"),
    (col "result_count", "u32"),
    (col "attr_start", "u32"),
    (col "attr_count", "u32"),
    (col "region_start", "u32"),
    (col "region_count", "u32"),
    (col "successor_start", "u32"),
    (col "successor_count", "u32"),
    (col "flat_count", "u32")
], "Element">;

def ValueRecord : StorageRecord<"Value", [
    (col "value", "u32")
], "Element">;

def TypeRecord : StorageRecord<"Type", [
    (col "type", "symbol")
], "Element">;

def ResultRecord : StorageRecord<"Result", [
    (col "value", "u32"),
    (col "type", "symbol")
], "Element">;

def AttributeRecord : StorageRecord<"Attribute", [
    (col "kind", "u8"),
    (col "key", "symbol"),
    (col "bits", "u64"),
    (col "child_count", "u32")
], "Attribute">;

def ByteRecord : StorageRecord<"Byte", [
    (col "byte", "u8")
], "Extension">;

def RegionRecord : StorageRecord<"Region", [
    (col "start", "u32"),
    (col "flat_count", "u32")
], "Element">;

def SuccessorRecord : StorageRecord<"Successor", [
    (col "value", "u32")
], "Element">;
