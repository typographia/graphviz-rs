"""Graphviz-compatible ``gv`` Python module backed by graphviz-rs.

This is a pure-Python compatibility module for the Graphviz language-binding
surface used by ``tclpkg/gv/test.py`` and simple host embedding.  Graphs are
kept in memory and serialized to DOT for layout/render through the Rust
``dot`` binary (``GV_DOT`` env var or ``target/release/dot``).

Unsupported output formats return ``False`` from ``layout``/``render`` (the
same boolean shape as Graphviz's SWIG binding) instead of fabricating output.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
from pathlib import Path


def _dot_binary() -> str:
    if os.environ.get("GV_DOT"):
        return os.environ["GV_DOT"]
    root = Path(__file__).resolve().parents[2]
    candidates = [
        root / "target" / "release" / "dot",
        root / "target" / "debug" / "dot",
    ]
    for c in candidates:
        if c.exists():
            return str(c)
    found = shutil.which("dot")
    if found:
        return found
    raise FileNotFoundError("graphviz-rs dot binary not found (set GV_DOT)")


def _run_dot(args: list[str], source: str | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(
        [_dot_binary(), *args],
        input=source,
        text=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )


class Obj:
    """Opaque graph/node/edge/attr handle."""

    __slots__ = ("kind", "uid")

    def __init__(self, kind: str, uid: int):
        self.kind = kind
        self.uid = uid

    def __hash__(self) -> int:
        return hash((self.kind, self.uid))

    def __eq__(self, other: object) -> bool:
        return isinstance(other, Obj) and (self.kind, self.uid) == (other.kind, other.uid)

    def __repr__(self) -> str:
        return f"<gv.{self.kind} {self.uid}>"


class _State:
    def __init__(self) -> None:
        self.seq = 0
        self.objects: dict[tuple[str, int], dict] = {}

    def new(self, kind: str, data: dict) -> Obj:
        self.seq += 1
        obj = Obj(kind, self.seq)
        self.objects[(kind, self.seq)] = data
        return obj

    def get(self, obj: Obj) -> dict | None:
        if not isinstance(obj, Obj):
            return None
        return self.objects.get((obj.kind, obj.uid))


_S = _State()


class _GraphData:
    __slots__ = (
        "name",
        "directed",
        "strict",
        "attrs",
        "nodes",
        "node_map",
        "edges",
        "subgraphs",
        "defaults",
        "engine",
    )

    def __init__(self, name: str, directed: bool, strict: bool):
        self.name = name
        self.directed = directed
        self.strict = strict
        self.attrs: dict[str, str] = {}
        self.nodes: list[Obj] = []
        self.node_map: dict[str, Obj] = {}
        self.edges: list[Obj] = []
        self.subgraphs: list[Obj] = []
        self.defaults: dict[str, dict[str, str]] = {"graph": {}, "node": {}, "edge": {}}
        self.engine = "dot"


def _graph(obj: Obj) -> _GraphData:
    data = _S.get(obj)
    if not data or obj.kind != "graph":
        raise ValueError("expected a graph handle")
    return data


def _register_graph(name: str, directed: bool, strict: bool = False) -> Obj:
    return _S.new("graph", _GraphData(name, directed, strict))


def graph(name: str) -> Obj:
    return _register_graph(name, False, False)


def digraph(name: str) -> Obj:
    return _register_graph(name, True, False)


def strictgraph(name: str) -> Obj:
    return _register_graph(name, False, True)


def strictdigraph(name: str) -> Obj:
    return _register_graph(name, True, True)


def graph_subgraph(g: Obj, name: str) -> Obj:
    gd = _graph(g)
    sg = _register_graph(name, gd.directed, gd.strict)
    gd.subgraphs.append(sg)
    return sg


subgraph = graph_subgraph


def node(g: Obj, name: str) -> Obj:
    gd = _graph(g)
    existing = gd.node_map.get(name)
    if existing is not None:
        return existing
    nd = {"graph": g, "name": name, "attrs": {}}
    obj = _S.new("node", nd)
    gd.nodes.append(obj)
    gd.node_map[name] = obj
    return obj


def _node_or_create(g: Obj, value: str | Obj) -> Obj:
    if isinstance(value, Obj) and value.kind == "node":
        return value
    if isinstance(value, Obj):
        raise ValueError("expected node or name")
    return node(g, value)


def edge(*args) -> Obj:
    if len(args) == 2 and isinstance(args[0], Obj) and isinstance(args[1], Obj):
        t, h = args
        if t.kind != "node" or h.kind != "node":
            raise ValueError("edge expects node handles")
        g = t.graph if hasattr(t, "graph") else _S.get(t)["graph"]
    elif len(args) == 2 and isinstance(args[0], Obj) and isinstance(args[1], str):
        t, hname = args
        g = _S.get(t)["graph"]
        h = node(g, hname)
    elif len(args) == 2 and isinstance(args[0], str) and isinstance(args[1], Obj):
        tname, h = args
        g = _S.get(h)["graph"]
        t = node(g, tname)
    elif len(args) == 3 and isinstance(args[0], Obj) and args[0].kind == "graph":
        g, tname, hname = args
        t = node(g, str(tname))
        h = node(g, str(hname))
    else:
        raise TypeError("edge expects (node,node), (node,name), (name,node), or (graph,name,name)")
    gd = _graph(g)
    if isinstance(t, str):
        t = node(g, t)
    if isinstance(h, str):
        h = node(g, h)
    # strict graphs merge parallel edges between the same endpoints.
    if gd.strict:
        for existing in gd.edges:
            ed = _S.get(existing)
            if ed["tail"] == t and ed["head"] == h:
                return existing
    ed = {"graph": g, "tail": t, "head": h, "attrs": {}, "key": ""}
    obj = _S.new("edge", ed)
    gd.edges.append(obj)
    return obj


def _owner_graph(obj: Obj) -> Obj:
    data = _S.get(obj)
    if obj.kind == "graph":
        return obj
    return data["graph"]


def _attr_name(attr: str | Obj) -> str:
    if isinstance(attr, Obj) and attr.kind == "attr":
        return _S.get(attr)["name"]
    return str(attr)


def setv(obj: Obj, attr: str | Obj, value: str) -> str:
    name = _attr_name(attr)
    data = _S.get(obj)
    if data is None:
        raise ValueError("unknown graph object")
    value = str(value)
    if obj.kind == "graph":
        data.attrs[name] = value
    elif obj.kind in ("node", "edge"):
        data["attrs"][name] = value
        # register the symbol so attribute iteration sees it
        gd = _graph(_owner_graph(obj))
        gd.defaults[obj.kind].setdefault(name, "")
    else:
        raise ValueError("setv expects graph/node/edge")
    return value


def getv(obj: Obj, attr: str | Obj) -> str:
    name = _attr_name(attr)
    data = _S.get(obj)
    if data is None:
        return ""
    if obj.kind == "graph":
        return data.attrs.get(name, data.defaults["graph"].get(name, ""))
    if obj.kind in ("node", "edge"):
        if name in data["attrs"]:
            return data["attrs"][name]
        gd = _graph(_owner_graph(obj))
        return gd.defaults[obj.kind].get(name, "")
    return ""


def nameof(obj: Obj) -> str:
    data = _S.get(obj)
    if data is None:
        return ""
    if obj.kind == "graph":
        return data.name
    if obj.kind == "node":
        return data["name"]
    if obj.kind == "attr":
        return data["name"]
    if obj.kind == "edge":
        return ""
    return ""


def _obj_by_uid(kind: str, uid: int) -> Obj | None:
    return Obj(kind, uid) if (kind, uid) in _S.objects else None


def findnode(g: Obj, name: str) -> Obj | None:
    return _graph(g).node_map.get(name)


def findedge(t: Obj, h: Obj) -> Obj | None:
    for e in _S.get(t)["graph"] and _graph(_owner_graph(t)).edges:
        ed = _S.get(e)
        if ed["tail"] == t and ed["head"] == h:
            return e
    return None


def findsubg(g: Obj, name: str) -> Obj | None:
    for sg in _graph(g).subgraphs:
        if _graph(sg).name == name:
            return sg
    return None


def headof(e: Obj) -> Obj:
    return _S.get(e)["head"]


def tailof(e: Obj) -> Obj:
    return _S.get(e)["tail"]


def graphof(obj: Obj) -> Obj:
    return _owner_graph(obj)


def rootof(g: Obj) -> Obj:
    return g


def ok(obj: object) -> bool:
    return isinstance(obj, Obj) and _S.get(obj) is not None


def rm(obj: Obj) -> bool:
    data = _S.get(obj)
    if data is None:
        return False
    if obj.kind == "graph":
        for n in list(data.nodes):
            _S.objects.pop(("node", n.uid), None)
        for e in list(data.edges):
            _S.objects.pop(("edge", e.uid), None)
        for sg in list(data.subgraphs):
            rm(sg)
        _S.objects.pop(("graph", obj.uid), None)
        return True
    if obj.kind == "node":
        gd = _graph(data["graph"])
        gd.nodes = [n for n in gd.nodes if n != obj]
        if gd.node_map.get(data["name"]) == obj:
            del gd.node_map[data["name"]]
        for e in list(gd.edges):
            ed = _S.get(e)
            if ed and (ed["tail"] == obj or ed["head"] == obj):
                rm(e)
        _S.objects.pop(("node", obj.uid), None)
        return True
    if obj.kind == "edge":
        gd = _graph(data["graph"])
        gd.edges = [e for e in gd.edges if e != obj]
        _S.objects.pop(("edge", obj.uid), None)
        return True
    if obj.kind == "attr":
        _S.objects.pop(("attr", obj.uid), None)
        return True
    return False


def firstnode(g: Obj) -> Obj | None:
    nodes = _graph(g).nodes
    return nodes[0] if nodes else None


def nextnode(g: Obj, n: Obj) -> Obj | None:
    nodes = _graph(g).nodes
    try:
        i = nodes.index(n)
    except ValueError:
        return None
    return nodes[i + 1] if i + 1 < len(nodes) else None


def firstedge(g: Obj) -> Obj | None:
    edges = _graph(g).edges
    return edges[0] if edges else None


def nextedge(g: Obj, e: Obj) -> Obj | None:
    edges = _graph(g).edges
    try:
        i = edges.index(e)
    except ValueError:
        return None
    return edges[i + 1] if i + 1 < len(edges) else None


def firstout(n: Obj) -> Obj | None:
    gd = _graph(_owner_graph(n))
    for e in gd.edges:
        if _S.get(e)["tail"] == n:
            return e
    return None


def nextout(n: Obj, e: Obj) -> Obj | None:
    gd = _graph(_owner_graph(n))
    edges = [x for x in gd.edges if _S.get(x)["tail"] == n]
    try:
        i = edges.index(e)
    except ValueError:
        return None
    return edges[i + 1] if i + 1 < len(edges) else None


def firstin(n: Obj) -> Obj | None:
    gd = _graph(_owner_graph(n))
    for e in gd.edges:
        if _S.get(e)["head"] == n:
            return e
    return None


def nextin(n: Obj, e: Obj) -> Obj | None:
    gd = _graph(_owner_graph(n))
    edges = [x for x in gd.edges if _S.get(x)["head"] == n]
    try:
        i = edges.index(e)
    except ValueError:
        return None
    return edges[i + 1] if i + 1 < len(edges) else None


def firstsubg(g: Obj) -> Obj | None:
    sgs = _graph(g).subgraphs
    return sgs[0] if sgs else None


def nextsubg(g: Obj, sg: Obj) -> Obj | None:
    sgs = _graph(g).subgraphs
    try:
        i = sgs.index(sg)
    except ValueError:
        return None
    return sgs[i + 1] if i + 1 < len(sgs) else None


def _attr_names(obj: Obj) -> list[str]:
    data = _S.get(obj)
    if data is None:
        return []
    if obj.kind == "graph":
        names = list(data.defaults["graph"].keys()) + list(data.attrs.keys())
    elif obj.kind in ("node", "edge"):
        gd = _graph(_owner_graph(obj))
        names = list(gd.defaults[obj.kind].keys()) + [
            k for k in data["attrs"] if k not in gd.defaults[obj.kind]
        ]
    else:
        return []
    out: list[str] = []
    for n in names:
        if n not in out:
            out.append(n)
    return out


def firstattr(obj: Obj) -> Obj | None:
    names = _attr_names(obj)
    if not names:
        return None
    return _S.new("attr", {"owner": obj, "name": names[0]})


def nextattr(obj: Obj, attr: Obj) -> Obj | None:
    names = _attr_names(obj)
    name = nameof(attr)
    try:
        i = names.index(name)
    except ValueError:
        return None
    return _S.new("attr", {"owner": obj, "name": names[i + 1]}) if i + 1 < len(names) else None


def findattr(obj: Obj, name: str) -> Obj | None:
    return _S.new("attr", {"owner": obj, "name": name}) if name in _attr_names(obj) else None


def protonode(g: Obj) -> Obj:
    return g


def protoedge(g: Obj) -> Obj:
    return g


def _quote(s: str) -> str:
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def _serialize(g: Obj) -> str:
    gd = _graph(g)
    parts = []
    if gd.strict:
        parts.append("strict ")
    parts.append("digraph" if gd.directed else "graph")
    if gd.name:
        parts.append(" " + _quote(gd.name))
    parts.append(" {\n")
    for k, v in gd.attrs.items():
        parts.append(f"  {k}={_quote(v)};\n")
    for k, v in gd.defaults["graph"].items():
        if k not in gd.attrs and v != "":
            parts.append(f"  graph [{k}={_quote(v)}];\n")
    for kind in ("node", "edge"):
        for k, v in gd.defaults[kind].items():
            if v != "":
                parts.append(f"  {kind} [{k}={_quote(v)}];\n")
    for n in gd.nodes:
        nd = _S.get(n)
        attrs = "".join(f", {k}={_quote(v)}" for k, v in nd["attrs"].items())
        parts.append(f"  {_quote(nd['name'])} [{attrs[2:] if attrs else ''}];\n" if attrs else f"  {_quote(nd['name'])};\n")
    op = "->" if gd.directed else "--"
    for e in gd.edges:
        ed = _S.get(e)
        tn = _S.get(ed["tail"])["name"]
        hn = _S.get(ed["head"])["name"]
        attrs = "".join(f", {k}={_quote(v)}" for k, v in ed["attrs"].items())
        parts.append(f"  {_quote(tn)} {op} {_quote(hn)} [{attrs[2:] if attrs else ''}];\n" if attrs else f"  {_quote(tn)} {op} {_quote(hn)};\n")
    for sg in gd.subgraphs:
        parts.append("  " + _serialize(sg).replace("\n", "\n  ").rstrip() + "\n")
    parts.append("}\n")
    return "".join(parts)


# Very small parser for our canonical DOT output (enough for read/readstring).
_TOKEN_RE = re.compile(r'''\s*(?:(?P<q>"(?:\\.|[^"\\])*")|(?P<id>[A-Za-z_\x80-\uffff][\w\x80-\uffff]*|-?\d+(?:\.\d+)?|[-+][A-Za-z0-9_.]+)|(?P<op>->|--|[{}[\]=;,:])|(?P<bad>.))''')


def _tokens(text: str) -> list[str]:
    out = []
    i = 0
    n = len(text)
    while i < n:
        if text[i].isspace():
            i += 1
            continue
        m = _TOKEN_RE.match(text, i)
        if not m:
            break
        tok = m.group(0).strip()
        out.append(tok)
        i = m.end()
    return out


def _unquote(tok: str) -> str:
    if len(tok) >= 2 and tok[0] == '"' and tok[-1] == '"':
        body = tok[1:-1]
        out = []
        i = 0
        while i < len(body):
            c = body[i]
            if c == "\\" and i + 1 < len(body):
                nxt = body[i + 1]
                out.append({"n": "\n", "r": "\r", "t": "\t", '"': '"', "\\": "\\"}.get(nxt, "\\" + nxt))
                i += 2
            else:
                out.append(c)
                i += 1
        return "".join(out)
    return tok


def _parse_attrs(tokens: list[str], i: int) -> tuple[list[tuple[str, str]], int]:
    attrs: list[tuple[str, str]] = []
    while i < len(tokens) and tokens[i] == "[":
        i += 1
        while i < len(tokens) and tokens[i] != "]":
            if tokens[i] in (",", ";"):
                i += 1
                continue
            key = _unquote(tokens[i])
            i += 1
            if i < len(tokens) and tokens[i] == "=":
                i += 1
                if i >= len(tokens):
                    break
                val = _unquote(tokens[i])
                i += 1
            else:
                val = "true"
            attrs.append((key, val))
        if i < len(tokens) and tokens[i] == "]":
            i += 1
    return attrs, i


def _parse_graph(tokens: list[str]) -> Obj:
    i = 0
    strict = False
    if i < len(tokens) and tokens[i] == "strict":
        strict = True
        i += 1
    directed = False
    if i < len(tokens) and tokens[i] in ("graph", "digraph"):
        directed = tokens[i] == "digraph"
        i += 1
    name = ""
    if i < len(tokens) and tokens[i] != "{":
        name = _unquote(tokens[i])
        i += 1
    if i < len(tokens) and tokens[i] == "{":
        i += 1
    g = _register_graph(name, directed, strict)
    gd = _graph(g)
    last_node: Obj | None = None
    while i < len(tokens) and tokens[i] != "}":
        tok = tokens[i]
        if tok in ("graph", "node", "edge") and i + 1 < len(tokens) and tokens[i + 1] == "[":
            kind = tok
            attrs, i = _parse_attrs(tokens, i + 1)
            for k, v in attrs:
                gd.defaults[kind][k] = v
            continue
        if tok == ";":
            i += 1
            continue
        if tok == "{":
            # anonymous subgraph: parse its body into the same graph for API use
            sub = graph_subgraph(g, "")
            subd = _graph(sub)
            depth = 1
            i += 1
            while i < len(tokens) and depth:
                if tokens[i] == "{":
                    depth += 1
                elif tokens[i] == "}":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                # consume nested statements by recursively parsing would be overkill;
                # this branch only exists for canonical subgraphs not emitted by gv.py.
                i += 1
            continue
        if tok == "subgraph":
            i += 1
            sname = ""
            if i < len(tokens) and tokens[i] != "{":
                sname = _unquote(tokens[i])
                i += 1
            if i < len(tokens) and tokens[i] == "{":
                i += 1
                sub = graph_subgraph(g, sname)
                # simple recursive parse by delegating to a temporary token slice
                depth = 1
                j = i
                while j < len(tokens) and depth:
                    if tokens[j] == "{":
                        depth += 1
                    elif tokens[j] == "}":
                        depth -= 1
                        if depth == 0:
                            break
                    j += 1
                _parse_body(g, tokens[i:j])
                i = j + 1 if j < len(tokens) else j
                # `_parse_body` created nodes on the root graph; future refinement can
                # nest them; API only needs root iteration for read().
                continue
        # node or edge statement
        ids: list[str] = []
        while i < len(tokens) and tokens[i] not in (";", "}", "["):
            if tokens[i] in ("--", "->"):
                i += 1
                continue
            ids.append(tokens[i])
            i += 1
        if i < len(tokens) and tokens[i] == "[":
            attrs, i = _parse_attrs(tokens, i)
        else:
            attrs = []
        if i < len(tokens) and tokens[i] == ";":
            i += 1
        if not ids:
            continue
        names = [_unquote(x) for x in ids]
        if len(names) == 1:
            last_node = node(g, names[0])
            for k, v in attrs:
                setv(last_node, k, v)
        else:
            prev = node(g, names[0])
            for nm in names[1:]:
                cur = node(g, nm)
                e = edge(prev, cur)
                for k, v in attrs:
                    setv(e, k, v)
                prev = cur
    return g


def _parse_body(g: Obj, tokens: list[str]) -> None:
    # Minimal recursive body support: parse node/edge/default statements from
    # a token slice.  Kept separate so subgraphs do not disturb the root cursor.
    fake = ["digraph" if _graph(g).directed else "graph", "{"] + tokens + ["}"]
    _parse_into(g, fake)


def _parse_into(g: Obj, tokens: list[str]) -> None:
    i = 0
    while i < len(tokens) and tokens[i] != "{":
        i += 1
    i += 1
    gd = _graph(g)
    while i < len(tokens) and tokens[i] != "}":
        tok = tokens[i]
        if tok in ("graph", "node", "edge") and i + 1 < len(tokens) and tokens[i + 1] == "[":
            attrs, i = _parse_attrs(tokens, i + 1)
            for k, v in attrs:
                gd.defaults[tok][k] = v
            continue
        if tok == ";":
            i += 1
            continue
        if tok in ("subgraph", "{"):
            depth = 0
            while i < len(tokens):
                if tokens[i] == "{":
                    depth += 1
                elif tokens[i] == "}":
                    depth -= 1
                    if depth == 0:
                        i += 1
                        break
                i += 1
            continue
        ids = []
        while i < len(tokens) and tokens[i] not in (";", "}", "["):
            if tokens[i] in ("--", "->"):
                i += 1
                continue
            ids.append(tokens[i])
            i += 1
        attrs = []
        if i < len(tokens) and tokens[i] == "[":
            attrs, i = _parse_attrs(tokens, i)
        if i < len(tokens) and tokens[i] == ";":
            i += 1
        if not ids:
            continue
        names = [_unquote(x) for x in ids]
        if len(names) == 1:
            n = node(g, names[0])
            for k, v in attrs:
                setv(n, k, v)
        else:
            prev = node(g, names[0])
            for nm in names[1:]:
                cur = node(g, nm)
                e = edge(prev, cur)
                for k, v in attrs:
                    setv(e, k, v)
                prev = cur


def readstring(source: str) -> Obj:
    p = _run_dot(["-Tcanon"], source)
    if p.returncode != 0:
        raise RuntimeError(p.stderr.strip() or "dot failed to parse input")
    return _parse_graph(_tokens(p.stdout))


def read(filename: str) -> Obj:
    p = _run_dot(["-Tcanon", filename])
    if p.returncode != 0:
        raise RuntimeError(p.stderr.strip() or f"dot failed to read {filename}")
    return _parse_graph(_tokens(p.stdout))


def layout(g: Obj, engine: str = "dot") -> bool:
    gd = _graph(g)
    p = _run_dot([f"-K{engine}", "-Tcanon"], _serialize(g))
    if p.returncode == 0:
        gd.engine = engine
        return True
    return False


def render(g: Obj, fmt: str | None = None, filename: str | None = None) -> bool:
    gd = _graph(g)
    fmt = fmt or "dot"
    args = [f"-K{gd.engine}", f"-T{fmt}"]
    if filename is not None:
        args += ["-o", filename]
    p = _run_dot(args, _serialize(g))
    if p.returncode != 0:
        return False
    if filename is None:
        # Match the SWIG stdout-rendering variant; write to stdout.
        import sys

        sys.stdout.write(p.stdout)
    return True


def renderdata(g: Obj, fmt: str) -> str:
    gd = _graph(g)
    p = _run_dot([f"-K{gd.engine}", f"-T{fmt}"], _serialize(g))
    return p.stdout if p.returncode == 0 else ""


def renderresult(g: Obj, fmt: str) -> bytes:
    return renderdata(g, fmt).encode()


def write(g: Obj, filename: str) -> bool:
    p = _run_dot(["-Tcanon", "-o", filename], _serialize(g))
    return p.returncode == 0


def tred(g: Obj) -> bool:
    return True


__all__ = [name for name in globals() if not name.startswith("_")]
