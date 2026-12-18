#!/usr/bin/env node
// Reference oracle for the dagre fixture family using pinned @dagrejs/dagre 3.1.1.
// Usage: node dagre_oracle.js <fixture.json> [--out layout.json]
'use strict';
const fs = require('fs');
const path = require('path');

const ROOT = path.resolve(__dirname, '..');

function resolveDagre() {
  const candidates = [];
  if (process.env.DAGRE_MODULE) candidates.push(process.env.DAGRE_MODULE);
  candidates.push(path.join(ROOT, 'node', 'node_modules', '@dagrejs', 'dagre'));
  for (const c of candidates) {
    try { return require(c); } catch (e) { /* try next */ }
  }
  return require('@dagrejs/dagre');
}

function parseArgs(argv) {
  let fixture = null, out = null;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === '--out') out = argv[++i];
    else if (!fixture) fixture = argv[i];
  }
  if (!fixture) { console.error('usage: dagre_oracle.js FIXTURE.json [--out FILE]'); process.exit(2); }
  return { fixture, out };
}

function main() {
  const { fixture, out } = parseArgs(process.argv.slice(2));
  const fx = JSON.parse(fs.readFileSync(fixture, 'utf8'));
  const dagre = resolveDagre();
  const g = new dagre.graphlib.Graph({ multigraph: true });
  const opts = Object.assign({}, (fx.oracle && fx.oracle.options) || {});
  g.setGraph(opts);
  g.setDefaultEdgeLabel(() => ({}));
  const spec = fx.graph;
  for (const n of spec.nodes || []) {
    g.setNode(n.id, { width: Number(n.width || 72), height: Number(n.height || 36) });
  }
  const fixtureEdges = spec.edges || [];
  fixtureEdges.forEach((e, i) => {
    const attrs = {};
    if (e.label !== undefined && e.label !== null) {
      attrs.label = String(e.label);
      attrs.width = Math.max(16, String(e.label).length * 7);
      attrs.height = 16;
    }
    g.setEdge(e.tail.split(':')[0], e.head.split(':')[0], attrs, 'e' + i);
  });
  dagre.layout(g);
  const nodes = {};
  for (const n of spec.nodes || []) {
    const rn = g.node(n.id);
    if (!rn) continue;
    const w = Number(rn.width || 0), h = Number(rn.height || 0);
    nodes[n.id] = {
      x: Number(rn.x), y: Number(rn.y), width: w, height: h,
      x0: Number(rn.x) - w / 2, y0: Number(rn.y) - h / 2,
      x1: Number(rn.x) + w / 2, y1: Number(rn.y) + h / 2,
    };
    if (n.label !== undefined) nodes[n.id].label_text = String(n.label);
  }
  const edges = fixtureEdges.map((e, i) => {
    const re = g.edge(e.tail.split(':')[0], e.head.split(':')[0], 'e' + i) || {};
    const route = (re.points || []).map(p => [Number(p.x), Number(p.y)]);
    let label = null;
    if (e.label !== undefined && e.label !== null) {
      let lx = re.x, ly = re.y;
      if ((lx === undefined || ly === undefined) && route.length) {
        const mid = route[Math.floor(route.length / 2)];
        lx = mid[0]; ly = mid[1];
      }
      const w = Math.max(16, String(e.label).length * 7);
      label = { text: String(e.label), x: lx !== undefined ? Number(lx) : null, y: ly !== undefined ? Number(ly) : null, width: w, height: 16, has_position: lx !== undefined && ly !== undefined };
    }
    return { id: 'e' + i, tail: e.tail, head: e.head, label, route };
  });
  const output = {
    fixture: fx.id, family: fx.family, tool: 'dagre', version: '3.1.1', engine: fx.engine,
    nodes, edges,
  };
  const text = JSON.stringify(output, null, 2) + '\n';
  if (out) fs.writeFileSync(out, text); else process.stdout.write(text);
}

try { main(); } catch (err) { console.error(err && err.stack || err); process.exit(1); }
