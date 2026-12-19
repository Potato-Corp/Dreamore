#!/bin/bash
# Все тесты быстрее: сборка один раз, потом N отдельных процессов, в каждом --test-threads=1
# (зерно мира у процессов своё, гонки terrain::lock_seed нет). Пример: bash scripts/test_fast.sh [6]
cd "$(dirname "$0")/.." || exit 1
n=${1:-6}
exe=$(cargo test --no-run 2>&1 | tee /dev/stderr 2>/dev/null | sed -n 's/.*Executable.*(\(.*\))/\1/p' | tr '\\' '/')
[ -f "$exe" ] || { echo "тесты не собрались"; cargo test --no-run 2>&1 | grep -A6 '^error' | head -40; exit 1; }
out=$(mktemp -d); export CARGO_MANIFEST_DIR="$PWD"
"$exe" --list 2>/dev/null | tr -d '\r' | sed -n 's/: test$//p' > "$out/all"
pids=()
for i in $(seq 0 $((n - 1))); do
  mapfile -t names < <(awk -v n="$n" -v i="$i" 'NR % n == i' "$out/all")
  "$exe" --exact "${names[@]}" --test-threads=1 > "$out/$i.txt" 2>&1 & pids+=($!)
done
bad=0; for p in "${pids[@]}"; do wait "$p" || bad=1; done
echo "всего в списке: $(wc -l < "$out/all")"
grep -h '^test result' "$out"/*.txt
grep -hE '^test .*FAILED|panicked at' "$out"/*.txt
echo "журналы: $out"; exit $bad
