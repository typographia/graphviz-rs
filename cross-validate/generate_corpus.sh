#!/usr/bin/env bash
# 语料选取 + golden 生成(Task 3,spec §7)。
#
# 用法:
#   ./generate_corpus.sh                 # 重建 corpus/ + corpus.list + golden/ + golden/_meta.txt
#   ./generate_corpus.sh --golden-only
#
# 前置:C 参考已构建(bash build-ref.sh),即 ref-root/bin/dot 存在。
#
# corpus 组成:
#   corpus/custom/*.gv     手写专项最小图(源文件本身入库,见 REQUIRED_CUSTOM)
#   corpus/*.gv            上游 graphs/{directed,undirected} 全量 .gv 副本(平铺)
#   corpus.list            最终清单,每行一个相对 cross-validate/ 的路径
#
# golden(真值,gitignore,CI 可再生):
#   golden/canon/   <f>.canon       -Tcanon
#   golden/canon/   <f>.nop1.canon  -Knop1 -Tcanon   (Task 12 对拍用)
#   golden/canon/   <f>.nop2.canon  -Knop2 -Tcanon   (Task 12 对拍用)
#   golden/dot/     <f>.dot.out     -Tdot(默认 dot 引擎,M1 起对拍)
#   golden/svg/     <f>.svg         -Knop1 -Tsvg
#   golden/svg/     <f>.nop2.svg    -Knop2 -Tsvg
#   golden/plain/   <f>.plain       -Knop1 -Tplain
#
# C 行为要点(详见 SETUP.md):nop/nop1/nop2 是「不布局」引擎,要求每个节点已有
# pos 属性(neatoinit.c init_nop:无 pos 直接 agerrorf 并以非 0 退出)。因此对无
# pos 的语料,nop 系命令在 C 侧是「失败 + 部分输出」。处理约定:仅当 C 退出 0 才
# 落盘 golden 文件;失败者写入 golden/_meta.txt,由 runner 只对存在的 golden 对拍。
# 带 pos 的语料见 corpus/custom/custom-pos-*.gv(M0 nop SVG/plain 的对拍面)。
set -euo pipefail

# ref-root/golden 可能是指向共享检出目录的软链(甚至悬空),统一解析到真实路径。
HERE="$(cd "$(dirname "$0")" && pwd)"
REF_ROOT="$(readlink -f "$HERE/ref-root")"
CORPUS="$HERE/corpus"
CUSTOM="$CORPUS/custom"
GOLDEN="$(readlink -f "$HERE/golden")"
LIST="$HERE/corpus.list"
META="$GOLDEN/_meta.txt"
REF="$REF_ROOT/bin/dot"

# 语料来源:钉在 16.1.0 的构建 worktree(与参考二进制同一棵源码树)。
GV_SRC="${GV_C_REF:-$HOME/src.svg/graphviz-16.1.0}"
if [ ! -d "$GV_SRC/graphs" ]; then
  GV_SRC="${GV_C:-$HOME/src.svg/graphviz}"  # 兜底:共享克隆(内容应一致)
fi

# 手写专项必须覆盖的条目(brief Step 2 逐项清单 + pos 专项);文件即源,脚本只校验。
REQUIRED_CUSTOM=(
  custom-empty.gv            # 空图 digraph {}
  custom-single-node.gv      # 单节点
  custom-selfloop.gv         # 自环
  custom-multiedge.gv        # 平行边
  custom-anon-subgraph.gv    # 匿名子图
  custom-nested-cluster.gv   # 命名嵌套 cluster
  custom-record.gv           # record 标签
  custom-html-label.gv       # HTML-like 标签
  custom-ports.gv            # 端口 a:ne
  custom-utf8.gv             # UTF-8 名
  custom-quoted-id.gv        # 长 ID 引号规则
  custom-attr-defaults.gv    # 属性缺省值
  custom-undirected.gv       # 无向图 --(补充:上游无向样例仅 5 个)
  custom-pos-ellipse.gv      # pos + 椭圆 + 标签
  custom-pos-box.gv          # pos + box
  custom-pos-shapes.gv       # pos + 多形状
  custom-pos-labels.gv       # pos + 多行/字体族/字号/字色
  custom-pos-styles.gv       # pos + 样式与颜色
  custom-pos-edges.gv        # pos + 边/边标签
  custom-pos-utf8.gv         # pos + UTF-8 标签
  custom-pos-record-html.gv  # pos + record/HTML-like
  custom-pos-undirected.gv   # pos + 无向图
  custom-pos-cluster.gv      # pos + cluster
  custom-pos-pinned.gv       # pos + 钉住(!)/3 维 pos/自环
  custom-patchwork-area.gv   # area 节点/图属性 + inset + 非 cluster 子graph (W2)
)

# --engines: also regenerate the M2 per-engine golden groups
# (golden/<E>/ = -K<E> -Tsvg, golden/<E>-canon/ = -K<E> -Tcanon for the seven
# engines).  NOT part of the default ci.sh path: an engine group's presence
# is what makes cross_validate.rs' per-engine modes go live, and until an
# engine wave lands the port refuses that engine — so each wave generates its
# own groups at its close (design 2026-10-03-m2-all-engines-design.md §6.2).
GOLDEN_ONLY=0
ENGINES=0
for arg in "$@"; do
  case "$arg" in
    --golden-only) GOLDEN_ONLY=1 ;;
    --engines) ENGINES=1 ;;
    *) echo "unknown flag: $arg" >&2; exit 1 ;;
  esac
done

# The per-engine group list — resolved BEFORE any use (the meta-append at the
# golden loop cites it under `set -u`, and the engines section reuses it).
M2_ENGINES="${M2_ENGINES:-neato fdp sfdp twopi circo patchwork osage}"

# ---------------------------------------------------------------- corpus 重建
if [ "$GOLDEN_ONLY" -eq 0 ]; then
  [ -d "$CORPUS" ] || mkdir -p "$CORPUS"
  mkdir -p "$CUSTOM"

  # 只清上游平铺副本(corpus/*.gv);corpus/custom/*.gv 是入库的手写源文件,不清。
  find "$CORPUS" -maxdepth 1 -name '*.gv' -type f -delete

  # 上游语料平铺拷入(basename 无冲突,已用 sort/uniq 验证)。
  # 16.1.0 源树没有 graphs/large(旧版才有,内容为独立 tarball),缺失时跳过。
  for sub in directed undirected large; do
    if [ -d "$GV_SRC/graphs/$sub" ]; then
      cp "$GV_SRC/graphs/$sub/"*.gv "$CORPUS/"
    else
      echo "note: $GV_SRC/graphs/$sub 不存在,跳过" >&2
    fi
  done

  # 手写专项:校验逐项覆盖。
  for f in "${REQUIRED_CUSTOM[@]}"; do
    if [ ! -f "$CUSTOM/$f" ]; then
      echo "ERROR: 缺少手写专项语料 corpus/custom/$f" >&2
      exit 1
    fi
  done
fi

# ---------------------------------------------------------------- corpus.list
( cd "$HERE" && find corpus -name '*.gv' -type f | LC_ALL=C sort ) > "$LIST"
N_CORPUS=$(wc -l < "$LIST")

# ---------------------------------------------------------------- golden 生成
# 默认(控制器维护)模式:全量替换。--engines(引擎波)模式:对 M0 共享组
# 只增不删——golden 内容 = C 参考对语料文件的输出,与生成分支无关,可安全
# 并集;本树语料清单之外的既有条目一律保留(并行波的种子 golden 不被清)。
# 2026-10-05 事故:引擎波经 --golden-only 从自己 90 文件的清单穿透共享
# golden 符号链接全量重写 M0 组,删掉了另一波刚落的 3 个种子 canon golden
# (91→90)。自此引擎波对 M0 组只有增量权;全量替换只属于默认模式。
for d in canon dot svg plain; do
  mkdir -p "$GOLDEN/$d"
  # numeric idiom — ENGINES holds 0/1, and `[ -z "0" ]` is FALSE, which made
  # the default-mode wipe dead code (margin-fix finding, 2026-10-06)
  if [ "$ENGINES" -eq 0 ]; then
    find "$GOLDEN/$d" -maxdepth 1 -type f -delete
  fi
done

# gen <子目录> <文件名> <dot 参数...>
# 仅当 C 参考退出 0 才落盘(失败时 C 可能已写出部分输出,必须丢弃)。
gen() {
  local sub="$1" name="$2"; shift 2
  if "$REF" "$@" > "$GOLDEN/$sub/$name.part" 2> "$GOLDEN/$sub/$name.err"; then
    rm -f "$GOLDEN/$sub/$name.err"
    mv "$GOLDEN/$sub/$name.part" "$GOLDEN/$sub/$name"
    return 0
  fi
  head -1 "$GOLDEN/$sub/$name.err" > "$GOLDEN/$sub/$name.err1"
  rm -f "$GOLDEN/$sub/$name.part" "$GOLDEN/$sub/$name.err"
  return 1
}

# meta 只在默认(全量)模式下重写;engines 模式增量追加标记行,不清史。
if [ "$ENGINES" -eq 0 ]; then
  {
    echo "# golden/_meta.txt — 由 cross-validate/generate_corpus.sh 生成,勿手编"
    echo "anchor: graphviz 16.1.0 @ e41c710710be080ad37af1b51c6e2f8beffa9ee5"
    echo "ref-version: $("$REF" -V 2>&1)"
    echo "corpus: $N_CORPUS"
    echo
  } > "$META"
else
  echo "engines-mode regen: corpus=$N_CORPUS engines=[$M2_ENGINES] (M0 组增量合并,meta 未重写)" >> "$META"
fi

n_canon=0; n_dot=0; n_svg=0; n_svg2=0; n_plain=0; n_nop1canon=0; n_nop2canon=0
n_fail=0
while IFS= read -r f; do
  src="$HERE/$f"
  base="$(basename "$f")"

  if gen canon "$base.canon" -Tcanon "$src"; then n_canon=$((n_canon+1));
  else echo "fail: canon - $f - $(cat "$GOLDEN/canon/$base.canon.err1")" >> "$META"; n_fail=$((n_fail+1)); fi
  rm -f "$GOLDEN/canon/$base.canon.err1"

  if gen canon "$base.nop1.canon" -Knop1 -Tcanon "$src"; then n_nop1canon=$((n_nop1canon+1));
  else echo "fail: canon-nop1 - $f - $(cat "$GOLDEN/canon/$base.nop1.canon.err1")" >> "$META"; fi
  rm -f "$GOLDEN/canon/$base.nop1.canon.err1"

  if gen canon "$base.nop2.canon" -Knop2 -Tcanon "$src"; then n_nop2canon=$((n_nop2canon+1));
  else echo "fail: canon-nop2 - $f - $(cat "$GOLDEN/canon/$base.nop2.canon.err1")" >> "$META"; fi
  rm -f "$GOLDEN/canon/$base.nop2.canon.err1"

  if gen dot "$base.dot.out" -Tdot "$src"; then n_dot=$((n_dot+1));
  else echo "fail: dot - $f - $(cat "$GOLDEN/dot/$base.dot.out.err1")" >> "$META"; fi
  rm -f "$GOLDEN/dot/$base.dot.out.err1"

  if gen svg "$base.svg" -Knop1 -Tsvg "$src"; then n_svg=$((n_svg+1));
  else echo "fail: svg-nop1 - $f - $(cat "$GOLDEN/svg/$base.svg.err1")" >> "$META"; fi
  rm -f "$GOLDEN/svg/$base.svg.err1"

  if gen svg "$base.nop2.svg" -Knop2 -Tsvg "$src"; then n_svg2=$((n_svg2+1));
  else echo "fail: svg-nop2 - $f - $(cat "$GOLDEN/svg/$base.nop2.svg.err1")" >> "$META"; fi
  rm -f "$GOLDEN/svg/$base.nop2.svg.err1"

  if gen plain "$base.plain" -Knop1 -Tplain "$src"; then n_plain=$((n_plain+1));
  else echo "fail: plain-nop1 - $f - $(cat "$GOLDEN/plain/$base.plain.err1")" >> "$META"; fi
  rm -f "$GOLDEN/plain/$base.plain.err1"
done < "$LIST"

echo "corpus: $N_CORPUS graphs (custom: $(find "$CUSTOM" -name '*.gv' | wc -l))"
echo "golden: canon=$n_canon nop1.canon=$n_nop1canon nop2.canon=$n_nop2canon dot=$n_dot svg(nop1)=$n_svg svg(nop2)=$n_svg2 plain(nop1)=$n_plain"
if [ "$n_canon" -eq 0 ]; then
  echo "ERROR: 无任何 golden 生成成功,C 参考构建可能损坏" >&2
  exit 1
fi

# ---------------------------------------------------------------- per-engine golden groups (M2, --engines)
# golden/<E>/       <f>.svg          -K<E> -Tsvg      (design §6.2 gate 1)
# golden/<E>-canon/ <f>.canon        -K<E> -Tcanon
# golden/<E>-plain/ <f>.plain        -K<E> -Tplain     (design §6.2: canon+svg+plain)
# Only successful C runs land (the `gen` contract), so an engine whose
# reference run fails a file simply has fewer goldens — the sweep's floors
# carry the expectation (sfdp: 1/87, the custom-empty.gv guard,
# sfdpinit.c:232; every other engine 87/87, design Appendix A A6).
if [ "$ENGINES" -eq 1 ]; then
  # M2_ENGINES env override: an engine wave generates ONLY its own groups
  # (a not-yet-ported engine's group would go red against the port's stub
  # refusal), e.g. `M2_ENGINES=patchwork ./generate_corpus.sh --engines`.
  M2_ENGINES="${M2_ENGINES:-neato fdp sfdp twopi circo patchwork osage}"
  for E in $M2_ENGINES; do
    mkdir -p "$GOLDEN/$E" "$GOLDEN/$E-canon" "$GOLDEN/$E-plain"
    find "$GOLDEN/$E" -maxdepth 1 -type f -delete
    find "$GOLDEN/$E-canon" -maxdepth 1 -type f -delete
    find "$GOLDEN/$E-plain" -maxdepth 1 -type f -delete
  done
  n_svg_e=0; n_canon_e=0; n_plain_e=0
  while IFS= read -r f; do
    src="$HERE/$f"
    base="$(basename "$f")"
    for E in $M2_ENGINES; do
      if gen "$E" "$base.svg" -K"$E" -Tsvg "$src"; then n_svg_e=$((n_svg_e+1)); fi
      rm -f "$GOLDEN/$E/$base.svg.err1"
      if gen "$E-canon" "$base.canon" -K"$E" -Tcanon "$src"; then n_canon_e=$((n_canon_e+1)); fi
      rm -f "$GOLDEN/$E-canon/$base.canon.err1"
      if gen "$E-plain" "$base.plain" -K"$E" -Tplain "$src"; then n_plain_e=$((n_plain_e+1)); fi
      rm -f "$GOLDEN/$E-plain/$base.plain.err1"
    done
  done < "$LIST"
  echo "golden(engines): svg_total=$n_svg_e canon_total=$n_canon_e plain_total=$n_plain_e over 7 engines (per-dir inventories: $(for E in $M2_ENGINES; do printf '%s=%s/%s/%s ' "$E" "$(ls "$GOLDEN/$E" | wc -l)" "$(ls "$GOLDEN/$E-canon" | wc -l)" "$(ls "$GOLDEN/$E-plain" | wc -l)"; done))"
fi
# M4: the engine override must never be able to touch the DOT groups —
# golden/{canon,dot,svg,plain} are regenerated only by the default (no
# --engines) path above; assert the override was engine names only.
if [ "$ENGINES" -eq 1 ]; then
  for E in $M2_ENGINES; do
    case "$E" in
      neato|fdp|sfdp|twopi|circo|patchwork|osage) ;;
      *) echo "ERROR: M2_ENGINES may only name engine spellings, got '$E'" >&2; exit 1 ;;
    esac
  done
fi
