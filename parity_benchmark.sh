#!/usr/bin/env bash
set -euo pipefail

JAVA_URL="${JAVA_URL:-http://127.0.0.1:8080}"
RUST_URL="${RUST_URL:-http://127.0.0.1:8081}"
JAVA_CONTAINER="${JAVA_CONTAINER:-}"
RUST_CONTAINER="${RUST_CONTAINER:-}"
LOAD_DURATION="${LOAD_DURATION:-15s}"
LOAD_CONCURRENCY="${LOAD_CONCURRENCY:-20}"

FAILURES=0
PASSES=0

require_tool() {
    command -v "$1" >/dev/null 2>&1
}

if ! require_tool curl || ! require_tool python3; then
    echo "ERROR: curl and python3 are required for parity comparison." >&2
    exit 1
fi

TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR"' EXIT

normalize_ct() {
    python3 - "$1" <<'PY'
import sys
ct = sys.argv[1].strip().lower()
# Normalize Spring's `text/plain;charset=UTF-8` vs `text/plain; charset=utf-8`
ct = ";".join(part.strip() for part in ct.split(";")) if ct else ""
print(ct)
PY
}

compare_response() {
    local label="$1"
    local method="$2"
    local path="$3"
    local body="${4:-}"
    local content_type="${5:-}"
    local accept="${6:-*/*}"

    local j_hdr="$TMPDIR/j.hdr" j_body="$TMPDIR/j.body"
    local r_hdr="$TMPDIR/r.hdr" r_body="$TMPDIR/r.body"

    local curl_args=(-sS -o "$j_body" -D "$j_hdr" -X "$method" -H "Accept: $accept")
    local curl_args_r=(-sS -o "$r_body" -D "$r_hdr" -X "$method" -H "Accept: $accept")
    if [[ -n "$content_type" ]]; then
        curl_args+=(-H "Content-Type: $content_type")
        curl_args_r+=(-H "Content-Type: $content_type")
    fi
    if [[ -n "$body" ]]; then
        curl_args+=(--data-binary "$body")
        curl_args_r+=(--data-binary "$body")
    fi

    curl "${curl_args[@]}" "${JAVA_URL}${path}" || { echo "FAIL [$label]: Java request failed"; FAILURES=$((FAILURES+1)); return; }
    curl "${curl_args_r[@]}" "${RUST_URL}${path}" || { echo "FAIL [$label]: Rust request failed"; FAILURES=$((FAILURES+1)); return; }

    python3 - "$label" "$j_hdr" "$j_body" "$r_hdr" "$r_body" <<'PY' && PASSES=$((PASSES+1)) || FAILURES=$((FAILURES+1))
import json, sys

label, jh, jb, rh, rb = sys.argv[1:6]

def parse_hdr(path):
    status = 0
    headers = {}
    with open(path, "r", encoding="utf-8", errors="replace") as f:
        lines = [line.rstrip("\r\n") for line in f]
    if lines:
        parts = lines[0].split()
        if len(parts) >= 2 and parts[1].isdigit():
            status = int(parts[1])
    for line in lines[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            headers[k.strip().lower()] = v.strip()
    return status, headers

def norm_ct(v):
    if not v:
        return ""
    return ";".join(p.strip().lower() for p in v.split(";"))

def normalize_json(obj):
    if isinstance(obj, dict):
        out = {}
        for k in sorted(obj.keys()):
            v = obj[k]
            if k == "timestamp" and isinstance(v, str):
                out[k] = "<TIMESTAMP>"
            elif k in ("id", "id_duenio") and isinstance(v, int):
                out[k] = "<ID>"
            else:
                out[k] = normalize_json(v)
        return out
    if isinstance(obj, list):
        items = [normalize_json(x) for x in obj]
        try:
            return sorted(items, key=lambda x: json.dumps(x, sort_keys=True))
        except TypeError:
            return items
    return obj

js, jhdrs = parse_hdr(jh)
rs, rhdrs = parse_hdr(rh)
with open(jb, "rb") as f: jraw = f.read()
with open(rb, "rb") as f: rraw = f.read()

diffs = []
if js != rs:
    diffs.append(f"status java={js} rust={rs}")
if norm_ct(jhdrs.get("content-type", "")) != norm_ct(rhdrs.get("content-type", "")):
    diffs.append(f"content-type java={jhdrs.get('content-type')!r} rust={rhdrs.get('content-type')!r}")
if js == 405 and not rhdrs.get("allow"):
    diffs.append("rust 405 missing Allow header")

# Keep 0-byte empty body distinct from literal JSON `null`.
if (len(jraw) == 0) != (len(rraw) == 0):
    diffs.append(f"empty-body mismatch java_len={len(jraw)} rust_len={len(rraw)}")
elif "json" in jhdrs.get("content-type", "").lower() and len(jraw) > 0:
    try:
        jj = normalize_json(json.loads(jraw))
        rj = normalize_json(json.loads(rraw))
        if jj != rj:
            diffs.append(f"json java={jj!r} rust={rj!r}")
    except json.JSONDecodeError:
        if jraw != rraw:
            diffs.append(f"raw java={jraw!r} rust={rraw!r}")
elif jraw != rraw:
    diffs.append(f"body java={jraw!r} rust={rraw!r}")

if diffs:
    print(f"FAIL [{label}]: " + "; ".join(diffs))
    sys.exit(1)
print(f"PASS [{label}]: status={rs}")
PY
}

echo "=== Phase 1 A/B Contract Parity ($JAVA_URL vs $RUST_URL) ==="
compare_response "get_duenios_empty" GET "/duenio/traer"
compare_response "get_mascotas_empty" GET "/mascotas/traer"
compare_response "create_duenio" POST "/duenio/crear" '{"dni":"11111111","nombre":"Ana","apellido":"Gomez","celular":"555-0100"}' "application/json"
compare_response "create_duenio_accept_json" POST "/duenio/crear" '{"dni":"22222222","nombre":"Luis","apellido":"Perez","celular":"555-0101"}' "application/json" "application/json"
compare_response "get_duenios_after_create" GET "/duenio/traer"
compare_response "edit_duenio_missing_ghost" PUT "/duenio/editar" '{"id_duenio":999999,"nombre":"Ghost"}' "application/json"
compare_response "create_mascota_transient_owner" POST "/mascotas/crear" '{"nombre":"X","duenio":{"nombre":"NoId"}}' "application/json"
compare_response "create_mascota_missing_owner" POST "/mascotas/crear" '{"nombre":"X","duenio":{"id_duenio":999999}}' "application/json"
compare_response "delete_duenio_missing" DELETE "/duenio/borrar/999999"
compare_response "delete_mascota_missing" DELETE "/mascotas/borrar/999999"
compare_response "edit_mascota_legacy_msg" PUT "/mascotas/editar" '{"id":888888,"nombre":"Firu","especie":"Perro","raza":"Caniche"}' "application/json"
compare_response "get_caniches" GET "/mascotas/traer-caniches"
compare_response "get_masco_duenios_npe" GET "/mascotas/traer-duenios"
compare_response "unknown_route_404" GET "/ruta-inexistente"
compare_response "trailing_slash_404" GET "/duenio/traer/"
compare_response "wrong_method_405" GET "/duenio/crear"
compare_response "malformed_json_400" POST "/duenio/crear" '{bad' "application/json"
compare_response "type_mismatch_json_400" POST "/duenio/crear" '{"id_duenio":"abc"}' "application/json"
compare_response "wrong_content_type_415" POST "/duenio/crear" '{}' "text/plain"
compare_response "non_numeric_path_400" DELETE "/duenio/borrar/abc"

echo "Parity summary: PASS=$PASSES FAIL=$FAILURES"

echo ""
echo "=== Optional Runtime Benchmarks ==="
if require_tool docker && [[ -n "$JAVA_CONTAINER" && -n "$RUST_CONTAINER" ]]; then
    echo "--- RAM / CPU (docker stats --no-stream) ---"
    docker stats --no-stream "$JAVA_CONTAINER" "$RUST_CONTAINER"
    echo "--- Image sizes ---"
    docker image ls --format '{{.Repository}}:{{.Tag}}\t{{.Size}}' | grep -E 'clin|vet|rust|java' || true
    echo "--- Cold start (median of 5 restarts, 10ms poll) ---"
    for svc in "$JAVA_CONTAINER:$JAVA_URL" "$RUST_CONTAINER:$RUST_URL"; do
        name="${svc%%:*}"
        url="${svc#*:}/duenio/traer"
        times=()
        for _ in 1 2 3 4 5; do
            docker restart "$name" >/dev/null
            start_ns="$(date +%s%N)"
            until curl -sf "$url" >/dev/null 2>&1; do
                sleep 0.01
            done
            end_ns="$(date +%s%N)"
            times+=( "$(( (end_ns - start_ns) / 1000000 ))" )
        done
        median="$(printf '%s\n' "${times[@]}" | sort -n | sed -n '3p')"
        echo "  $name: ${median} ms (samples: ${times[*]})"
    done
else
    echo "SKIP: docker or JAVA_CONTAINER/RUST_CONTAINER not set (image size, RAM, cold start)."
fi

if require_tool oha; then
    echo "--- Latency p50/p99 (oha -z $LOAD_DURATION -c $LOAD_CONCURRENCY) ---"
    echo "[Java]"
    oha -z "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" "${JAVA_URL}/duenio/traer" || true
    echo "[Rust]"
    oha -z "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" "${RUST_URL}/duenio/traer" || true
elif require_tool wrk; then
    echo "--- Latency (wrk -d $LOAD_DURATION -c $LOAD_CONCURRENCY) ---"
    wrk -d "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" --latency "${JAVA_URL}/duenio/traer" || true
    wrk -d "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" --latency "${RUST_URL}/duenio/traer" || true
elif require_tool hey; then
    echo "--- Latency (hey -z $LOAD_DURATION -c $LOAD_CONCURRENCY) ---"
    hey -z "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" "${JAVA_URL}/duenio/traer" || true
    hey -z "$LOAD_DURATION" -c "$LOAD_CONCURRENCY" "${RUST_URL}/duenio/traer" || true
else
    echo "SKIP: no load generator found (install oha, wrk, or hey for p50/p99)."
fi

[[ "$FAILURES" -eq 0 ]]
