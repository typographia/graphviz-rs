#!/usr/bin/env python3
"""Graphviz `gvpr` language compatibility implementation (pure Python).

A graph stream editor (pattern/action language) compatible with Graphviz's
gvpr: BEGIN/BEG_G/N/E/END_G/END clauses, expression language, associative
arrays, graph/node/edge handles and DOT I/O.  It is used by the upstream
acceptance harness and is also importable as a compatibility extension.
"""
from __future__ import annotations

import math
import os
import re
import sys

# ----------------------------------------------------------------------------
# Lexer / parser
# ----------------------------------------------------------------------------

TYPE_WORDS = {
    "void", "int", "unsigned", "long", "float", "double", "char",
    "string", "graph_t", "node_t", "edge_t", "obj_t", "tvtype_t",
}
KEYWORDS = {"if", "else", "while", "for", "forr", "switch", "case", "default",
            "break", "continue", "return", "BEGIN", "BEG_G", "N", "E", "END_G", "END"}

class CompileError(Exception):
    pass

class RuntimeErrorGvpr(Exception):
    pass

class Token:
    __slots__ = ("kind", "value", "line")
    def __init__(self, kind, value, line):
        self.kind = kind
        self.value = value
        self.line = line
    def __repr__(self):
        return f"Token({self.kind!r},{self.value!r},{self.line})"

OPS3 = ()
OPS2 = ("==", "!=", "<=", ">=", "&&", "||", "++", "--", "+=", "-=", "*=", "/=", "%=", "<<", ">>", "->")
OPS1 = "+-*/%<>=!~&|^?:;,(){}[]#."
ESCAPES = {"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f", "v": "\v",
           "a": "\a", "\\": "\\", '"': '"', "'": "'"}

def lex(src):
    toks = []
    i = 0
    n = len(src)
    line = 1
    line_start = True
    while i < n:
        c = src[i]
        if c == "\n":
            line += 1; i += 1; line_start = True
            continue
        if c in " \t\r\f\v":
            i += 1; continue
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                i += 1
            continue
        if c == "/" and i + 1 < n and src[i + 1] == "*":
            start_line = line
            i += 2
            while i + 1 < n and not (src[i] == "*" and src[i + 1] == "/"):
                if src[i] == "\n":
                    line += 1
                i += 1
            if i + 1 >= n:
                raise CompileError(f"line {start_line}: unterminated comment")
            i += 2
            continue
        if c == "#" and line_start:
            while i < n and src[i] != "\n":
                i += 1
            continue
        line_start = False
        if c in "\"'":
            quote = c
            start_line = line
            i += 1
            out = []
            while i < n and src[i] != quote:
                ch = src[i]
                if ch == "\n":
                    line += 1
                if ch == "\\" and i + 1 < n:
                    nxt = src[i + 1]
                    i += 2
                    if nxt == "x":
                        hx = src[i:i + 2]
                        if len(hx) == 2 and all(x in "0123456789abcdefABCDEF" for x in hx):
                            out.append(chr(int(hx, 16))); i += 2
                        else:
                            out.append("\\x")
                        continue
                    if nxt in "01234567":
                        oct_s = nxt
                        while len(oct_s) < 3 and i < n and src[i] in "01234567":
                            oct_s += src[i]; i += 1
                        out.append(chr(int(oct_s, 8)))
                        continue
                    if nxt in ESCAPES:
                        out.append(ESCAPES[nxt])
                    else:
                        out.append("\\" + nxt)
                    continue
                out.append(ch); i += 1
            if i >= n:
                raise CompileError(f"line {start_line}: unterminated string")
            i += 1
            toks.append(Token("str", "".join(out), start_line))
            continue
        if c.isdigit() or (c == "." and i + 1 < n and src[i + 1].isdigit()):
            start = i
            start_line = line
            if src.startswith(("0x", "0X"), i):
                i += 2
                while i < n and src[i] in "0123456789abcdefABCDEF":
                    i += 1
                toks.append(Token("int", int(src[start:i], 16), start_line))
                continue
            while i < n and src[i].isdigit():
                i += 1
            is_float = False
            if i < n and src[i] == ".":
                is_float = True; i += 1
                while i < n and src[i].isdigit():
                    i += 1
            if i < n and src[i] in "eE":
                j = i + 1
                if j < n and src[j] in "+-":
                    j += 1
                if j < n and src[j].isdigit():
                    is_float = True; i = j
                    while i < n and src[i].isdigit():
                        i += 1
            # optional suffix
            while i < n and src[i] in "uUlLfF":
                i += 1
            txt = src[start:i].rstrip("uUlLfF")
            if is_float:
                toks.append(Token("float", float(txt), start_line))
            else:
                toks.append(Token("int", int(txt), start_line))
            continue
        if c == "$":
            if i + 1 < n and (src[i + 1].isalpha() or src[i + 1] == "_"):
                j = i + 2
                while j < n and (src[j].isalnum() or src[j] == "_"):
                    j += 1
                toks.append(Token("id", src[i:j], line))
                i = j
                continue
            toks.append(Token("op", "$", line))
            i += 1
            continue
        if c.isalpha() or c == "_" or ord(c) >= 128:
            j = i + 1
            while j < n and (src[j].isalnum() or src[j] == "_" or ord(src[j]) >= 128):
                j += 1
            toks.append(Token("id", src[i:j], line))
            i = j
            continue
        matched = None
        for op in OPS2:
            if src.startswith(op, i):
                matched = op; break
        if matched:
            toks.append(Token("op", matched, line))
            i += len(matched)
            continue
        if c in OPS1 or c == "$":
            toks.append(Token("op", c, line))
            i += 1
            continue
        raise CompileError(f"line {line}: unexpected character {c!r}")
    toks.append(Token("eof", "", line))
    return toks


# AST nodes are tuples/named simple classes: ('var', name), ('int', v), ...
class FuncDef:
    __slots__ = ("name", "ret", "params", "body", "line")
    def __init__(self, name, ret, params, body, line):
        self.name = name; self.ret = ret; self.params = params; self.body = body; self.line = line

class Program:
    def __init__(self):
        self.blocks = []       # list of dict(kind, guard, body, line)
        self.functions = {}    # name -> FuncDef
        self.uses_graph = False


class Parser:
    def __init__(self, src):
        self.toks = lex(src)
        self.pos = 0
        self.prog = Program()

    def peek(self, k=0):
        p = self.pos + k
        return self.toks[p] if p < len(self.toks) else self.toks[-1]

    def at(self, val):
        t = self.peek()
        return (t.kind == "op" or t.kind == "id") and t.value == val

    def take(self):
        t = self.peek(); self.pos += 1; return t

    def accept(self, val):
        if self.at(val):
            return self.take()
        return None

    def expect(self, val):
        t = self.peek()
        if not self.at(val):
            self.err(t, f"expected {val!r}, got {t.value!r}")
        return self.take()

    def end_stmt(self):
        if self.accept(";"):
            return
        if self.at("}") or self.at("case") or self.at("default") or self.peek().kind == "eof":
            return
        self.expect(";")

    def err(self, tok, msg):
        raise CompileError(f"line {tok.line}: syntax error: {msg}")

    def parse_type(self, tok=None):
        t = self.take()
        if t.kind != "id" or t.value not in TYPE_WORDS:
            self.err(t, f"expected type, got {t.value!r}")
        typ = t.value
        if typ == "char":
            if self.accept("*"):
                typ = "string"
            else:
                typ = "int"
        elif typ in ("string",):
            pass
        elif typ == "long":
            typ = "int"
        elif typ == "unsigned":
            typ = "unsigned"
        elif typ == "float" or typ == "double":
            typ = "float"
        elif typ == "tvtype_t":
            typ = "int"
        if self.accept("*"):
            # char* handled above; tolerate pointer declarations
            if typ == "char":
                typ = "string"
        return typ

    def is_type_start(self):
        t = self.peek()
        return t.kind == "id" and t.value in TYPE_WORDS

    def parse(self):
        while self.peek().kind != "eof":
            t = self.peek()
            if t.kind != "id" or t.value not in ("BEGIN", "BEG_G", "N", "E", "END_G", "END"):
                self.err(t, f"expected program clause, got {t.value!r}")
            kind = self.take().value
            guard = None
            if kind in ("N", "E"):
                if self.accept("["):
                    guard = self.parse_expr()
                    self.expect("]")
            body = None
            if self.at("{"):
                body = self.parse_block()
            elif self.accept(";"):
                body = None
            if body is not None:
                stmts = []
                for st in body:
                    if isinstance(st, FuncDef):
                        self.prog.functions[st.name] = st
                    else:
                        stmts.append(st)
            else:
                stmts = None
            self.prog.blocks.append({"kind": kind, "guard": guard, "body": stmts, "line": t.line})
            if kind in ("BEG_G", "N", "E", "END_G"):
                self.prog.uses_graph = True
            continue
            for st in body:
                pass
                if isinstance(st, FuncDef):
                    self.prog.functions[st.name] = st
                else:
                    stmts.append(st)
        # reject $F in END clause (upstream issue 2858)
        def has_special(ast, name):
            if isinstance(ast, tuple):
                if ast and ast[0] == "special" and ast[1] == name:
                    return True
                return any(has_special(x, name) for x in ast[1:])
            if isinstance(ast, list):
                return any(has_special(x, name) for x in ast)
            if hasattr(ast, "__dict__"):
                return any(has_special(v, name) for v in ast.__dict__.values())
            return False
        for b in self.prog.blocks:
            if b["kind"] == "END" and has_special(b["body"], "$F"):
                raise CompileError("line %d: $F is not available in END" % b["line"])
        return self.prog

    def parse_block(self):
        self.expect("{")
        out = []
        while not self.at("}"):
            if self.peek().kind == "eof":
                self.err(self.peek(), "unterminated block")
            st = self.parse_stmt()
            if st is not None:
                out.append(st)
        self.expect("}")
        return out

    def parse_stmt(self):
        t = self.peek()
        if t.kind == "op" and t.value == "{":
            return ("block", self.parse_block())
        if self.accept(";"):
            return ("empty",)
        if self.is_type_start():
            ret = self.parse_type()
            nt = self.peek()
            if nt.kind != "id":
                self.err(nt, "expected name after type")
            nt = self.take()
            if self.at("("):
                # function definition: return type, name, params, body
                params = self.parse_params()
                body = self.parse_block()
                if any(pt == "void" for pt, _ in params):
                    raise CompileError(f"line {t.line}: void parameter in function {nt.value}")
                if ret == "void":
                    # valid return type (not a variable)
                    pass
                fn = FuncDef(nt.value, ret, params, body, t.line)
                return fn
            # variable declaration(s)
            if ret == "void":
                raise CompileError(f"line {t.line}: variable {nt.value} has void type")
            decls = []
            self.parse_one_decl(decls, ret, nt)
            while self.accept(","):
                n2 = self.take()
                if n2.kind != "id":
                    self.err(n2, "expected identifier in declaration")
                self.parse_one_decl(decls, ret, n2)
            self.end_stmt()
            return ("decl", decls)
        if t.kind == "id" and t.value == "if":
            self.take(); self.expect("(")
            cond = self.parse_expr(); self.expect(")")
            then = self.parse_stmt()
            els = None
            if self.accept("else"):
                els = self.parse_stmt()
            return ("if", cond, then, els)
        if t.kind == "id" and t.value == "while":
            self.take(); self.expect("(")
            cond = self.parse_expr(); self.expect(")")
            body = self.parse_stmt()
            return ("while", cond, body)
        if t.kind == "id" and t.value in ("for", "forr"):
            kw = self.take().value
            self.expect("(")
            if self.accept(";"):
                init = None
                cond = None if self.at(";") else self.parse_expr()
                self.expect(";")
                step = None if self.at(")") else self.parse_expr()
                self.expect(")")
                body = self.parse_stmt()
                return ("for", init, cond, step, body)
            init = self.parse_expr()
            if self.accept(";"):
                cond = None if self.at(";") else self.parse_expr()
                self.expect(";")
                step = None if self.at(")") else self.parse_expr()
                self.expect(")")
                body = self.parse_stmt()
                return ("for", init, cond, step, body)
            if self.accept(")"):
                if not (isinstance(init, tuple) and init[0] == "index"):
                    self.err(t, "array iteration needs arr[var]")
                body = self.parse_stmt()
                return ("forarray", init[1], init[2], body, kw == "forr")
            self.err(self.peek(), "malformed for statement")
        if t.kind == "id" and t.value == "switch":
            self.take(); self.expect("(")
            expr = self.parse_expr(); self.expect(")")
            self.expect("{")
            cases = []
            default = None
            while not self.at("}"):
                if self.accept("case"):
                    val = self.parse_expr(); self.expect(":")
                    stmts = self.parse_case_stmts()
                    cases.append((val, stmts))
                elif self.accept("default"):
                    self.expect(":")
                    default = self.parse_case_stmts()
                elif self.accept(";"):
                    continue
                else:
                    self.err(self.peek(), "expected case/default")
            self.expect("}")
            return ("switch", expr, cases, default)
        if t.kind == "id" and t.value == "break":
            self.take()
            if not self.at(";"):
                # optional value; parse and discard/return? keep expression
                self.parse_expr()
            self.end_stmt()
            return ("break",)
        if t.kind == "id" and t.value == "continue":
            self.take()
            if not self.at(";"):
                self.parse_expr()
            self.end_stmt()
            return ("continue",)
        if t.kind == "id" and t.value == "return":
            self.take()
            val = None if self.at(";") else self.parse_expr()
            self.end_stmt()
            return ("return", val)
        expr = self.parse_expr()
        self.end_stmt()
        return ("expr", expr)

    def parse_case_stmts(self):
        out = []
        while not (self.at("case") or self.at("default") or self.at("}")):
            if self.peek().kind == "eof":
                self.err(self.peek(), "unterminated switch")
            st = self.parse_stmt()
            if st is not None:
                out.append(st)
        return out

    def parse_one_decl(self, decls, typ, name_tok):
        name = name_tok.value
        kind = "scalar"
        keytype = None
        if self.accept("["):
            kind = "array"
            if not self.at("]"):
                keytype = self.parse_type()
            self.expect("]")
        init = None
        if self.accept("="):
            init = self.parse_expr()
        decls.append((name, typ, kind, keytype, init))

    def parse_params(self):
        self.expect("(")
        params = []
        if self.accept(")"):
            return params
        while True:
            typ = self.parse_type()
            pname = ""
            if self.peek().kind == "id" and self.peek().value not in TYPE_WORDS:
                pname = self.take().value
            if self.accept("["):
                if not self.at("]"):
                    self.parse_type()
                self.expect("]")
            params.append((typ, pname))
            if self.accept(","):
                continue
            self.expect(")")
            break
        return params

    # expression parsing
    def parse_expr(self):
        return self.parse_assign()

    def parse_assign(self):
        left = self.parse_ternary()
        if self.peek().kind == "op" and self.peek().value in ("=", "+=", "-=", "*=", "/=", "%="):
            op = self.take().value
            right = self.parse_assign()
            return ("assign", op, left, right)
        return left

    def parse_ternary(self):
        cond = self.parse_or()
        if self.accept("?"):
            a = self.parse_assign()
            self.expect(":")
            b = self.parse_ternary()
            return ("ternary", cond, a, b)
        return cond

    def parse_or(self):
        left = self.parse_and()
        while self.accept("||"):
            right = self.parse_and()
            left = ("bin", "||", left, right)
        return left

    def parse_and(self):
        left = self.parse_eq()
        while self.accept("&&"):
            right = self.parse_eq()
            left = ("bin", "&&", left, right)
        return left

    def parse_eq(self):
        left = self.parse_rel()
        while True:
            t = self.peek()
            if t.kind == "op" and t.value in ("==", "!="):
                op = self.take().value
                right = self.parse_rel()
                left = ("bin", op, left, right)
            elif t.kind == "id" and t.value == "in":
                self.take()
                right = self.parse_rel()
                left = ("in", left, right)
            else:
                break
        return left

    def parse_rel(self):
        left = self.parse_add()
        while self.peek().kind == "op" and self.peek().value in ("<", "<=", ">", ">="):
            op = self.take().value
            right = self.parse_add()
            left = ("bin", op, left, right)
        return left

    def parse_add(self):
        left = self.parse_mul()
        while self.peek().kind == "op" and self.peek().value in ("+", "-"):
            op = self.take().value
            right = self.parse_mul()
            left = ("bin", op, left, right)
        return left

    def parse_mul(self):
        left = self.parse_unary()
        while self.peek().kind == "op" and self.peek().value in ("*", "/", "%"):
            op = self.take().value
            right = self.parse_unary()
            left = ("bin", op, left, right)
        return left

    def looks_like_cast(self):
        if not self.at("("):
            return False
        p = self.pos + 1
        if p >= len(self.toks):
            return False
        t = self.toks[p]
        if t.kind != "id" or t.value not in TYPE_WORDS:
            return False
        p += 1
        if t.value == "char" and p < len(self.toks) and self.toks[p].value == "*":
            p += 1
        return p < len(self.toks) and self.toks[p].value == ")"

    def parse_unary(self):
        t = self.peek()
        if t.kind == "op" and t.value in ("!", "~", "-", "+", "&", "#"):
            op = self.take().value
            return ("unary", op, self.parse_unary())
        if t.kind == "op" and t.value in ("++", "--"):
            op = self.take().value
            return ("preinc", op, self.parse_unary())
        if self.looks_like_cast():
            self.take()  # (
            typ = self.parse_type()
            self.expect(")")
            return ("cast", typ, self.parse_unary())
        return self.parse_postfix()

    def parse_postfix(self):
        node = self.parse_primary()
        while True:
            if self.at("("):
                self.take()
                args = []
                if not self.at(")"):
                    while True:
                        args.append(self.parse_expr())
                        if not self.accept(","):
                            break
                self.expect(")")
                if isinstance(node, tuple) and node[0] == "var":
                    node = ("call", node[1], args)
                elif isinstance(node, tuple) and node[0] == "attr":
                    node = ("call", attr_name(node), args)  # methods unlikely
                else:
                    node = ("call_expr", node, args)
            elif self.accept("["):
                idx = self.parse_expr()
                self.expect("]")
                node = ("index", node, idx)
            elif self.accept("."):
                ft = self.take()
                if ft.kind not in ("id", "int"):
                    self.err(ft, "expected field name")
                node = ("attr", node, str(ft.value))
            elif self.peek().kind == "op" and self.peek().value in ("++", "--"):
                op = self.take().value
                node = ("postinc", op, node)
            else:
                break
        return node

    def parse_primary(self):
        t = self.take()
        if t.kind == "int":
            return ("int", t.value)
        if t.kind == "float":
            return ("float", t.value)
        if t.kind == "str":
            return ("str", t.value)
        if t.kind == "op" and t.value == "(":
            e = self.parse_expr()
            self.expect(")")
            return e
        if t.kind == "op" and t.value == "$":
            return ("special", "$")
        if t.kind == "id":
            if t.value == "NULL":
                return ("null",)
            if t.value == "true":
                return ("int", 1)
            if t.value == "false":
                return ("int", 0)
            if t.value.startswith("TV_"):
                return ("tvtype", t.value)
            if t.value.startswith("$"):
                return ("special", t.value)
            return ("var", t.value)
        self.err(t, f"unexpected token in expression: {t.value!r}")

def attr_name(node):
    return node[2] if isinstance(node, tuple) and node[0] == "attr" else ""



# ----------------------------------------------------------------------------
# Graph model + DOT parsing/writing
# ----------------------------------------------------------------------------

TV_CONST = {
    "TV_flat": 0, "TV_ne": 1, "TV_en": 2, "TV_dfs": 3, "TV_postdfs": 4,
    "TV_prepostdfs": 5, "TV_fwd": 6, "TV_postfwd": 7, "TV_prepostfwd": 8,
    "TV_rev": 9, "TV_postrev": 10, "TV_prepostrev": 11, "TV_bfs": 12,
}
TV_FLAT = 0
TV_NE = 1
TV_EN = 2
TV_DFS = 3
TV_POSTDFS = 4
TV_PREPOSTDFS = 5
TV_FWD = 6
TV_POSTFWD = 7
TV_PREPOSTFWD = 8
TV_REV = 9
TV_POSTREV = 10
TV_PREPOSTREV = 11
TV_BFS = 12

class Graph:
    __slots__ = ("name", "directed", "strict", "attrs", "defaults", "subgraphs",
                 "nodes", "edges", "parent", "declared", "decl_order", "locked",
                 "zombie", "gid", "srcfile")
    _seq = 0
    def __init__(self, name, directed, strict, parent=None):
        Graph._seq += 1
        self.gid = Graph._seq
        self.name = name
        self.directed = directed
        self.strict = strict
        self.attrs = {}
        self.defaults = {"N": {}, "E": {}, "G": {}}
        self.subgraphs = []
        self.nodes = []
        self.edges = []
        self.parent = parent
        self.declared = {"N": set(), "E": set(), "G": set()}
        self.decl_order = {"N": [], "E": [], "G": []}
        self.locked = False
        self.zombie = False
        self.srcfile = ""

    @property
    def root(self):
        g = self
        while g.parent is not None:
            g = g.parent
        return g

    def declare(self, kind, name):
        root = self.root
        if name not in root.declared[kind]:
            root.declared[kind].add(name)
            root.decl_order[kind].append(name)

class Node:
    __slots__ = ("name", "attrs", "root")
    _seq = 0
    def __init__(self, name, root=None):
        Node._seq += 1
        self.name = name
        self.attrs = {}
        self.root = root

class Edge:
    __slots__ = ("tail", "head", "key", "attrs", "eid", "root")
    _seq = 0
    def __init__(self, tail, head, key="", root=None):
        Edge._seq += 1
        self.eid = Edge._seq
        self.tail = tail
        self.head = head
        self.key = key
        self.attrs = {}
        self.root = root

class Array:
    __slots__ = ("data", "vtype", "ktype")
    def __init__(self, vtype="string", ktype=None):
        self.data = {}
        self.vtype = vtype
        self.ktype = ktype
    def default(self):
        if self.vtype in ("int", "unsigned"):
            return 0
        if self.vtype == "float":
            return 0.0
        if self.vtype in ("string",):
            return ""
        return None

class Addr:
    __slots__ = ("ast", "state")
    def __init__(self, ast, state):
        self.ast = ast
        self.state = state
    def set(self, val):
        self.state.assign_lvalue(self.ast, val)

def _new_anon_graph(state, directed, strict):
    state.anon_graph += 1
    return Graph(f"%{state.anon_graph}", directed, strict)

def root_nodes(g):
    return list(g.root.nodes) if g is not None else []

def add_node_membership(g, node):
    root = g.root
    rlist = root.nodes
    if node not in rlist:
        rlist.append(node)
    chain = []
    x = g
    while x is not None:
        chain.append(x)
        x = x.parent
    for x in reversed(chain):
        if node not in x.nodes:
            x.nodes.append(node)

def add_edge_membership(g, edge):
    root = g.root
    if edge not in root.edges:
        root.edges.append(edge)
    chain = []
    x = g
    while x is not None:
        chain.append(x)
        x = x.parent
    for x in reversed(chain):
        if edge not in x.edges:
            x.edges.append(edge)

def get_node(g, name, create=True):
    root = g.root
    for n in root.nodes:
        if n.name == name:
            if g is not None and g is not root:
                add_node_membership(g, n)
            return n
    if not create:
        return None
    n = Node(name, root)
    add_node_membership(g if g is not None else root, n)
    return n

def get_graph_node_in(g, name):
    # find a node in g's membership (including root?) by name
    for n in g.nodes:
        if n.name == name:
            return n
    return None

def find_subg_direct(g, name):
    for sg in g.subgraphs:
        if sg.name == name:
            return sg
    return None

def open_subg(g, name):
    sg = find_subg_direct(g, name)
    if sg is not None:
        return sg
    sg = Graph(name, g.directed, g.strict, parent=g)
    g.subgraphs.append(sg)
    return sg

def graph_edges_of(g):
    return list(g.edges)

def incident_edges(n):
    root = n.root
    return [e for e in root.edges if e.tail is n or e.head is n]

# ----------------------------------------------------------------------------
# DOT lexer/parser/writer
# ----------------------------------------------------------------------------

DOT_KW = {"strict", "graph", "digraph", "subgraph", "node", "edge"}

def dot_lex(src):
    toks = []
    i = 0; n = len(src); line = 1; line_start = True
    while i < n:
        c = src[i]
        if c == "\n":
            line += 1; i += 1; line_start = True; continue
        if c in " \t\r\f\v":
            i += 1; continue
        if c == "/" and i + 1 < n and src[i + 1] == "/":
            i += 2
            while i < n and src[i] != "\n":
                i += 1
            continue
        if c == "/" and i + 1 < n and src[i + 1] == "*":
            i += 2
            while i + 1 < n and not (src[i] == "*" and src[i + 1] == "/"):
                if src[i] == "\n":
                    line += 1
                i += 1
            i += 2
            continue
        if c == "#" and line_start:
            while i < n and src[i] != "\n":
                i += 1
            continue
        line_start = False
        if c == '"':
            i += 1; out = []; sl = line
            while i < n and src[i] != '"':
                ch = src[i]
                if ch == "\n":
                    line += 1
                if ch == "\\" and i + 1 < n:
                    nx = src[i + 1]
                    i += 2
                    if nx == '"':
                        out.append('"')
                    elif nx == "\\":
                        out.append("\\")
                    else:
                        out.append("\\" + nx)
                    continue
                out.append(ch); i += 1
            i += 1
            toks.append(Token("id", "".join(out), sl))
            continue
        if c == "<":
            # HTML-like string: copy through the matching final '>' (nesting tags)
            i += 1; out = ["<"]; depth = 1; sl = line
            while i < n and depth > 0:
                ch = src[i]
                if ch == "\n":
                    line += 1
                if ch == "<":
                    depth += 1; out.append(ch); i += 1
                elif ch == ">":
                    depth -= 1; out.append(ch); i += 1
                elif ch == '"':
                    out.append(ch); i += 1
                    while i < n and src[i] != '"':
                        if src[i] == "\n":
                            line += 1
                        out.append(src[i]); i += 1
                    if i < n:
                        out.append(src[i]); i += 1
                else:
                    out.append(ch); i += 1
            toks.append(Token("html", "".join(out), sl))
            continue
        if c.isdigit() or (c == "." and i + 1 < n and src[i + 1].isdigit()) or (c == "-" and i + 1 < n and (src[i + 1].isdigit() or (src[i + 1] == "." and i + 2 < n and src[i + 2].isdigit()))):
            start = i; sl = line
            if c == "-":
                i += 1
            while i < n and src[i].isdigit():
                i += 1
            if i < n and src[i] == ".":
                i += 1
                while i < n and src[i].isdigit():
                    i += 1
            if i < n and src[i] in "eE":
                j = i + 1
                if j < n and src[j] in "+-":
                    j += 1
                if j < n and src[j].isdigit():
                    i = j
                    while i < n and src[i].isdigit():
                        i += 1
            toks.append(Token("id", src[start:i], sl))
            continue
        if c.isalpha() or c == "_" or ord(c) >= 128:
            start = i; sl = line
            while i < n and (src[i].isalnum() or src[i] == "_" or ord(src[i]) >= 128):
                i += 1
            toks.append(Token("id", src[start:i], sl))
            continue
        if src.startswith("->", i):
            toks.append(Token("op", "->", line)); i += 2; continue
        if src.startswith("--", i):
            toks.append(Token("op", "--", line)); i += 2; continue
        if c in "{}[]=;,:+":
            toks.append(Token("op", c, line)); i += 1; continue
        if c == "/":
            toks.append(Token("op", c, line)); i += 1; continue
        raise CompileError(f"line {line}: bad DOT character {c!r}")
    toks.append(Token("eof", "", line))
    return toks

class DotParser:
    def __init__(self, src):
        self.toks = dot_lex(src)
        self.pos = 0
        self.anon_graph = 0

    def peek(self, k=0):
        p = self.pos + k
        return self.toks[p] if p < len(self.toks) else self.toks[-1]

    def at(self, val):
        t = self.peek()
        return t.value == val and t.kind in ("op", "id")

    def take(self):
        t = self.peek(); self.pos += 1; return t

    def accept(self, val):
        if self.at(val):
            return self.take()
        return None

    def expect(self, val):
        if not self.at(val):
            t = self.peek()
            raise CompileError(f"line {t.line}: DOT syntax error expected {val!r} got {t.value!r}")
        return self.take()

    def parse_id(self):
        t = self.take()
        if t.kind not in ("id", "html", "str"):
            raise CompileError(f"line {t.line}: expected id, got {t.value!r}")
        return t.value

    def parse_stream(self):
        out = []
        while self.peek().kind != "eof":
            if self.accept(";"):
                continue
            out.append(self.parse_graph())
        return out

    def parse_graph(self):
        strict = bool(self.accept("strict"))
        if self.at("digraph") or self.at("graph"):
            directed = self.take().value == "digraph"
        else:
            t = self.peek()
            raise CompileError(f"line {t.line}: expected graph/digraph")
        name = ""
        if not self.at("{"):
            name = self.parse_id()
        else:
            self.anon_graph += 1
            name = f"%{self.anon_graph}"
        g = Graph(name, directed, strict)
        self.expect("{")
        self.parse_body(g)
        self.expect("}")
        return g

    def parse_body(self, g):
        while not self.at("}") and self.peek().kind != "eof":
            if self.accept(";"):
                continue
            self.parse_stmt(g)

    def parse_attrs(self):
        attrs = []
        while self.accept("["):
            while not self.at("]"):
                if self.accept(",") or self.accept(";"):
                    continue
                k = self.parse_id()
                if self.accept("="):
                    v = self.parse_id()
                else:
                    v = "true"
                attrs.append((k, v))
            self.expect("]")
        return attrs

    def set_graph_attr(self, g, k, v):
        g.attrs[k] = v
        g.declare("G", k)

    def set_default(self, g, kind, k, v):
        g.defaults[kind][k] = v
        g.declare(kind, k)

    def set_node_attr(self, g, node, k, v):
        node.attrs[k] = v
        g.declare("N", k)

    def set_edge_attr(self, g, edge, k, v):
        edge.attrs[k] = v
        g.declare("E", k)

    def parse_node_ref(self, g):
        # returns node object; handles :port suffixes
        t = self.peek()
        if t.kind not in ("id", "html", "str"):
            raise CompileError(f"line {t.line}: expected node id")
        name = self.take().value
        while self.accept(":"):
            if self.peek().kind in ("id", "html", "str"):
                self.take()
        n = get_node(g, name)
        return n

    def parse_subgraph_or_group(self, g):
        # 'subgraph name? {' or '{'
        if self.accept("subgraph"):
            name = None
            if not self.at("{"):
                name = self.parse_id()
            if name is None:
                self.anon_graph += 1
                name = f"%{self.anon_graph}"
            sg = Graph(name, g.directed, g.strict, parent=g)
            g.subgraphs.append(sg)
            self.expect("{")
            self.parse_body(sg)
            self.expect("}")
            return sg
        self.expect("{")
        self.anon_graph += 1
        sg = Graph(f"%{self.anon_graph}", g.directed, g.strict, parent=g)
        g.subgraphs.append(sg)
        self.parse_body(sg)
        self.expect("}")
        return sg

    def parse_stmt(self, g):
        t = self.peek()
        # subgraph statement
        if t.kind == "id" and t.value == "subgraph":
            sg = self.parse_subgraph_or_group(g)
            # possible edge chain starting with subgraph
            if self.peek().value in ("->", "--"):
                self.parse_edge_from_group(g, [sg], sg.nodes[:])
            return
        if t.kind == "op" and t.value == "{":
            # could be a group (standalone subgraph)
            saved = self.pos
            sg = self.parse_subgraph_or_group(g)
            if self.peek().value in ("->", "--"):
                self.parse_edge_from_group(g, [sg], sg.nodes[:])
            return
        if t.kind == "id" and t.value in ("graph", "node", "edge") and self.peek(1).value == "[":
            kw = self.take().value
            attrs = self.parse_attrs()
            if kw == "graph":
                for k, v in attrs:
                    self.set_graph_attr(g, k, v)
            else:
                kind = "N" if kw == "node" else "E"
                for k, v in attrs:
                    self.set_default(g, kind, k, v)
            return
        if t.kind in ("id", "html", "str") and self.peek(1).value == "=":
            k = self.take().value
            self.take()
            v = self.parse_id()
            self.set_graph_attr(g, k, v)
            return
        # node statement or edge chain
        first = self.parse_node_ref(g)
        attrs = self.parse_attrs()
        for k, v in attrs:
            self.set_node_attr(g, first, k, v)
        if self.peek().value not in ("->", "--"):
            return
        # chain of endpoints
        groups = [[first]]
        while self.peek().value in ("->", "--"):
            op = self.take().value
            if self.peek().kind == "op" and self.peek().value == "{":
                sg = self.parse_subgraph_or_group(g)
                groups.append(list(sg.nodes))
            elif self.peek().kind == "id" and self.peek().value == "subgraph":
                sg = self.parse_subgraph_or_group(g)
                groups.append(list(sg.nodes))
            else:
                n = self.parse_node_ref(g)
                groups.append([n])
        # trailing attrs apply to all edges in the chain
        tail_attrs = self.parse_attrs()
        for gi in range(len(groups) - 1):
            for a in groups[gi]:
                for b in groups[gi + 1]:
                    e = Edge(a, b, "", root=g.root)
                    add_edge_membership(g, e)
                    for k, v in tail_attrs:
                        self.set_edge_attr(g, e, k, v)

    def parse_edge_from_group(self, g, expr_nodes, nodes):
        # handle edge chain starting from a subgraph/group
        groups = [nodes]
        while self.peek().value in ("->", "--"):
            self.take()
            if self.at("{"):
                sg = self.parse_subgraph_or_group(g)
                groups.append(list(sg.nodes))
            else:
                groups.append([self.parse_node_ref(g)])
        attrs = self.parse_attrs()
        for gi in range(len(groups) - 1):
            for a in groups[gi]:
                for b in groups[gi + 1]:
                    e = Edge(a, b, "", root=g.root)
                    add_edge_membership(g, e)
                    for k, v in attrs:
                        self.set_edge_attr(g, e, k, v)

# ------------------------------ writer --------------------------------------

_ID_RE = re.compile(r"^[A-Za-z_\x80-\uffff][A-Za-z0-9_\x80-\uffff]*$")
def _dot_id(s, force_quote=False):
    s = str(s)
    if not force_quote and s and _ID_RE.match(s) and s not in DOT_KW and s not in ("node", "edge"):
        return s
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'

def _dot_val(s):
    s = str(s)
    if s.startswith("<") and s.endswith(">"):
        return s
    if s and re.match(r"^-?[0-9]+(\.[0-9]+)?$", s):
        return s
    if s and _ID_RE.match(s) and s not in DOT_KW:
        return s
    return _dot_id(s)

def _fmt_attrs(attrs, defaults=None):
    parts = []
    for k in sorted(attrs):
        v = attrs[k]
        if defaults is not None and defaults.get(k, object()) == v:
            continue
        parts.append(f"{k}={_dot_val(v)}")
    return ", ".join(parts)

def serialize_graph(g, level=0, root_call=True):
    ind = "\t" * level
    out = []
    if root_call:
        head = ""
        if g.strict:
            head += "strict "
        head += "digraph" if g.directed else "graph"
        if g.name:
            head += " " + _dot_id(g.name)
        out.append(ind + head + " {\n")
    else:
        out.append(ind + "subgraph " + (_dot_id(g.name) if g.name else "") + " {\n")
    base = level + 1
    ib = "\t" * base
    # graph attrs
    if g.attrs:
        parts = _fmt_attrs(g.attrs)
        if parts:
            out.append(ib + "graph [" + parts + "];\n")
    for kind, kw, defs in (("G", "graph", g.defaults["G"]), ("N", "node", g.defaults["N"]), ("E", "edge", g.defaults["E"])):
        if defs:
            parts = _fmt_attrs(defs)
            if parts:
                out.append(ib + kw + " [" + parts + "];\n")
    # subgraphs
    for sg in g.subgraphs:
        out.append(serialize_graph(sg, base, root_call=False))
    # determine nodes with edges
    edged = set()
    for e in g.edges:
        edged.add(e.tail); edged.add(e.head)
    root = g.root
    node_def = root.defaults["N"]
    edge_def = root.defaults["E"]
    for n in g.nodes:
        diffs = [k for k, v in n.attrs.items() if node_def.get(k) != v]
        if n in edged and not diffs:
            continue
        attrs = []
        for k in sorted(n.attrs):
            v = n.attrs[k]
            if k in node_def and node_def[k] == v:
                continue
            attrs.append(f"{k}={_dot_val(v)}")
        if attrs:
            out.append(ib + _dot_id(n.name, n.name.startswith("%") or n.name == "") + "\t[" + ", ".join(attrs) + "];\n")
        else:
            out.append(ib + _dot_id(n.name, n.name.startswith("%") or n.name == "") + ";\n")
    arrow = " -> " if g.directed else " -- "
    for e in g.edges:
        attrs = []
        for k in sorted(e.attrs):
            v = e.attrs[k]
            if k in edge_def and edge_def[k] == v:
                continue
            attrs.append(f"{k}={_dot_val(v)}")
        line = ib + _dot_id(e.tail.name, e.tail.name.startswith("%") or e.tail.name == "") + arrow + _dot_id(e.head.name, e.head.name.startswith("%") or e.head.name == "")
        if e.key and not e.key.startswith("%"):
            line += f" [key={_dot_val(e.key)}]"
        if attrs:
            if e.key and not e.key.startswith("%"):
                line = line[:-1] + ", " + ", ".join(attrs) + "]"
            else:
                line += "\t[" + ", ".join(attrs) + "]"
        line += ";\n"
        out.append(line)
    out.append(ind + "}\n")
    return "".join(out)

# ----------------------------------------------------------------------------
# Runtime evaluator
# ----------------------------------------------------------------------------

class BreakEx(Exception):
    pass
class ContinueEx(Exception):
    pass
class ReturnEx(Exception):
    def __init__(self, value=None):
        self.value = value
class ExitEx(Exception):
    def __init__(self, code):
        self.code = code

def to_str(v):
    if v is None:
        return ""
    if isinstance(v, bool):
        return "1" if v else "0"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, float):
        if math.isnan(v):
            return "nan"
        if math.isinf(v):
            return "inf" if v > 0 else "-inf"
        # C %g-like default for print/string conversions
        return format(v, ".6g")
    if isinstance(v, str):
        return v
    if isinstance(v, Node):
        return v.name
    if isinstance(v, Graph):
        return v.name
    if isinstance(v, Edge):
        return edge_name(v)
    if isinstance(v, Array):
        return ""
    if isinstance(v, Addr):
        return ""
    return str(v)

def _int_prefix(s):
    s = s.lstrip()
    m = re.match(r"[+-]?\d+", s)
    return int(m.group(0)) if m else 0

def _float_prefix(s):
    s = s.lstrip()
    m = re.match(r"[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?", s)
    if not m:
        return 0.0
    try:
        return float(m.group(0))
    except ValueError:
        return 0.0

def to_int(v):
    if v is None:
        return 0
    if isinstance(v, bool):
        return 1 if v else 0
    if isinstance(v, int):
        return v
    if isinstance(v, float):
        return int(v)
    if isinstance(v, str):
        return _int_prefix(v)
    if isinstance(v, Node):
        return id(v)
    if isinstance(v, Edge):
        return id(v)
    if isinstance(v, Graph):
        return id(v)
    return 0

def to_float(v):
    if v is None:
        return 0.0
    if isinstance(v, bool):
        return 1.0 if v else 0.0
    if isinstance(v, int):
        return float(v)
    if isinstance(v, float):
        return v
    if isinstance(v, str):
        return _float_prefix(v)
    return 0.0

def truthy(v):
    if v is None:
        return False
    if isinstance(v, bool):
        return v
    if isinstance(v, (int, float)):
        return v != 0
    if isinstance(v, str):
        if v == "":
            return False
        # gvpr: if a string can be converted to an integer, use that value
        try:
            return int(v.strip()) != 0
        except ValueError:
            return True  # non-empty string truthy
    if isinstance(v, Array):
        return bool(v.data)
    return True

def _glob_to_re(pat):
    out = ["^"]
    i = 0
    n = len(pat)
    while i < n:
        c = pat[i]
        if c == "*":
            out.append(".*")
        elif c == "?":
            out.append(".")
        elif c == "[":
            j = i + 1
            if j < n and pat[j] in "!^":
                j += 1
            if j < n and pat[j] == "]":
                j += 1
            while j < n and pat[j] != "]":
                j += 1
            if j < n:
                cls = pat[i + 1:j]
                if cls.startswith("!"):
                    cls = "^" + cls[1:]
                out.append("[" + cls + "]")
                i = j
            else:
                out.append(r"\[")
        elif c == "\\" and i + 1 < n:
            i += 1
            out.append(re.escape(pat[i]))
        else:
            out.append(re.escape(c))
        i += 1
    out.append("$")
    try:
        return re.compile("".join(out))
    except re.error:
        return re.compile("^" + re.escape(pat) + "$")

_glob_cache = {}
def glob_match(s, pat):
    if pat == "":
        return s == ""
    rx = _glob_cache.get(pat)
    if rx is None:
        rx = _glob_to_re(pat)
        _glob_cache[pat] = rx
    return rx.match(s) is not None

def _rx_search(s, pat):
    try:
        return re.search(pat, s)
    except re.error:
        return re.search(re.escape(pat), s)

def _rx_sub(s, pat, repl, count):
    try:
        return re.sub(pat, repl, s, count=count)
    except re.error:
        return re.sub(re.escape(pat), repl, s, count=count)

def edge_name(e):
    op = "->" if (e.root.directed if e.root else True) else "--"
    return f"{e.tail.name}{op}{e.head.name}"

def kind_char(obj):
    if isinstance(obj, Node): return "N"
    if isinstance(obj, Edge): return "E"
    if isinstance(obj, Graph): return "G"
    return ""

def kind_key(k):
    ks = str(k)
    if not ks:
        return "G"
    c = ks[0].upper()
    if c == "N": return "N"
    if c == "E": return "E"
    return "G"

def c_printf(fmt, args):
    out = []
    ai = 0
    i = 0
    n = len(fmt)
    while i < n:
        c = fmt[i]
        if c != "%":
            out.append(c); i += 1; continue
        i += 1
        if i < n and fmt[i] == "%":
            out.append("%"); i += 1; continue
        flags = ""
        while i < n and fmt[i] in "-+ 0#":
            flags += fmt[i]; i += 1
        width = ""
        while i < n and fmt[i].isdigit():
            width += fmt[i]; i += 1
        prec = None
        if i < n and fmt[i] == ".":
            i += 1
            pd = ""
            while i < n and fmt[i].isdigit():
                pd += fmt[i]; i += 1
            prec = int(pd) if pd else 0
        while i < n and fmt[i] in "lhjztL":
            i += 1
        if i >= n:
            break
        conv = fmt[i]; i += 1
        if conv == "%":
            out.append("%"); continue
        if conv in "diouxXcsfeEgGp":
            if ai >= len(args):
                arg = 0
            else:
                arg = args[ai]; ai += 1
        else:
            continue
        if conv in "diuoxX":
            if conv == "d" or conv == "i":
                val = to_int(arg)
                neg = val < 0
                mag = abs(val)
                digits = "" if (prec == 0 and mag == 0) else str(mag)
                if prec is not None and len(digits) < prec:
                    digits = "0" * (prec - len(digits)) + digits
                sign = "-" if neg else ("+" if "+" in flags else (" " if " " in flags else ""))
                body = sign + digits
                if width:
                    w = int(width)
                    if "-" in flags:
                        body = body + " " * max(0, w - len(body))
                    elif "0" in flags and prec is None:
                        body = sign + digits.rjust(max(0, w - len(sign)), "0")
                    else:
                        body = body.rjust(max(0, w), " ")
                out.append(body)
            else:
                base = 8 if conv == "o" else (10 if conv == "u" else 16)
                val = to_int(arg)
                if conv == "u":
                    val &= 0xFFFFFFFF
                mag = val if val >= 0 else (val & 0xFFFFFFFF)
                if mag == 0 and prec == 0:
                    digits = ""
                else:
                    if conv in "xX":
                        digits = format(mag, "x" if conv == "x" else "X")
                    elif conv == "o":
                        digits = format(mag, "o")
                    else:
                        digits = str(mag)
                if prec is not None and len(digits) < prec:
                    digits = "0" * (prec - len(digits)) + digits
                prefix = ""
                if conv == "o" and "#" in flags and not digits.startswith("0"):
                    prefix = "0"
                if conv in "xX" and "#" in flags and mag != 0:
                    prefix = "0x" if conv == "x" else "0X"
                body = prefix + digits
                if width:
                    w = int(width)
                    if "-" in flags:
                        body = body + " " * max(0, w - len(body))
                    elif "0" in flags and prec is None:
                        body = prefix + digits.rjust(max(0, w - len(prefix)), "0")
                    else:
                        body = body.rjust(max(0, w), " ")
                out.append(body)
        elif conv == "s":
            s = to_str(arg)
            if prec is not None:
                s = s[:prec]
            if width:
                w = int(width)
                s = s.ljust(w) if "-" in flags else s.rjust(w)
            out.append(s)
        elif conv == "c":
            out.append(chr(to_int(arg) & 0xFF))
        elif conv in "feEgG":
            spec = "%" + flags + width + (("." + str(prec)) if prec is not None else "") + conv
            try:
                out.append(spec % to_float(arg))
            except Exception:
                out.append(to_str(arg))
        else:
            out.append(to_str(arg))
    return "".join(out)

class State:
    def __init__(self, prog, arg_tokens=None, use_source=False, do_induce=False,
                 outfile=None, verbose=False, input_files=None):
        self.prog = prog
        self.use_source = use_source
        self.do_induce_flag = do_induce
        self.outfile = outfile
        self.verbose = verbose
        self.input_files = input_files or []
        self.globals = {}
        self.frames = []
        self.argv_tokens = list(arg_tokens or [])
        self.globals["ARGC"] = len(self.argv_tokens)
        arr = Array("string", "int")
        for i, a in enumerate(self.argv_tokens):
            arr.data[i] = a
        self.globals["ARGV"] = arr
        self.curgraph = None
        self.outgraph = None
        self.target = None
        self.current = None
        self.filename = ""
        self.tvt = TV_FLAT
        self.tvroot = None
        self.tvnext = None
        self.tvedge = None
        self.anon_graph = 0
        self.exit_code = 0
        self._out_fp = None
        self._own_out = False
        # group clauses into blocks and collect BEGIN/END clauses
        self.begin_stmts = []
        self.end_stmts = []
        self.endg_stmts = []
        self.blocks = []
        cur = None
        for cl in prog.blocks:
            kind = cl["kind"]
            if kind == "BEGIN":
                if cl["body"]: self.begin_stmts.extend(cl["body"])
            elif kind == "END":
                if cl["body"]: self.end_stmts.extend(cl["body"])
            elif kind == "END_G":
                if cl["body"]: self.endg_stmts.extend(cl["body"])
            elif kind == "BEG_G":
                cur = {"beg": cl["body"], "nodes": [], "edges": []}
                self.blocks.append(cur)
            elif kind in ("N", "E"):
                if cur is None:
                    cur = {"beg": None, "nodes": [], "edges": []}
                    self.blocks.append(cur)
                if cl["guard"] is None and cl["body"] is None:
                    continue
                target = cur["nodes"] if kind == "N" else cur["edges"]
                target.append((cl["guard"], cl["body"]))
        self.uses_graph = bool(self.blocks or self.endg_stmts)

    def out_stream(self):
        if self.outfile and self.outfile != "-":
            if self._out_fp is None:
                self._out_fp = open(self.outfile, "w", encoding="utf-8")
                self._own_out = True
            return self._out_fp
        return sys.stdout

    def close(self):
        if self._own_out and self._out_fp is not None:
            self._out_fp.close()
            self._out_fp = None

    def lookup_var(self, name):
        for f in reversed(self.frames):
            if name in f:
                return f[name]
        if name in self.globals:
            return self.globals[name]
        if name in TV_CONST:
            return TV_CONST[name]
        if self.current is not None:
            return self.get_field(self.current, name)
        return ""

    def declare(self, name, typ, kind, keytype, init_ast):
        scope = self.frames[-1] if self.frames else self.globals
        if name not in scope:
            if kind == "array":
                scope[name] = Array(typ, keytype)
            else:
                if typ in ("int", "unsigned"):
                    scope[name] = 0
                elif typ == "float":
                    scope[name] = 0.0
                elif typ == "string":
                    scope[name] = ""
                else:
                    scope[name] = None
        if init_ast is not None:
            val = self.eval_expr(init_ast)
            self.assign_var(name, val)

    def assign_var(self, name, val):
        if self.frames:
            if name in self.frames[-1]:
                self.frames[-1][name] = val
                return
        if name in self.globals:
            self.globals[name] = val
            return
        if self.current is not None:
            # assignment to a declared attr? attributes must be declared; still set
            self.set_field(self.current, name, val)
            return
        self.globals[name] = val

    def _graph_attr(self, g, name):
        x = g
        while x is not None:
            if name in x.attrs:
                return x.attrs[name]
            if name in x.defaults["G"]:
                return x.defaults["G"][name]
            x = x.parent
        return ""

    def get_field(self, obj, name):
        if obj is None:
            return ""
        if isinstance(obj, Graph):
            if name == "name": return obj.name
            if name == "directed": return 1 if obj.directed else 0
            if name == "strict": return 1 if obj.strict else 0
            if name == "n_nodes": return len(obj.nodes)
            if name == "n_edges": return len(obj.edges)
            if name == "root": return obj.root
            if name == "parent": return obj.parent
            if name in ("tvtype", "tvroot", "tvedge", "tvnext"):
                if name == "tvtype": return self.tvt
                if name == "tvroot": return self.tvroot
                if name == "tvedge": return self.tvedge
                return self.tvnext
            return self._graph_attr(obj, name)
        if isinstance(obj, Node):
            if name == "name": return obj.name
            if name == "root": return obj.root
            if name in ("indegree", "outdegree", "degree"):
                inn = out = 0
                for e in obj.root.edges:
                    if e.head is obj: inn += 1
                    if e.tail is obj: out += 1
                if not obj.root.directed:
                    # undirected: count each incident edge once for degree; in=out=degree?
                    deg = 0
                    for e in obj.root.edges:
                        if e.tail is obj or e.head is obj:
                            deg += 1
                    if name == "degree": return deg
                    if name == "indegree": return deg
                    return deg
                if name == "indegree": return inn
                if name == "outdegree": return out
                return inn + out
            if name in ("X", "Y"):
                pos = obj.attrs.get("pos", "")
                m = re.match(r"\s*([+-]?[0-9.]+)\s*,\s*([+-]?[0-9.]+)", pos)
                if not m: return 0.0
                return float(m.group(1 if name == "X" else 2))
            if name in obj.attrs:
                return obj.attrs[name]
            return obj.root.defaults["N"].get(name, "")
        if isinstance(obj, Edge):
            if name == "name": return edge_name(obj)
            if name == "tail": return obj.tail
            if name == "head": return obj.head
            if name == "root": return obj.root
            if name == "key": return obj.key
            if name in obj.attrs:
                return obj.attrs[name]
            return obj.root.defaults["E"].get(name, "")
        if isinstance(obj, str):
            return ""
        return ""

    def set_field(self, obj, name, val):
        if obj is None:
            return
        sval = to_str(val)
        if isinstance(obj, Graph):
            if name in ("name", "directed", "strict"):
                if name == "name": obj.name = sval
                return
            obj.attrs[name] = sval
            obj.declare("G", name)
        elif isinstance(obj, Node):
            if name == "name": return
            obj.attrs[name] = sval
            obj.root.declare("N", name)
        elif isinstance(obj, Edge):
            obj.attrs[name] = sval
            obj.root.declare("E", name)

    def read_lvalue(self, ast):
        tag = ast[0]
        if tag == "var":
            return self.lookup_var(ast[1])
        if tag == "attr":
            return self.get_field(self.eval_expr(ast[1]), ast[2])
        if tag == "index":
            arr = self.eval_expr(ast[1])
            if not isinstance(arr, Array):
                return ""
            key = self.eval_expr(ast[2])
            return arr.data.get(key, arr.default())
        if tag == "special":
            return self.eval_special(ast[1])
        return self.eval_expr(ast)

    def assign_lvalue(self, ast, val):
        tag = ast[0]
        if tag == "var":
            name = ast[1]
            if name in ("$O",):
                self.outgraph = val
                return val
            if name in ("$G",):
                return val
            if name == "$tvtype":
                self.tvt = to_int(val)
                return val
            if name == "$tvroot":
                self.tvroot = val
                return val
            if name == "$tvnext":
                self.tvnext = val
                return val
            if name == "$tvedge":
                self.tvedge = val
                return val
            self.assign_var(name, val)
            return val
        if tag == "attr":
            obj = self.eval_expr(ast[1])
            self.set_field(obj, ast[2], val)
            return val
        if tag == "index":
            arr = self.eval_expr(ast[1])
            key = self.eval_expr(ast[2])
            if isinstance(arr, Array):
                arr.data[key] = val
            return val
        if tag == "special":
            sp = ast[1]
            if sp == "$O":
                self.outgraph = val; return val
            if sp == "$T":
                self.target = val; return val
            if sp == "$tvtype":
                self.tvt = to_int(val); return val
            if sp == "$tvroot":
                self.tvroot = val; return val
            if sp == "$tvnext":
                self.tvnext = val; return val
            if sp == "$tvedge":
                self.tvedge = val; return val
            return val
        raise RuntimeErrorGvpr("invalid assignment target")

    def eval_special(self, name):
        if name == "$":
            return self.current
        if name == "$G":
            return self.curgraph
        if name == "$O":
            return self.outgraph
        if name == "$T":
            return self.target
        if name == "$F":
            return self.filename
        if name == "$NG":
            return None
        if name == "$tvtype":
            return self.tvt
        if name == "$tvroot":
            return self.tvroot
        if name == "$tvnext":
            return self.tvnext
        if name == "$tvedge":
            return self.tvedge
        return ""

    def eval_expr(self, ast):
        if ast is None:
            return None
        tag = ast[0]
        if tag == "int":
            return ast[1]
        if tag == "float":
            return ast[1]
        if tag == "str":
            return ast[1]
        if tag == "null":
            return None
        if tag == "tvtype":
            return TV_CONST.get(ast[1], 0)
        if tag == "var":
            return self.lookup_var(ast[1])
        if tag == "special":
            return self.eval_special(ast[1])
        if tag == "attr":
            return self.get_field(self.eval_expr(ast[1]), ast[2])
        if tag == "index":
            base = self.eval_expr(ast[1])
            key = self.eval_expr(ast[2])
            if isinstance(base, Array):
                return base.data.get(key, base.default())
            if isinstance(base, str):
                idx = to_int(key)
                return base[idx] if 0 <= idx < len(base) else ""
            return ""
        if tag == "in":
            key = self.eval_expr(ast[1])
            arr = self.eval_expr(ast[2])
            if isinstance(arr, Array):
                return 1 if key in arr.data else 0
            if isinstance(key, str) and isinstance(arr, str):
                return 1 if key in arr else 0
            return 0
        if tag == "assign":
            op, left, right = ast[1], ast[2], ast[3]
            if op == "=":
                val = self.eval_expr(right)
                return self.assign_lvalue(left, val)
            cur = self.read_lvalue(left)
            rhs = self.eval_expr(right)
            if op == "+=" and (isinstance(cur, str) or isinstance(rhs, str)):
                val = to_str(cur) + to_str(rhs)
            else:
                val = self.binary_arith(op[0], cur, rhs)
            return self.assign_lvalue(left, val)
        if tag == "ternary":
            return self.eval_expr(ast[2]) if truthy(self.eval_expr(ast[1])) else self.eval_expr(ast[3])
        if tag == "bin":
            op = ast[1]
            if op == "&&":
                if not truthy(self.eval_expr(ast[2])): return 0
                return 1 if truthy(self.eval_expr(ast[3])) else 0
            if op == "||":
                if truthy(self.eval_expr(ast[2])): return 1
                return 1 if truthy(self.eval_expr(ast[3])) else 0
            l = self.eval_expr(ast[2]); r = self.eval_expr(ast[3])
            if op in ("==", "!="):
                if isinstance(l, str) and isinstance(r, str):
                    eq = glob_match(l, r)
                elif l is None or r is None:
                    eq = (l is None and r is None)
                elif isinstance(l, (Node, Edge, Graph)) or isinstance(r, (Node, Edge, Graph)):
                    eq = (l is r)
                elif isinstance(l, (int, float)) or isinstance(r, (int, float)):
                    eq = to_float(l) == to_float(r) if isinstance(l, float) or isinstance(r, float) else to_int(l) == to_int(r)
                else:
                    eq = l == r
                return 1 if (eq if op == "==" else not eq) else 0
            if op in ("<", "<=", ">", ">="):
                if isinstance(l, str) and isinstance(r, str):
                    a, b = l, r
                else:
                    a, b = to_float(l), to_float(r)
                res = (a < b) if op == "<" else (a <= b) if op == "<=" else (a > b) if op == ">" else (a >= b)
                return 1 if res else 0
            return self.binary_arith(op, l, r)
        if tag == "unary":
            op = ast[1]
            if op == "&":
                return Addr(ast[2], self)
            if op == "#":
                v = self.eval_expr(ast[2])
                return len(v.data) if isinstance(v, Array) else (len(v) if isinstance(v, str) else 0)
            v = self.eval_expr(ast[2])
            if op == "!": return 0 if truthy(v) else 1
            if op == "~": return ~to_int(v)
            if op == "-":
                return -to_float(v) if isinstance(v, float) else -to_int(v)
            if op == "+":
                return to_float(v) if isinstance(v, float) else to_int(v)
            return v
        if tag in ("preinc", "postinc"):
            op, target = ast[1], ast[2]
            old = self.read_lvalue(target)
            delta = 1 if op == "++" else -1
            if isinstance(old, float):
                new = old + delta
            else:
                new = to_int(old) + delta
            self.assign_lvalue(target, new)
            return new if tag == "preinc" else old
        if tag == "cast":
            typ, expr = ast[1], ast[2]
            v = self.eval_expr(expr)
            if typ == "string": return to_str(v)
            if typ in ("int", "unsigned"): return to_int(v)
            if typ == "float": return to_float(v)
            return v
        if tag == "call":
            name = ast[1]
            return self.eval_call(name, ast[2])
        if tag == "call_expr":
            raise RuntimeErrorGvpr("invalid call")
        return None

    def binary_arith(self, op, l, r):
        if op == "+" and (isinstance(l, str) or isinstance(r, str)):
            return to_str(l) + to_str(r)
        if isinstance(l, float) or isinstance(r, float):
            a, b = to_float(l), to_float(r)
            if op == "+": return a + b
            if op == "-": return a - b
            if op == "*": return a * b
            if op == "/":
                return a / b if b != 0 else (math.inf if a > 0 else (-math.inf if a < 0 else math.nan))
            if op == "%":
                return a % b if b != 0 else math.nan
            return 0.0
        a, b = to_int(l), to_int(r)
        if op == "+": return a + b
        if op == "-": return a - b
        if op == "*": return a * b
        if op == "/":
            if b == 0: return 0
            if a < 0:
                return -((-a) // b)
            return a // b
        if op == "%":
            if b == 0: return 0
            return a - (int(a / b) * b)
        return 0

    def eval_call(self, name, args_ast):
        # user functions first
        if name in self.prog.functions:
            fn = self.prog.functions[name]
            args = [self.eval_expr(a) for a in args_ast]
            frame = {}
            for (typ, pname), val in zip(fn.params, args):
                if pname:
                    frame[pname] = val
            self.frames.append(frame)
            try:
                self.exec_stmts(fn.body)
                return None
            except ReturnEx as r:
                return r.value
            finally:
                self.frames.pop()
        args = [self.eval_expr(a) for a in args_ast]
        return self.builtin(name, args)

    def exec_stmts(self, stmts):
        for st in stmts:
            if st is None:
                continue
            self.exec_stmt(st)

    def exec_stmt(self, st):
        tag = st[0]
        if tag == "empty":
            return
        if tag == "block":
            self.exec_stmts(st[1]); return
        if tag == "expr":
            self.eval_expr(st[1]); return
        if tag == "decl":
            for (name, typ, kind, keytype, init) in st[1]:
                self.declare(name, typ, kind, keytype, init)
            return
        if tag == "if":
            if truthy(self.eval_expr(st[1])):
                self.exec_stmt(st[2])
            elif st[3] is not None:
                self.exec_stmt(st[3])
            return
        if tag == "while":
            while truthy(self.eval_expr(st[1])):
                try:
                    self.exec_stmt(st[2])
                except BreakEx:
                    break
                except ContinueEx:
                    continue
            return
        if tag == "for":
            _, init, cond, step, body = st
            if init is not None:
                self.eval_expr(init)
            while cond is None or truthy(self.eval_expr(cond)):
                try:
                    self.exec_stmt(body)
                except BreakEx:
                    break
                except ContinueEx:
                    pass
                if step is not None:
                    self.eval_expr(step)
            return
        if tag == "forarray":
            _, base_ast, idx_ast, body, reverse = st
            arr = self.eval_expr(base_ast)
            if not isinstance(arr, Array):
                return
            keys = list(arr.data.keys())
            def sk(k):
                if isinstance(k, (int, float)):
                    return (0, float(k))
                if isinstance(k, str):
                    return (1, k)
                return (2, getattr(k, "eid", id(k)))
            try:
                keys.sort(key=sk, reverse=reverse)
            except Exception:
                keys.sort(key=lambda x: str(x), reverse=reverse)
            for k in keys:
                self.assign_lvalue(idx_ast, k)
                try:
                    self.exec_stmt(body)
                except BreakEx:
                    break
                except ContinueEx:
                    continue
            return
        if tag == "switch":
            _, expr, cases, default = st
            val = self.eval_expr(expr)
            chosen = None
            for i, (ce, stmts) in enumerate(cases):
                cv = self.eval_expr(ce)
                if isinstance(val, str) and isinstance(cv, str):
                    eq = val == cv
                else:
                    eq = to_int(val) == to_int(cv) if not (isinstance(val, float) or isinstance(cv, float)) else to_float(val) == to_float(cv)
                if eq:
                    chosen = i; break
            if chosen is None:
                if default is None:
                    return
                stmts_seq = [default]
            else:
                stmts_seq = [cases[chosen][1]] + [cs[1] for cs in cases[chosen + 1:]]
            try:
                for stmts in stmts_seq:
                    self.exec_stmts(stmts)
            except BreakEx:
                pass
            return
        if tag == "break":
            raise BreakEx()
        if tag == "continue":
            raise ContinueEx()
        if tag == "return":
            raise ReturnEx(self.eval_expr(st[1]) if st[1] is not None else None)

    # ------------------------------------------------------------------ builtins
    def builtin(self, name, args):
        def arg(i, d=None):
            return args[i] if i < len(args) else d
        if name in ("sprintf",):
            fmt = to_str(arg(0, ""))
            return c_printf(fmt, args[1:])
        if name in ("printf",):
            if args and isinstance(args[0], int) and len(args) >= 2 and isinstance(args[1], str):
                fd = args[0]; fmt = args[1]; rest = args[2:]
            else:
                fd = 1; fmt = to_str(arg(0, "")); rest = args[1:]
            text = c_printf(fmt, rest)
            if fd == 2:
                sys.stderr.write(text)
            else:
                sys.stdout.write(text)
            return 0
        if name == "print":
            sys.stdout.write("".join(to_str(a) for a in args) + "\n")
            return 0
        if name == "sscanf":
            if len(args) < 2:
                return 0
            return self._sscanf(to_str(args[0]), to_str(args[1]), args[2:])
        if name == "scanf":
            if len(args) < 1:
                return 0
            if isinstance(args[0], int) and len(args) >= 2:
                fd = args[0]; fmt = to_str(args[1]); refs = args[2:]
            else:
                fd = 0; fmt = to_str(args[0]); refs = args[1:]
            line = sys.stdin.readline()
            if not line:
                return 0
            return self._sscanf(line, fmt, refs)
        if name == "length":
            v = arg(0, "")
            return len(v) if isinstance(v, (str, list, dict)) else len(to_str(v))
        if name == "index":
            return to_str(arg(0, "")).find(to_str(arg(1, "")))
        if name == "rindex":
            return to_str(arg(0, "")).rfind(to_str(arg(1, "")))
        if name == "substr":
            s = to_str(arg(0, "")); idx = to_int(arg(1, 0))
            if len(args) >= 3:
                ln = to_int(arg(2, 0))
                if idx < 0 or ln < 0 or idx > len(s):
                    raise RuntimeErrorGvpr("substr index out of range")
                return s[idx:idx + ln]
            if idx < 0 or idx > len(s):
                raise RuntimeErrorGvpr("substr index out of range")
            return s[idx:]
        if name == "strcmp":
            a = to_str(arg(0, "")); b = to_str(arg(1, ""))
            return -1 if a < b else (1 if a > b else 0)
        if name == "sub":
            s = to_str(arg(0, "")); pat = to_str(arg(1, ""))
            repl = to_str(arg(2, "")) if len(args) >= 3 else ""
            return _rx_sub(s, pat, repl, 1)
        if name == "gsub":
            s = to_str(arg(0, "")); pat = to_str(arg(1, ""))
            repl = to_str(arg(2, "")) if len(args) >= 3 else ""
            return _rx_sub(s, pat, repl, 0)
        if name == "match":
            s = to_str(arg(0, "")); pat = to_str(arg(1, ""))
            m = _rx_search(s, pat)
            return m.start() if m else -1
        if name == "split" or name == "tokens":
            s = to_str(arg(0, ""))
            arr = arg(1)
            seps = to_str(arg(2, " \t\n")) if len(args) >= 3 else " \t\n"
            if not isinstance(arr, Array):
                return 0
            if seps == "":
                parts = [s] if name == "split" else ([s] if s else [])
            else:
                cls = "".join(re.escape(c) for c in seps)
                parts = re.split("[" + cls + "]", s)
                if name == "tokens":
                    parts = [p for p in parts if p != ""]
            for i, p in enumerate(parts):
                arr.data[i] = p
            return len(parts)
        if name in ("toupper", "tolower"):
            s = to_str(arg(0, ""))
            return s.upper() if name == "toupper" else s.lower()
        if name == "canon":
            s = to_str(arg(0, ""))
            if s and re.match(r"^[A-Za-z_\x80-\uffff][A-Za-z0-9_\x80-\uffff]*$", s) and s not in DOT_KW:
                return s
            return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'
        if name == "ishtml":
            s = to_str(arg(0, ""))
            return 1 if (s.startswith("<") and s.endswith(">") and len(s) >= 2) else 0
        if name == "html":
            return "<" + to_str(arg(1, "")) + ">"
        if name == "xOf":
            s = to_str(arg(0, "")); m = re.match(r"\s*([^,]+),", s)
            return m.group(1).strip() if m else ""
        if name == "yOf":
            s = to_str(arg(0, "")); m = re.match(r"\s*[^,]+,\s*([^,]+)", s)
            return m.group(1).strip() if m else ""
        if name == "llOf":
            s = to_str(arg(0, "")); parts = s.split(",")
            return ",".join(parts[:2]) if len(parts) >= 4 else ""
        if name == "urOf":
            s = to_str(arg(0, "")); parts = s.split(",")
            return ",".join(parts[2:4]) if len(parts) >= 4 else ""
        if name == "atoi":
            return to_int(arg(0, ""))
        if name == "atof":
            return to_float(arg(0, ""))
        if name == "sqrt":
            return math.sqrt(to_float(arg(0, 0)))
        if name == "cos":
            return math.cos(to_float(arg(0, 0)))
        if name == "sin":
            return math.sin(to_float(arg(0, 0)))
        if name == "atan2":
            return math.atan2(to_float(arg(0, 0)), to_float(arg(1, 0)))
        if name == "exp":
            return math.exp(to_float(arg(0, 0)))
        if name == "log":
            return math.log(to_float(arg(0, 1)))
        if name == "pow":
            return math.pow(to_float(arg(0, 0)), to_float(arg(1, 1)))
        if name in ("MIN", "min"):
            a, b = to_float(arg(0, 0)), to_float(arg(1, 0))
            return min(a, b)
        if name in ("MAX", "max"):
            a, b = to_float(arg(0, 0)), to_float(arg(1, 0))
            return max(a, b)
        if name == "exit":
            raise ExitEx(to_int(arg(0, 0)))
        if name == "system":
            return os.system(to_str(arg(0, "")))
        if name == "rand":
            import random
            return random.random()
        if name == "srand":
            import random
            old = 0
            random.seed(to_int(arg(0, 0)) if args else None)
            return old
        if name in ("graph",):
            gname = to_str(arg(0, ""))
            gtype = to_str(arg(1, ""))
            up = gtype.upper()
            directed = "U" not in up
            if not up:
                directed = True
            strict = "S" in up
            if gname == "":
                self.anon_graph += 1
                gname = f"%{self.anon_graph}"
            return Graph(gname, directed, strict)
        if name == "subg":
            g = arg(0)
            if not isinstance(g, Graph):
                return None
            return open_subg(g, to_str(arg(1, "")))
        if name == "isSubg":
            g = arg(0)
            if not isinstance(g, Graph):
                return None
            nm = to_str(arg(1, ""))
            for sg in g.subgraphs:
                if sg.name == nm:
                    return sg
            return None
        if name == "fstsubg":
            g = arg(0)
            if isinstance(g, Graph) and g.subgraphs:
                return g.subgraphs[0]
            return None
        if name == "nxtsubg":
            sg = arg(0)
            if not isinstance(sg, Graph) or sg.parent is None:
                return None
            sibs = sg.parent.subgraphs
            try:
                i = sibs.index(sg)
            except ValueError:
                return None
            return sibs[i + 1] if i + 1 < len(sibs) else None
        if name == "isDirect":
            g = arg(0)
            return 1 if isinstance(g, Graph) and g.directed else 0
        if name == "isStrict":
            g = arg(0)
            return 1 if isinstance(g, Graph) and g.strict else 0
        if name in ("nNodes", "nnodes"):
            g = arg(0)
            return len(g.nodes) if isinstance(g, Graph) else 0
        if name in ("nEdges", "nedges"):
            g = arg(0)
            return len(g.edges) if isinstance(g, Graph) else 0
        if name == "node":
            g = arg(0)
            if not isinstance(g, Graph):
                return None
            return get_node(g, to_str(arg(1, "")), True)
        if name == "subnode":
            g = arg(0); n = arg(1)
            if isinstance(g, Graph) and isinstance(n, Node):
                add_node_membership(g, n)
                return n
            return None
        if name == "fstnode":
            g = arg(0)
            return g.nodes[0] if isinstance(g, Graph) and g.nodes else None
        if name == "nxtnode":
            n = arg(0)
            if not isinstance(n, Node):
                return None
            nodes = n.root.nodes
            try:
                i = nodes.index(n)
            except ValueError:
                return None
            return nodes[i + 1] if i + 1 < len(nodes) else None
        if name == "nxtnode_sg":
            g = arg(0); n = arg(1)
            if not isinstance(g, Graph) or not isinstance(n, Node):
                return None
            try:
                i = g.nodes.index(n)
            except ValueError:
                return None
            return g.nodes[i + 1] if i + 1 < len(g.nodes) else None
        if name == "isNode":
            g = arg(0); nm = to_str(arg(1, ""))
            if not isinstance(g, Graph):
                return None
            for n in g.nodes:
                if n.name == nm:
                    return n
            return None
        if name == "edge":
            t, h = arg(0), arg(1)
            key = to_str(arg(2, "")) if len(args) >= 3 and args[2] is not None else ""
            if not isinstance(t, Node) or not isinstance(h, Node):
                return None
            root = t.root
            for e in root.edges:
                if e.tail is t and e.head is h and e.key == key:
                    return e
                if not root.directed and e.tail is h and e.head is t and e.key == key:
                    return e
            e = Edge(t, h, key, root=root)
            add_edge_membership(root, e)
            return e
        if name == "edge_sg":
            g, t, h = arg(0), arg(1), arg(2)
            key = to_str(arg(3, "")) if len(args) >= 4 else ""
            if not isinstance(t, Node) or not isinstance(h, Node):
                return None
            root = t.root
            for e in root.edges:
                if e.tail is t and e.head is h and e.key == key:
                    if isinstance(g, Graph): add_edge_membership(g, e)
                    return e
            e = Edge(t, h, key, root=root)
            add_edge_membership(g if isinstance(g, Graph) else root, e)
            return e
        if name == "isEdge":
            t, h = arg(0), arg(1)
            key = to_str(arg(2, "")) if len(args) >= 3 and args[2] is not None else ""
            if not isinstance(t, Node) or not isinstance(h, Node):
                return None
            root = t.root
            for e in root.edges:
                if key != "":
                    if e.key != key: continue
                if e.tail is t and e.head is h:
                    return e
                if not root.directed and e.tail is h and e.head is t:
                    return e
            return None
        if name == "isEdge_sg":
            g, t, h = arg(0), arg(1), arg(2)
            key = to_str(arg(3, "")) if len(args) >= 4 else ""
            if not isinstance(g, Graph) or not isinstance(t, Node) or not isinstance(h, Node):
                return None
            for e in g.edges:
                if key != "" and e.key != key: continue
                if e.tail is t and e.head is h: return e
                if not g.directed and e.tail is h and e.head is t: return e
            return None
        if name == "subedge":
            g, e = arg(0), arg(1)
            if isinstance(g, Graph) and isinstance(e, Edge):
                add_edge_membership(g, e)
                return e
            return None
        if name == "isSubedge":
            g, e = arg(0), arg(1)
            return 1 if isinstance(g, Graph) and e in g.edges else 0
        if name == "fstout":
            n = arg(0)
            if not isinstance(n, Node): return None
            for e in n.root.edges:
                if e.tail is n or (not n.root.directed and e.head is n):
                    return e
            return None
        if name == "fstout_sg":
            g, n = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(n, Node): return None
            for e in g.edges:
                if n in (e.tail, e.head) and (g.directed and e.tail is n or not g.directed):
                    return e
            return None
        if name == "nxtout":
            e = arg(0)
            if not isinstance(e, Edge): return None
            root = e.root; n = e.tail
            out = [x for x in root.edges if x.tail is n or (not root.directed and x.head is n)]
            try: i = out.index(e)
            except ValueError: return None
            return out[i + 1] if i + 1 < len(out) else None
        if name == "nxtout_sg":
            g, e = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(e, Edge): return None
            out = [x for x in g.edges if x.tail is e.tail]
            try: i = out.index(e)
            except ValueError: return None
            return out[i + 1] if i + 1 < len(out) else None
        if name == "fstin":
            n = arg(0)
            if not isinstance(n, Node): return None
            for e in n.root.edges:
                if e.head is n or (not n.root.directed and e.tail is n):
                    return e
            return None
        if name == "fstin_sg":
            g, n = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(n, Node): return None
            for e in g.edges:
                if e.head is n: return e
            return None
        if name == "nxtin":
            e = arg(0)
            if not isinstance(e, Edge): return None
            root = e.root; n = e.head
            inn = [x for x in root.edges if x.head is n or (not root.directed and x.tail is n)]
            try: i = inn.index(e)
            except ValueError: return None
            return inn[i + 1] if i + 1 < len(inn) else None
        if name == "nxtin_sg":
            g, e = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(e, Edge): return None
            inn = [x for x in g.edges if x.head is e.head]
            try: i = inn.index(e)
            except ValueError: return None
            return inn[i + 1] if i + 1 < len(inn) else None
        if name == "fstedge":
            n = arg(0)
            if not isinstance(n, Node): return None
            for e in n.root.edges:
                if e.tail is n or e.head is n: return e
            return None
        if name == "fstedge_sg":
            g, n = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(n, Node): return None
            for e in g.edges:
                if e.tail is n or e.head is n: return e
            return None
        if name == "nxtedge":
            e, n = arg(0), arg(1)
            if not isinstance(e, Edge) or not isinstance(n, Node): return None
            inc = [x for x in n.root.edges if x.tail is n or x.head is n]
            try: i = inc.index(e)
            except ValueError: return None
            return inc[i + 1] if i + 1 < len(inc) else None
        if name == "nxtedge_sg":
            g, e, n = arg(0), arg(1), arg(2)
            if not isinstance(g, Graph) or not isinstance(e, Edge) or not isinstance(n, Node):
                return None
            inc = [x for x in g.edges if x.tail is n or x.head is n]
            try: i = inc.index(e)
            except ValueError: return None
            return inc[i + 1] if i + 1 < len(inc) else None
        if name == "opp":
            e, n = arg(0), arg(1)
            if not isinstance(e, Edge) or not isinstance(n, Node): return None
            if e.tail is n: return e.head
            if e.head is n: return e.tail
            return None
        if name == "write":
            g = arg(0)
            if isinstance(g, Graph):
                self.out_stream().write(serialize_graph(g))
                self.out_stream().flush()
            return None
        if name == "writeG":
            g, fn = arg(0), to_str(arg(1, ""))
            if isinstance(g, Graph):
                with open(fn, "w", encoding="utf-8") as f:
                    f.write(serialize_graph(g))
            return None
        if name == "fwriteG":
            g, fd = arg(0), to_int(arg(1, 1))
            if isinstance(g, Graph):
                txt = serialize_graph(g)
                if fd == 2: sys.stderr.write(txt)
                elif fd == 1: self.out_stream().write(txt)
                else: self.out_stream().write(txt)
            return None
        if name in ("readG", "freadG"):
            if name == "readG":
                fn = to_str(arg(0, ""))
                try:
                    with open(fn, encoding="utf-8") as f: src = f.read()
                except OSError:
                    return None
            else:
                src = sys.stdin.read()
            gs = DotParser(src).parse_stream()
            return gs[0] if gs else None
        if name == "delete":
            g, obj = arg(0), arg(1)
            self.delete_obj(g, obj)
            return None
        if name == "isIn":
            g, obj = arg(0), arg(1)
            if isinstance(g, Graph):
                if isinstance(obj, Node): return 1 if obj in g.nodes else 0
                if isinstance(obj, Edge): return 1 if obj in g.edges else 0
                if isinstance(obj, Graph): return 1 if obj in g.subgraphs else 0
            return 0
        if name == "cloneG":
            g = arg(0); nm = to_str(arg(1, ""))
            if not isinstance(g, Graph): return None
            return self.clone_graph_root(g, nm if nm != "" else g.name)
        if name in ("copy", "clone"):
            g, obj = arg(0), arg(1)
            deep = (name == "clone")
            return self.copy_or_clone(g, obj, deep)
        if name == "copyA":
            src, dst = arg(0), arg(1)
            if isinstance(src, Node) and isinstance(dst, Node):
                dst.attrs.update(src.attrs); dst.root.declare("N", "") if False else None
                for k in src.attrs: dst.root.declare("N", k)
            elif isinstance(src, Edge) and isinstance(dst, Edge):
                dst.attrs.update(src.attrs)
                for k in src.attrs: dst.root.declare("E", k)
            elif isinstance(src, Graph) and isinstance(dst, Graph):
                dst.attrs.update(src.attrs)
                for k in src.attrs: dst.declare("G", k)
            return 0
        if name == "induce":
            g = arg(0)
            if isinstance(g, Graph):
                root = g.root
                members = set(g.nodes)
                for e in list(root.edges):
                    if e.tail in members and e.head in members:
                        add_edge_membership(g, e)
            return None
        if name == "hasAttr":
            obj, nm = arg(0), to_str(arg(1, ""))
            if obj is None: return 0
            if isinstance(obj, Graph):
                return 1 if nm in obj.root.declared["G"] else 0
            if isinstance(obj, Node):
                return 1 if nm in obj.root.declared["N"] else 0
            if isinstance(obj, Edge):
                return 1 if nm in obj.root.declared["E"] else 0
            return 0
        if name == "aget":
            obj, nm = arg(0), to_str(arg(1, ""))
            if obj is None: return ""
            return self.get_field(obj, nm)
        if name == "aset":
            obj, nm, val = arg(0), to_str(arg(1, "")), arg(2)
            if obj is not None:
                self.set_field(obj, nm, val)
            return 0
        if name == "getDflt":
            g, kind, nm = arg(0), arg(1), to_str(arg(2, ""))
            if not isinstance(g, Graph): return ""
            kk = kind_key(kind)
            x = g
            while x is not None:
                if nm in x.defaults[kk]:
                    return x.defaults[kk][nm]
                x = x.parent
            return ""
        if name == "setDflt":
            g, kind, nm, val = arg(0), arg(1), to_str(arg(2, "")), arg(3)
            if isinstance(g, Graph):
                kk = kind_key(kind)
                sval = to_str(val)
                g.defaults[kk][nm] = sval
                g.declare(kk, nm)
                return 0
            return 1
        if name == "isAttr":
            g, kind, nm = arg(0), arg(1), to_str(arg(2, ""))
            if not isinstance(g, Graph): return 0
            return 1 if nm in g.root.declared[kind_key(kind)] else 0
        if name == "fstAttr":
            g, kind = arg(0), arg(1)
            if not isinstance(g, Graph): return ""
            order = g.root.decl_order[kind_key(kind)]
            return order[0] if order else ""
        if name == "nxtAttr":
            g, kind, nm = arg(0), arg(1), to_str(arg(2, ""))
            if not isinstance(g, Graph): return ""
            order = g.root.decl_order[kind_key(kind)]
            try: i = order.index(nm)
            except ValueError: return ""
            return order[i + 1] if i + 1 < len(order) else ""
        if name == "lock":
            g = arg(0); v = to_int(arg(1, 0))
            if not isinstance(g, Graph): return -1
            root = g.root
            old = 1 if root.locked else 0
            if v > 0:
                root.locked = True
            elif v == 0 and old:
                if root.zombie:
                    root.zombie = False; root.locked = False
                    self.delete_obj(None, root)
                else:
                    root.locked = False
            return old
        if name == "unset":
            arr = arg(0)
            if isinstance(arr, Array):
                if len(args) >= 2:
                    key = args[1]
                    return 1 if arr.data.pop(key, None) is not None else 0
                arr.data.clear()
            return 1
        if name == "isSubnode":
            g, n = arg(0), arg(1)
            if isinstance(g, Graph) and isinstance(n, Node):
                return 1 if n in g.nodes else 0
            return 0
        if name == "kindOf":
            return kind_char(arg(0))
        if name == "nameof":
            o = arg(0)
            if isinstance(o, (Node, Graph)): return o.name
            if isinstance(o, Edge): return edge_name(o)
            return ""
        if name == "compOf":
            g, n = arg(0), arg(1)
            if not isinstance(g, Graph) or not isinstance(n, Node): return None
            if n not in g.nodes: return None
            seen = {n}; stack = [n]
            while stack:
                x = stack.pop()
                for e in g.root.edges:
                    if e.tail is x or e.head is x:
                        other = e.head if e.tail is x else e.tail
                        if other in g.nodes and other not in seen:
                            seen.add(other); stack.append(other)
            Graph._seq += 1
            sg = open_subg(g, f"_cc_{Graph._seq}")
            for x in g.nodes:
                if x in seen: add_node_membership(sg, x)
            return sg
        if name == "call":
            return None
        if name == "tred":
            return 0
        raise RuntimeErrorGvpr(f"unknown function {name}")

    def _sscanf(self, s, fmt, refs):
        pos = 0
        ri = 0
        count = 0
        i = 0
        n = len(fmt)
        n_len = len(s)
        while i < n:
            c = fmt[i]
            if c.isspace():
                while i < n and fmt[i].isspace(): i += 1
                while pos < n_len and s[pos].isspace(): pos += 1
                continue
            if c != "%":
                if pos < n_len and s[pos] == c:
                    pos += 1; i += 1; continue
                break
            i += 1
            if i < n and fmt[i] == "%":
                if pos < n_len and s[pos] == "%": pos += 1
                i += 1; continue
            width = ""
            while i < n and fmt[i].isdigit():
                width += fmt[i]; i += 1
            while i < n and fmt[i] in "lhjztL": i += 1
            if i >= n: break
            conv = fmt[i]; i += 1
            if conv == "n":
                if ri < len(refs) and isinstance(refs[ri], Addr):
                    refs[ri].set(pos); ri += 1
                continue
            if ri >= len(refs):
                break
            ref = refs[ri]
            if pos < n_len and s[pos].isspace() and conv != "c":
                while pos < n_len and s[pos].isspace(): pos += 1
            got = None
            if conv in "diu":
                m = re.match(r"[+-]?\d+", s[pos:])
                if m:
                    got = int(m.group(0)); pos += len(m.group(0))
            elif conv in "fegFE G".replace(" ", ""):
                m = re.match(r"[+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?", s[pos:])
                if m:
                    got = float(m.group(0)); pos += len(m.group(0))
            elif conv == "s":
                m = re.match(r"\S+", s[pos:])
                if m:
                    got = m.group(0); pos += len(m.group(0))
            elif conv == "c":
                if pos < n_len:
                    got = s[pos]; pos += 1
            if got is None:
                break
            if isinstance(ref, Addr):
                if conv in "diu": ref.set(got)
                elif conv in "feg": ref.set(got)
                else: ref.set(got)
            ri += 1
            count += 1
        return count

    def delete_obj(self, g, obj):
        if isinstance(obj, Graph):
            if obj.parent is not None:
                try: obj.parent.subgraphs.remove(obj)
                except ValueError: pass
            else:
                if obj.locked:
                    obj.zombie = True
                    return
                obj.zombie = True
            return
        if isinstance(obj, Node):
            root = obj.root
            for e in list(root.edges):
                if e.tail is obj or e.head is obj:
                    self.delete_obj(None, e)
            for gg in self.all_graphs(root):
                if obj in gg.nodes:
                    gg.nodes.remove(obj)
            if g is not None and isinstance(g, Graph) and obj in g.nodes:
                g.nodes.remove(obj)
            return
        if isinstance(obj, Edge):
            root = obj.root
            for gg in self.all_graphs(root):
                if obj in gg.edges:
                    gg.edges.remove(obj)
            return

    def all_graphs(self, g):
        out = [g]
        for sg in g.subgraphs:
            out.extend(self.all_graphs(sg))
        return out

    def clone_node_into(self, root, n, overlay=True):
        tgt = get_node(root, n.name, True)
        if overlay:
            tgt.attrs.update(n.attrs)
            for k in n.attrs: root.declare("N", k)
        return tgt

    def clone_graph_root(self, src, name=None):
        ng = Graph(name if name is not None else src.name, src.directed, src.strict)
        ng.attrs = dict(src.attrs)
        ng.defaults = {k: dict(v) for k, v in src.defaults.items()}
        for k in src.declared["G"]:
            ng.declare("G", k)
        for k in src.declared["N"]:
            ng.declare("N", k)
        for k in src.declared["E"]:
            ng.declare("E", k)
        nmap = {}
        for n in src.nodes:
            nn = get_node(ng, n.name, True)
            nn.attrs = dict(n.attrs)
            nmap[n] = nn
        for e in src.edges:
            t = nmap.get(e.tail) or get_node(ng, e.tail.name, True)
            h = nmap.get(e.head) or get_node(ng, e.head.name, True)
            ne = Edge(t, h, e.key, root=ng)
            ne.attrs = dict(e.attrs)
            add_edge_membership(ng, ne)
        for sg in src.subgraphs:
            ngs = open_subg(ng, sg.name)
            self.clone_subg_into(ngs, sg, nmap)
        return ng

    def clone_subg_into(self, tgt_g, src, nmap=None):
        root = tgt_g.root
        tgt_g.attrs = dict(src.attrs)
        tgt_g.defaults = {k: dict(v) for k, v in src.defaults.items()}
        for k in src.declared["G"]: tgt_g.declare("G", k)
        for k in src.declared["N"]: tgt_g.declare("N", k)
        for k in src.declared["E"]: tgt_g.declare("E", k)
        local = {}
        for n in src.nodes:
            nn = get_node(root, n.name, True)
            nn.attrs.update(n.attrs)
            add_node_membership(tgt_g, nn)
            local[n] = nn
            if nmap is not None: nmap[n] = nn
        for e in src.edges:
            t = local.get(e.tail) or (nmap.get(e.tail) if nmap else None)
            h = local.get(e.head) or (nmap.get(e.head) if nmap else None)
            if t is None: t = get_node(root, e.tail.name, True)
            if h is None: h = get_node(root, e.head.name, True)
            # find or create edge with matching key
            ne = None
            for x in root.edges:
                if x.tail is t and x.head is h and x.key == e.key:
                    ne = x; break
            if ne is None:
                ne = Edge(t, h, e.key, root=root)
                add_edge_membership(tgt_g, ne)
            else:
                add_edge_membership(tgt_g, ne)
            ne.attrs.update(e.attrs)
        for sg in src.subgraphs:
            ngs = open_subg(tgt_g, sg.name)
            self.clone_subg_into(ngs, sg, nmap)

    def copy_or_clone(self, g, obj, deep):
        if isinstance(obj, Graph):
            if g is None:
                if deep:
                    return self.clone_graph_root(obj, obj.name)
                ng = Graph(obj.name, obj.directed, obj.strict)
                ng.attrs = dict(obj.attrs)
                return ng
            if not isinstance(g, Graph):
                return None
            if deep:
                root = g.root
                # clone graph as subgraph of g; nodes/edges into root
                sg = open_subg(g, obj.name)
                # clone nodes into root and membership in sg
                local = {}
                for n in obj.nodes:
                    nn = get_node(root, n.name, True)
                    nn.attrs.update(n.attrs)
                    add_node_membership(sg, nn)
                    local[n] = nn
                for e in obj.edges:
                    t = local.get(e.tail) or get_node(root, e.tail.name, True)
                    h = local.get(e.head) or get_node(root, e.head.name, True)
                    ne = None
                    for x in root.edges:
                        if x.tail is t and x.head is h and x.key == e.key:
                            ne = x; break
                    if ne is None:
                        ne = Edge(t, h, e.key, root=root)
                        add_edge_membership(sg, ne)
                    else:
                        add_edge_membership(sg, ne)
                    ne.attrs.update(e.attrs)
                sg.attrs.update(obj.attrs)
                for sg2 in obj.subgraphs:
                    ngs = open_subg(sg, sg2.name)
                    self.clone_subg_into(ngs, sg2)
                return sg
            else:
                sg = open_subg(g, obj.name)
                sg.attrs.update(obj.attrs)
                return sg
        if isinstance(obj, Node):
            if g is None:
                raise RuntimeErrorGvpr("NULL graph with non-graph object in clone()")
            root = g.root
            nn = get_node(root, obj.name, True)
            nn.attrs.update(obj.attrs)
            add_node_membership(g, nn)
            return nn
        if isinstance(obj, Edge):
            if g is None:
                raise RuntimeErrorGvpr("NULL graph with non-graph object in clone()")
            root = g.root
            t = get_node(root, obj.tail.name, True)
            h = get_node(root, obj.head.name, True)
            if deep:
                t.attrs.update(obj.tail.attrs)
                h.attrs.update(obj.head.attrs)
            # find existing edge (prevents infinite loops on repeated clone)
            ne = None
            for x in root.edges:
                if x.tail is t and x.head is h and x.key == obj.key:
                    ne = x; break
            if ne is None:
                ne = Edge(t, h, obj.key, root=root)
                add_edge_membership(g, ne)
            ne.attrs.update(obj.attrs)
            return ne
        return None

    # --------------------------------------------------------------- execution
    def ensure_target(self):
        if self.target is None:
            g = self.curgraph
            self.target = Graph("gvpr_result", g.directed, g.strict)
        if self.outgraph is None:
            self.outgraph = self.target
        return self.target

    def eval_clauses(self, clauses, obj, target):
        for guard, body in clauses:
            self.current = obj
            if guard is not None and not truthy(self.eval_expr(guard)):
                continue
            if body is not None:
                try:
                    self.exec_stmts(body)
                except ReturnEx:
                    pass
            else:
                if isinstance(obj, Node):
                    add_node_membership(target, obj)
                elif isinstance(obj, Edge):
                    add_edge_membership(target, obj)
                    add_node_membership(target, obj.tail)
                    add_node_membership(target, obj.head)

    def traverse(self, block):
        g = self.curgraph
        target = self.ensure_target()
        node_clauses = block["nodes"]
        edge_clauses = block["edges"]
        tvt = self.tvt
        if tvt == TV_NE:
            for n in list(g.nodes):
                if node_clauses: self.eval_clauses(node_clauses, n, target)
            for e in list(g.edges):
                if edge_clauses: self.eval_clauses(edge_clauses, e, target)
            return
        if tvt == TV_EN:
            for e in list(g.edges):
                if edge_clauses: self.eval_clauses(edge_clauses, e, target)
            for n in list(g.nodes):
                if node_clauses: self.eval_clauses(node_clauses, n, target)
            return
        if tvt == TV_FLAT:
            for n in list(g.nodes):
                if n not in g.nodes: continue
                if node_clauses:
                    self.eval_clauses(node_clauses, n, target)
                if edge_clauses:
                    for e in list(g.edges):
                        if e not in g.edges: continue
                        if e.tail is n or (not g.directed and e.head is n):
                            self.eval_clauses(edge_clauses, e, target)
            return
        # DFS/BFS fallback: rough pre-order traversal using node/edge clauses
        if tvt == TV_BFS:
            seen = set(); queue = []
            roots = [self.tvroot] if isinstance(self.tvroot, Node) else list(g.nodes)
            for r in roots:
                if r is None or r in seen or r not in g.nodes: continue
                seen.add(r); queue.append(r)
                while queue:
                    n = queue.pop(0)
                    if node_clauses: self.eval_clauses(node_clauses, n, target)
                    for e in g.edges:
                        if e.tail is n or (not g.directed and e.head is n):
                            if edge_clauses: self.eval_clauses(edge_clauses, e, target)
                            other = e.head if e.tail is n else e.tail
                            if other not in seen and other in g.nodes:
                                seen.add(other); queue.append(other)
            return
        # DFS-like variants: visit node, edges, recurse; prepost crudely pre-only
        seen = set()
        roots = [self.tvroot] if isinstance(self.tvroot, Node) else list(g.nodes)
        def dfs(n):
            if n is None or n in seen or n not in g.nodes: return
            seen.add(n)
            if node_clauses: self.eval_clauses(node_clauses, n, target)
            for e in list(g.edges):
                if e.tail is n or (not g.directed and e.head is n):
                    if edge_clauses:
                        self.current = n
                        self.tvedge = e
                        self.eval_clauses(edge_clauses, e, target)
                        self.tvedge = None
                    other = e.head if e.tail is n else e.tail
                    dfs(other)
            if tvt in (TV_POSTDFS, TV_POSTFWD, TV_POSTREV, TV_PREPOSTDFS, TV_PREPOSTFWD, TV_PREPOSTREV):
                if node_clauses: self.eval_clauses(node_clauses, n, target)
        for r in roots:
            dfs(r)

    def run(self, graphs):
        try:
            self.current = None
            self.exec_stmts(self.begin_stmts)
            if self.uses_graph:
                for idx, g in enumerate(graphs):
                    self.curgraph = g
                    self.outgraph = None
                    self.target = None
                    self.current = g
                    self.filename = getattr(g, "srcfile", "")
                    for block in self.blocks:
                        self.current = self.curgraph
                        self.tvroot = None
                        if block["beg"] is not None:
                            self.exec_stmts(block["beg"])
                        if block["nodes"] or block["edges"]:
                            self.traverse(block)
                    self.current = self.curgraph
                    self.exec_stmts(self.endg_stmts)
                    if self.use_source:
                        self.outgraph = self.curgraph
                    if self.do_induce_flag and self.outgraph is not None:
                        self.builtin("induce", [self.outgraph])
                    if self.outgraph is not None and (self.outgraph.nodes or self.use_source):
                        self.out_stream().write(serialize_graph(self.outgraph))
                        self.out_stream().flush()
            self.current = None
            self.curgraph = None
            self.exec_stmts(self.end_stmts)
        except ExitEx as e:
            self.exit_code = e.code
        return self.exit_code

# ----------------------------------------------------------------------------
# CLI
# ----------------------------------------------------------------------------

USAGE = """Usage: gvpr [-icnqV?] [-o outfile] [-a args] [program | -f progfile] [files]
 -a args     - args available in ARGV
 -c          - use source graph as output graph
 -f progfile - use file contents as program
 -i          - induce output graph
 -n          - disable read-ahead
 -o <ofile> - write output to <ofile>; stdout by default
 -q          - quiet
 -v          - verbose
 -V          - version
 -?          - usage
"""

def split_args_string(s):
    # gvpr -a splitting: whitespace-separated, honoring quotes and backslash
    out = []
    i = 0; n = len(s); cur = []
    while i < n:
        c = s[i]
        if c.isspace():
            if cur:
                out.append("".join(cur)); cur = []
            i += 1; continue
        if c in "\"'":
            q = c; i += 1
            while i < n and s[i] != q:
                if s[i] == "\\" and i + 1 < n:
                    cur.append(s[i + 1]); i += 2
                else:
                    cur.append(s[i]); i += 1
            i += 1
            continue
        if c == "\\" and i + 1 < n:
            cur.append(s[i + 1]); i += 2; continue
        cur.append(c); i += 1
    if cur:
        out.append("".join(cur))
    return out

def main(argv=None):
    argv = list(sys.argv[1:] if argv is None else argv)
    use_source = False
    induce = False
    verbose = False
    quiet = False
    outfile = None
    prog_arg = None
    prog_file = None
    arg_tokens = []
    input_files = []
    i = 0
    while i < len(argv):
        a = argv[i]
        if a.startswith("-") and len(a) > 1:
            chars = a[1:]
            ci = 0
            while ci < len(chars):
                c = chars[ci]
                if c == "c":
                    use_source = True; ci += 1
                elif c == "i":
                    induce = True; ci += 1
                elif c == "n":
                    ci += 1
                elif c == "q":
                    quiet = True; ci += 1
                elif c == "v":
                    verbose = True; ci += 1
                elif c == "V":
                    sys.stdout.write("gvpr - graphviz version 16.1.3 (20261206.1658)\n")
                    return 0
                elif c in "?":
                    sys.stdout.write(USAGE)
                    return 0
                elif c in "afo":
                    if ci + 1 < len(chars):
                        val = chars[ci + 1:]; ci = len(chars)
                    elif i + 1 < len(argv):
                        i += 1; val = argv[i]; ci = len(chars)
                    else:
                        sys.stderr.write(f"gvpr: option -{c} requires an argument\n" + USAGE)
                        return 1
                    if c == "a":
                        arg_tokens.extend(split_args_string(val))
                    elif c == "f":
                        prog_file = val
                    elif c == "o":
                        outfile = val
                else:
                    sys.stderr.write(f"gvpr: option -{c} unrecognized\n" + USAGE)
                    return 1
            i += 1
        else:
            if prog_arg is None and prog_file is None:
                prog_arg = a
            else:
                input_files.append(a)
            i += 1
    if prog_file is not None:
        try:
            with open(prog_file, encoding="utf-8") as f:
                source = f.read()
        except OSError as e:
            sys.stderr.write(f"gvpr: cannot open {prog_file}: {e}\n" + USAGE)
            return 1
    elif prog_arg is not None:
        source = prog_arg
    else:
        sys.stderr.write("Error: No program supplied via argument or -f option\n" + USAGE)
        return 1
    try:
        prog = Parser(source).parse()
    except CompileError as e:
        sys.stderr.write(f"{e}\n")
        return 1
    graphs = []
    if prog.uses_graph:
        if not input_files:
            src = sys.stdin.read()
            try:
                gs = DotParser(src).parse_stream()
            except CompileError as e:
                sys.stderr.write(f"{e}\n")
                return 1
            for g in gs:
                g.srcfile = ""
                graphs.append(g)
        else:
            for fn in input_files:
                try:
                    with open(fn, encoding="utf-8", errors="surrogateescape") as f:
                        src = f.read()
                except OSError as e:
                    sys.stderr.write(f"gvpr: cannot open {fn}: {e}\n" + USAGE)
                    return 1
                try:
                    gs = DotParser(src).parse_stream()
                except CompileError as e:
                    sys.stderr.write(f"{e}\n")
                    return 1
                for g in gs:
                    g.srcfile = fn
                    graphs.append(g)
    state = State(prog, arg_tokens, use_source=use_source, do_induce=induce,
                  outfile=outfile, verbose=verbose, input_files=input_files)
    try:
        rc = state.run(graphs)
    except RuntimeErrorGvpr as e:
        sys.stderr.write(f"gvpr: {e}\n")
        return 1
    finally:
        state.close()
    return rc

if __name__ == "__main__":
    raise SystemExit(main())
