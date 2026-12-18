---
schema: paperdraw/plan-v1
id: paperdraw-markdown
kind: experiment
plan.conclusion: attention beats baselines
plan.figure_type: architecture
plan.layout_width: double-column
plan.palette: muted
preferences.density: medium
preferences.colors: #123456, #654321
preferences.typefaces: Source Sans Pro, Lexend
preferences.avoid_ai_habits: true
reference.paths: kinds/first-figure/pool/trustgen-f1.png
reference.standard: colour depth/layout density/detail
---
# PaperDraw plan

## figure figure-1 first-figure
figure_plan.content: encoder/decoder attention
figure_plan.composition: two-column
figure_plan.colors: muted
figure_plan.labels: Input Embedding; Multi-Head Attention; Output Probabilities
preferences.density: medium
node input: Input Embedding
node attn: Multi-Head Attention
edge input -> attn: attention

## table experiment-table experiment
table_plan.caption: BLEU scores
table_plan.columns: Model, BLEU
table_plan.rows: baseline | 20.1; ours | 27.5
table_plan.notes: best in bold
preferences.density: dense

## artist artist-1
variant.model: claude
variant.selected: true
figure_id: figure-1

## proofread proof-1
proofread.fact_errors: none
proofread.technical_errors: arrow mismatch
figure_id: figure-1

## install install-1
install.target: paper.tex
install.figure_env: figure*
install.installed: true
figure_id: figure-1

## latex_source paper-source
file: paper.tex
figure_env: figure*
section: Introduction
content: \includegraphics{attention-figure-1.pdf}
