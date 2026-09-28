#!/usr/bin/env bash
# Reproduces the data-row counts in migration/inventory-receipt.txt.
# A category is "1:1" when its row count equals its site-list count.
set -euo pipefail
cd "$(cd "$(dirname "$0")" && pwd)"

count_data() { # data rows = lines minus '#' comments minus the column header
  awk 'BEGIN{n=0} /^#/{next} $1=="file"{next} {n++} END{print n+0}' "$1"
}

printf 'inventory.tsv      %s\n' "$(count_data inventory.tsv)"
printf 'inventory.guards   %s (site list: %s)\n' \
  "$(count_data inventory.guards.tsv)" "$(wc -l < inventory-sites/guard-returns.txt)"
printf 'inventory.intdiv   %s (site list: %s)\n' \
  "$(count_data inventory.intdiv.tsv)" "$(wc -l < inventory-sites/int-div-sites.txt)"
printf 'inventory.walks    %s (site list: %s)\n' \
  "$(count_data inventory.walks.tsv)" "$(wc -l < inventory-sites/list-walks.txt)"
if [ -f inventory.macros.tsv ]; then
  printf 'inventory.macros   %s (distinct macros: %s)\n' \
    "$(count_data inventory.macros.tsv)" \
    "$(cut -f1 inventory-sites/macro-count.tsv | sort -u | wc -l)"
else
  echo 'inventory.macros   (pending)'
fi
if [ -f inventory.blindsides.tsv ]; then
  printf 'inventory.blindsides %s (audit-b sites: %s, 1:1 classes DRAIN/STATICS/TRUNC/PACKRC)\n' \
    "$(count_data inventory.blindsides.tsv)" \
    "$(grep -cE '^[a-z]' inventory-sites/audit-b-sites.txt)"
fi
