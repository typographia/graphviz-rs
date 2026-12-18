#!/usr/bin/env node
// Reference oracle for the ELK fixture families using pinned elkjs 0.12.0.
// Usage: node elk_oracle.js <fixture.json> [--out layout.json]
// Module resolution: ELK_BUNDLED env, tools/layout-oracle/node/node_modules,
// the pinned local reference tree, then a normal require('elkjs').
'use strict';
const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..');

function resolveElk() {
  const candidates = [];
  if (process.env.ELK_BUNDLED) candidates.push(process.env.ELK_BUNDLED);
  candidates.push(path.join(ROOT, 'node', 'node_modules', 'elkjs', 'lib', 'elk.bundled.js'));
  candidates.push('/home/nzinfo/src.note/cardnote/.refer-src/elkjs/lib/elk.bundled.js');
  for (const c of candidates) {
    if (fs.existsSync(c)) return require(c);
  }
  return require('elkjs/lib/elk.bundled.js');
}

// ELK's sporeOverlap/sporeCompaction use unseeded Math.random in elkjs
// 0.12.0.  Install a deterministic Mulberry32 PRNG so goldens are
// reproducible; the seed comes from elk.randomSeed or defaults to 1.
function seedMathRandom(seed) {
  let a = (Number(seed) >>> 0) || 1;
  Math.random = function () {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function parseArgs(argv) {
  let fixture = null, out = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--out') out = argv[++i];
    else if (!fixture) fixture = argv[i];
  }
  if (!fixture) { console.error('usage: elk_oracle.js FIXTURE.json [--out FILE]'); process.exit(2); }
  return { fixture, out };
}

function edgeLabelDims(text) {
  const s = String(text || '');
  return { width: Math.max(16, s.length * 7), height: 16 };
}

async function main() {
  const { fixture, out } = parseArgs(process.argv.slice(2));
  const fx = JSON.parse(fs.readFileSync(fixture, 'utf8'));
  const opts = Object.assign({}, (fx.oracle && fx.oracle.options) || {});
  const g = fx.graph;
  const graph = { id: 'root', layoutOptions: opts, children: [], edges: [] };
  const nodeById = new Map();
  for (const n of g.nodes || []) {
    const node = {
      id: n.id,
      width: Number(n.width || 72),
      height: Number(n.height || 36),
    };
    const attrs = n.attrs || {};
    if (attrs.pos) {
      // Fixture pos is handled as a center in points; ELK fixed expects
      // top-left input coordinates.  Converted deterministically here.
      const [px, py] = attrs.pos.split(',').map(Number);
      node.x = px - node.width / 2;
      node.y = py - node.height / 2;
    }
    graph.children.push(node);
    nodeById.set(node.id, node);
  }
  const fixtureEdges = g.edges || [];
  fixtureEdges.forEach((e, i) => {
    const edge = {
      id: 'e' + i,
      sources: [e.tail.split(':')[0]],
      targets: [e.head.split(':')[0]],
    };
    if (e.label !== undefined && e.label !== null) {
      const dims = edgeLabelDims(e.label);
      edge.labels = [{ id: 'l' + i, text: String(e.label), width: dims.width, height: dims.height }];
    }
    graph.edges.push(edge);
  });

  seedMathRandom(opts["elk.randomSeed"] !== undefined ? opts["elk.randomSeed"] : 1);
  const ELK = resolveElk();
  const elk = new ELK();
  const result = await elk.layout(graph);
  const nodes = {};
  for (const c of result.children || []) {
    const x0 = Number(c.x || 0), y0 = Number(c.y || 0);
    const w = Number(c.width || 0), h = Number(c.height || 0);
    nodes[c.id] = {
      x: x0 + w / 2, y: y0 + h / 2, width: w, height: h,
      x0, y0, x1: x0 + w, y1: y0 + h,
    };
    const src = (g.nodes || []).find(n => n.id === c.id);
    if (src && src.label !== undefined) nodes[c.id].label_text = String(src.label);
  }
  const resultEdges = new Map((result.edges || []).map(e => [e.id, e]));
  const edges = fixtureEdges.map((e, i) => {
    const re = resultEdges.get('e' + i) || {};
    let route = [];
    for (const sec of re.sections || []) {
      const pts = [];
      if (sec.startPoint) pts.push(sec.startPoint);
      for (const b of sec.bendPoints || []) pts.push(b);
      if (sec.endPoint) pts.push(sec.endPoint);
      for (const p of pts) {
        const v = [Number(p.x), Number(p.y)];
        const last = route[route.length - 1];
        if (!last || Math.abs(last[0] - v[0]) > 1e-9 || Math.abs(last[1] - v[1]) > 1e-9) route.push(v);
      }
    }
    let label = null;
    if (e.label !== undefined && e.label !== null) {
      let lx = null, ly = null, lw = 0, lh = 0;
      const rl = (re.labels || [])[0];
      if (rl && rl.x !== undefined && rl.y !== undefined) {
        lw = Number(rl.width || 0); lh = Number(rl.height || 0);
        lx = Number(rl.x) + lw / 2; ly = Number(rl.y) + lh / 2;
      } else if (route.length) {
        const mid = route[Math.floor(route.length / 2)];
        lx = mid[0]; ly = mid[1];
      }
      const dims = edgeLabelDims(e.label);
      label = { text: String(e.label), x: lx, y: ly, width: lw || dims.width, height: lh || dims.height, has_position: lx !== null && ly !== null };
    }
    return {
      id: re.id || ('e' + i), tail: e.tail, head: e.head,
      label, route,
    };
  });
  const output = {
    fixture: fx.id, family: fx.family, tool: 'elkjs', version: '0.12.0', engine: fx.engine,
    nodes, edges,
  };
  const text = JSON.stringify(output, null, 2) + '\n';
  if (out) fs.writeFileSync(out, text); else process.stdout.write(text);
}

main().catch(err => { console.error(err && err.stack || err); process.exit(1); });
