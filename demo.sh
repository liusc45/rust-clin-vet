#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export LC_ALL=C

cargo build --release --quiet
bin="${CARGO_TARGET_DIR:-target}/release/rust-clin-vet"
tmp=$(mktemp -d "${CARGO_TARGET_DIR:-target}/demo.XXXXXXXX")
pid=
cleanup() {
    if [[ -n $pid ]]; then
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    fi
    rm -rf "$tmp"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

port=$(python3 - "${PORT:-8081}" <<'PY'
import socket, sys
with socket.socket() as sock:
    try:
        sock.bind(("127.0.0.1", int(sys.argv[1])))
    except OSError:
        sock.bind(("127.0.0.1", 0))
    print(sock.getsockname()[1])
PY
)
rust="http://127.0.0.1:$port"
java=${JAVA_URL:-}
java=${java%/}
export NO_PROXY="127.0.0.1,${NO_PROXY:-}"
export no_proxy="127.0.0.1,${no_proxy:-}"
start=${EPOCHREALTIME/./}
PORT=$port "$bin" --demo </dev/null >"$tmp/server.log" 2>&1 &
pid=$!
until [[ $(curl -qs --max-time 1 -o /dev/null -w '%{http_code}' "$rust/duenio/traer") == 200 ]]; do
    if ! kill -0 "$pid" 2>/dev/null || (( ${EPOCHREALTIME/./} - start > 10000000 )); then
        echo "Error de arranque en $rust" >&2
        exit 1
    fi
    sleep 0.005
done
elapsed=$(( ${EPOCHREALTIME/./} - start ))
cold=$(printf '%d.%03d ms' "$((elapsed / 1000))" "$((elapsed % 1000))")
rss=$(ps -o rss= -p "$pid" | awk '{print $1 " KiB"}')
size=$(wc -c < "$bin")
echo "Demo Rust Axum  $rust"
echo "Primer 200 en /duenio/traer: $cold | Release: $size bytes | RSS: $rss"

fetch() {
    local base=$1 path=$2 name=$3
    curl -qsS -i --max-time 10 "$base$path" > "$tmp/response"
    python3 - "$tmp/response" "$tmp/$name.json" "$name" <<'PY'
import json, sys
from pathlib import Path
headers, body = Path(sys.argv[1]).read_bytes().split(b"\r\n\r\n", 1)
lines = headers.decode("latin1").splitlines()
content_type = next((s for s in lines if s.lower().startswith("content-type:")), "")
print(lines[0], content_type, sep="\n")
if lines[0].split()[1] != "200" or "application/json" not in content_type.lower():
    sys.exit("Se esperaba HTTP 200 con application/json")
data = json.loads(body)
if sys.argv[3] == "Rust" and not data:
    sys.exit("Respuesta demo vacía")
print(body.decode())
Path(sys.argv[2]).write_text(json.dumps(data, sort_keys=True, indent=2) + "\n")
PY
}

differences=0
for path in /mascotas/traer /mascotas/traer-duenios /mascotas/traer-caniches; do
    printf '\nRust GET %s\n' "$path"
    fetch "$rust" "$path" Rust
    if [[ -n $java ]]; then
        echo "Java GET $path"
        fetch "$java" "$path" Java
        if diff -u -L Java -L Rust "$tmp/Java.json" "$tmp/Rust.json"; then
            echo "JSON idéntico"
        else
            differences=1
        fi
    fi
done

sample() {
    local url=$1/duenio/traer
    if command -v oha >/dev/null; then
        oha -n 200 -c 1 --no-tui "$url"
    elif command -v wrk >/dev/null; then
        wrk -t1 -c1 -d3s --latency "$url"
    elif command -v hey >/dev/null; then
        hey -n 200 -c 1 "$url"
    else
        # One curl process reuses the connection across the 200 transfers.
        local args=()
        for ((i=0; i<200; i++)); do args+=(-o /dev/null "$url"); done
        local begin=${EPOCHREALTIME/./}
        curl -qsS --fail-early --max-time 5 -w '%{http_code} %{time_total}\n' "${args[@]}" > "$tmp/times"
        local duration=$(( ${EPOCHREALTIME/./} - begin ))
        python3 -c '
import sys
rows = [line.split() for line in sys.stdin]
if len(rows) != 200 or any(code != "200" for code, _ in rows):
    sys.exit("Muestra incompleta o respuesta distinta de 200")
ms = sorted(float(t)*1000 for _, t in rows)
rate = 200000000/int(sys.argv[1])
print(f"curl n=200 | avg {sum(ms)/200:.3f} ms | p50 {ms[99]:.3f} ms | p99 {ms[197]:.3f} ms | {rate:.1f} req/s")
with open(sys.argv[2], "w") as out:
    print(f"{rate:.1f} req/s", file=out)
' "$duration" "$tmp/$2.rate" < "$tmp/times"
    fi
}

printf '\nMuestra secuencial GET /duenio/traer (Rust)\n'
sample "$rust" rust
rust_sample="ver muestra Rust"
if [[ -s $tmp/rust.rate ]]; then rust_sample=$(<"$tmp/rust.rate"); fi
pending="pendiente de medir en VPS con Docker"
java_local=$pending
java_sample=$pending
if [[ -n $java ]]; then
    echo "Muestra secuencial GET /duenio/traer (Java)"
    sample "$java" java
    java_local="no disponible por HTTP"
    java_sample="ver muestra Java"
    if [[ -s $tmp/java.rate ]]; then java_sample=$(<"$tmp/java.rate"); fi
fi
row() { printf '%-16s | %-36s | %s\n' "$@"; }
echo
row "Medida" "ANTES (Java Spring Boot)" "DESPUES (Rust Axum)"
row "Arranque" "$java_local" "$cold"
row "Artefacto" "$java_local" "$size bytes"
row "RSS" "$java_local" "$rss"
row "Rendimiento" "$java_sample" "$rust_sample"

if [[ ${KEEP_RUNNING:-0} == 1 ]]; then
    echo "Demo activa en $rust (detener con kill $pid)"
    pid=
fi
exit "$differences"
