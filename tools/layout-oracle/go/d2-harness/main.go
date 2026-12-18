// Command d2-harness compiles the D2 source embedded in a layout-oracle
// fixture with the pinned d2 reference and emits normalized layout JSON
// (node boxes/centers, edge routes, labels).  It is the Go reference harness
// for the TALA, d2grid, d2sequence2, d2near and d2ports fixture families.
package main

import (
	"context"
	"encoding/json"
	"errors"
	"flag"
	"fmt"
	"os"
	"strings"

	"github.com/d2lang/d2/d2graph"
	"github.com/d2lang/d2/d2layouts/d2dagrelayout"
	"github.com/d2lang/d2/d2layouts/d2elklayout"
	"github.com/d2lang/d2/d2layouts/d2talalayout"
	"github.com/d2lang/d2/d2lib"
)

type fixture struct {
	ID     string `json:"id"`
	Family string `json:"family"`
	Engine string `json:"engine"`
	Oracle struct {
		Layout   string `json:"layout"`
		D2Source string `json:"d2_source"`
	} `json:"oracle"`
}

type nodeOut struct {
	X      float64 `json:"x"`
	Y      float64 `json:"y"`
	Width  float64 `json:"width"`
	Height float64 `json:"height"`
	Kind   string  `json:"kind,omitempty"`
	Port   string  `json:"port,omitempty"`
	X0     float64 `json:"x0,omitempty"`
	Y0     float64 `json:"y0,omitempty"`
	X1     float64 `json:"x1,omitempty"`
	Y1     float64 `json:"y1,omitempty"`
}

type labelOut struct {
	Text           string  `json:"text"`
	X              float64 `json:"x"`
	Y              float64 `json:"y"`
	Width          float64 `json:"width,omitempty"`
	Height         float64 `json:"height,omitempty"`
	Position       string  `json:"position,omitempty"`
	Percentage     float64 `json:"percentage,omitempty"`
	HasPosition    bool    `json:"has_position"`
}

type edgeOut struct {
	ID    string      `json:"id"`
	Tail  string      `json:"tail"`
	Head  string      `json:"head"`
	Kind  string      `json:"kind,omitempty"`
	Label *labelOut   `json:"label"`
	Route [][2]float64 `json:"route"`
}

type layoutOut struct {
	Fixture string             `json:"fixture"`
	Family  string             `json:"family"`
	Tool    string             `json:"tool"`
	Version string             `json:"version"`
	Engine  string             `json:"engine"`
	Nodes   map[string]nodeOut `json:"nodes"`
	Edges   []edgeOut          `json:"edges"`
}

func builtin(name string) (d2graph.LayoutGraph, error) {
	switch strings.ToLower(name) {
	case "tala":
		return d2talalayout.DefaultLayout, nil
	case "dagre":
		return d2dagrelayout.DefaultLayout, nil
	case "elk":
		return d2elklayout.DefaultLayout, nil
	}
	return nil, fmt.Errorf("unknown d2 layout engine %q", name)
}

func main() {
	fixturePath := flag.String("fixture", "", "fixture JSON path")
	layoutName := flag.String("layout", "tala", "d2 overlay layout engine")
	version := flag.String("version", "d2@3c8f51c680eb46ef77df3c001bdef6d8070c4fb7", "reference version label")
	flag.Parse()
	if *fixturePath == "" {
		fmt.Fprintln(os.Stderr, "usage: d2-harness --fixture FIXTURE.json [--layout tala]")
		os.Exit(2)
	}
	raw, err := os.ReadFile(*fixturePath)
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var fx fixture
	if err := json.Unmarshal(raw, &fx); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	if strings.TrimSpace(fx.Oracle.D2Source) == "" {
		fmt.Fprintln(os.Stderr, "fixture has no oracle.d2_source")
		os.Exit(1)
	}
	engine := fx.Oracle.Layout
	if engine == "" {
		engine = *layoutName
	}
	opts := &d2lib.CompileOptions{
		InputPath: fx.ID + ".d2",
		Layout:    &engine,
		LayoutResolver: func(name string) (d2graph.LayoutGraph, error) {
			return builtin(name)
		},
		RouterResolver: func(name string) (d2graph.RouteEdges, error) {
			if strings.EqualFold(name, "tala") {
				return d2talalayout.RouteEdges, nil
			}
			return nil, nil
		},
	}
	diagram, _, err := d2lib.Compile(context.Background(), fx.Oracle.D2Source, opts)
	if err != nil {
		fmt.Fprintln(os.Stderr, "d2lib.Compile:", err)
		os.Exit(1)
	}
	if diagram == nil {
		fmt.Fprintln(os.Stderr, "d2lib.Compile returned no diagram")
		os.Exit(1)
	}
	out := layoutOut{
		Fixture: fx.ID,
		Family:  fx.Family,
		Tool:    "d2",
		Version: *version,
		Engine:  fx.Engine,
		Nodes:   make(map[string]nodeOut),
		Edges:   make([]edgeOut, 0, len(diagram.Connections)),
	}
	for i := range diagram.Shapes {
		s := &diagram.Shapes[i]
		if s.ID == "" || s.PortMarker != "" || strings.HasPrefix(s.ID, "root") {
			continue
		}
		if _, dup := out.Nodes[s.ID]; dup {
			continue
		}
		x := float64(s.Pos.X) + float64(s.Width)/2
		y := float64(s.Pos.Y) + float64(s.Height)/2
		n := nodeOut{
			X: x, Y: y, Width: float64(s.Width), Height: float64(s.Height),
			Kind: s.Type, Port: s.SequenceRole,
			X0: float64(s.Pos.X), Y0: float64(s.Pos.Y),
			X1: float64(s.Pos.X + s.Width), Y1: float64(s.Pos.Y + s.Height),
		}
		out.Nodes[s.ID] = n
	}
	for i := range diagram.Connections {
		c := &diagram.Connections[i]
		if strings.Contains(c.Src, "-lifeline-end-") || strings.Contains(c.Dst, "-lifeline-end-") {
			continue
		}
		e := edgeOut{ID: c.ID, Tail: c.Src, Head: c.Dst, Kind: c.SequenceRole}
		e.Route = make([][2]float64, 0, len(c.Route))
		for _, p := range c.Route {
			if p != nil {
				e.Route = append(e.Route, [2]float64{float64(p.X), float64(p.Y)})
			}
		}
		if c.HasLabel() || c.Label != "" {
			lbl := &labelOut{Text: c.Label, Position: c.LabelPosition, Percentage: c.LabelPercentage}
			if tl := c.GetLabelTopLeft(); tl != nil {
				lbl.X = float64(tl.X) + float64(c.LabelWidth)/2
				lbl.Y = float64(tl.Y) + float64(c.LabelHeight)/2
				lbl.Width = float64(c.LabelWidth)
				lbl.Height = float64(c.LabelHeight)
				lbl.HasPosition = true
			} else if len(c.Route) > 0 {
				mid := c.Route[len(c.Route)/2]
				lbl.X, lbl.Y = float64(mid.X), float64(mid.Y)
				lbl.HasPosition = true
			}
			if lbl.Text == "" && c.SequenceNumber > 0 {
				lbl.Text = c.PlainCaption()
			}
			e.Label = lbl
		}
		out.Edges = append(out.Edges, e)
	}
	if len(out.Nodes) == 0 {
		fmt.Fprintln(os.Stderr, "d2 harness produced no nodes")
		os.Exit(1)
	}
	enc := json.NewEncoder(os.Stdout)
	enc.SetIndent("", "  ")
	enc.SetEscapeHTML(false)
	if err := enc.Encode(out); err != nil && !errors.Is(err, os.ErrClosed) {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
}
