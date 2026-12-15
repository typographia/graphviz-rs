#!/usr/bin/env bash
# C 参考构建(spec §4/§7)。钉死配置,产物仅本目录(ref-root/)。
#
# Controller ruling P6 (binding): 共享浅克隆 ~/src.svg/graphviz 是多个并行任务
# 共用的,禁止在其中 checkout 16.1.3 tag。因此 16.1.3 通过一次性 git worktree
# (~/src.svg/graphviz-16.1.3)构建;该路径可用环境变量 GV_C_REF 覆盖,共享克隆
# 路径可用 GV_C 覆盖。详见 SETUP.md。
set -euo pipefail
# 本仓库各工作树把 cross-validate/{ref-root,golden,corpus} 软链到共享检出目录。
# ref-root 可能是尚无目标的悬空软链(make install 的 mkdir -p 会在其上失败),
# 故统一用 readlink -f 解析到真实路径再操作;非软链布局下 readlink -f 是恒等变换。
HERE="$(cd "$(dirname "$0")" && pwd)"
REF_ROOT="$(readlink -f "$HERE/ref-root")"
mkdir -p "$REF_ROOT"
GV_SRC="${GV_C:-$HOME/src.svg/graphviz}"
GV_REF="${GV_C_REF:-$HOME/src.svg/graphviz-16.1.3}"
VER=16.1.3
COMMIT=31c6e755eec2dab1fdc048e9ba6b03be920b8e7a

# 确保 16.1.3 worktree 存在(只在缺失时创建,不影响共享克隆的检出状态)。
if [ ! -f "$GV_REF/configure.ac" ]; then
  (cd "$GV_SRC"
   git fetch --depth 1 origin tag "$VER" 2>/dev/null || true
   git -c advice.detachedHead=false worktree add "$GV_REF" "$COMMIT")
fi
cd "$GV_REF"

# gen_version.py 需要真实历史才能把 16.1.3 tag 判为 stable;depth=1 的浅克隆会
# 让它误报成 "16.1.1~dev.<date>"(该字符串会写进 -V 和 -Tsvg 输出)。此处只在
# 尚为浅克隆时补抓少量历史,不改变共享克隆的检出状态。
if [ "$(git rev-parse --is-shallow-repository)" = "true" ]; then
  git fetch --deepen=60 origin
fi

./autogen.sh

# 需要 libgts-dev(GTS 0.7.x);HAVE_GTS 启用 sfdp prism/三角平滑与多边路由。
# 钉死配置:pangocairo 必须 no(→ 文本度量走 gvc 内置 estimator 路径)。
# 其余可选插件(rsvg/gdk/libgd/webp/...)一律显式关闭 = 最小可构建集。
./configure --with-pangocairo=no --disable-shared --enable-static \
  --without-x --prefix="$REF_ROOT" \
  --with-rsvg=no --with-gdk=no --with-gdk-pixbuf=no --with-libgd=no \
  --with-webp=no --with-poppler=no --with-ghostscript=no --with-lasi=no \
  --with-glade=no --with-qt=no --with-smyrna=no --with-glut=no \
  --with-gtk=no --with-gtkgl=no --with-gtkglext=no \
  --with-ann=no --with-devil=no --enable-swig=no

make -j"$(nproc)"
make install

# --disable-shared 时 autotools 只装 dot_static(全部插件静态内联,DEMAND_LOADING=0,
# 无需 config6);提供 bin/dot 作为等价入口,保持 "dot -V" 的惯例用法。
if [ ! -e "$REF_ROOT/bin/dot" ] && [ ! -L "$REF_ROOT/bin/dot" ]; then
  ln -s dot_static "$REF_ROOT/bin/dot"
fi

"$REF_ROOT/bin/dot" -V  # 预期输出 dot - graphviz version 16.1.3 (<commit date>)

