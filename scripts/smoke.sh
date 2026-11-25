#!/bin/sh
set -eu
bin=$1
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT HUP INT TERM
"$bin" pack fixtures/joined.mbr "$temp/sheet.mb" --verified
"$bin" layout "$temp/sheet.mb" > "$temp/layout.tsv"
grep -q 'layout.*read=240' "$temp/layout.tsv"
"$bin" audit "$temp/sheet.mb" --faces > "$temp/audit.tsv"
grep -q 'archive.*valid.*faces=3.*issues=0' "$temp/audit.tsv"
grep -q 'edge.*10:1:0.*20:2:0.*seam:' "$temp/audit.tsv"
"$bin" unpack "$temp/sheet.mb" "$temp/unpacked.mbr"
"$bin" pack "$temp/unpacked.mbr" "$temp/repacked.mb" --verified
cmp "$temp/sheet.mb" "$temp/repacked.mb"
"$bin" export "$temp/sheet.mb" "$temp/selected.obj" --pieces 10 --box 0,3,0:0,3,0
test "$(grep -c '^f ' "$temp/selected.obj")" = 2
test "$(grep -c '^v ' "$temp/selected.obj")" = 4
grep -q '^# face 20:2 .*closure$' "$temp/selected.obj"
"$bin" export "$temp/sheet.mb" "$temp/seed.obj" --pieces 10 --box 0,3,0:0,3,0 --mode seeds
test "$(grep -c '^f ' "$temp/seed.obj")" = 1
"$bin" stats "$temp/sheet.mb" > "$temp/stats.tsv"
grep -q 'selection.*faces=3.*vertices=7.*positions=4' "$temp/stats.tsv"
"$bin" preview "$temp/sheet.mb" "$temp/mesh.svg" --view iso --labels
grep -q 'id="face-20-2"' "$temp/mesh.svg"
"$bin" section "$temp/sheet.mb" z 1 > "$temp/section.tsv"
grep -q '^segment.*20:2.*2,-2@edge/1.*4,-2@edge/2' "$temp/section.tsv"
"$bin" route "$temp/sheet.mb" 20:2 10:1 > "$temp/route.tsv"
grep -q '^route.*found.*steps=1' "$temp/route.tsv"
"$bin" stars "$temp/sheet.mb" --all > "$temp/stars.tsv"
grep -q '^stars.*boundary=7' "$temp/stars.tsv"
"$bin" compare "$temp/sheet.mb" "$temp/repacked.mb"
"$bin" partition "$temp/sheet.mb" "$temp/partitions"
test "$(grep -c '^f ' "$temp/partitions/component-10-1.obj")" = 2
test "$(grep -c '^f ' "$temp/partitions/component-30-1.obj")" = 1
printf '%s\n' 'PASS public joined mesh, query closure, section, route and partition'
