#!/usr/bin/env bash
# MedianGuard testnet deployment — one command, safe to re-run.
#
# Deploys: 3x MockOracle (fault injection), MedianGuard LIVE (real Reflector
# + RedStone BTC/USD feeds), MedianGuard DEMO (mock XLM/USD feeds),
# SafeVault (native XLM, guarded by the demo MedianGuard).
# Writes deployments.json and frontend/config.js, extends contract TTLs.
#
# Testnet only. The demo account is a throwaway testnet keypair whose
# secret is embedded in the demo UI so judges can trigger fault injection
# in one click; it holds worthless testnet XLM only. Never reuse it.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT="$PWD"
STELLAR="${STELLAR:-$ROOT/../bin/stellar}"
[ -x "$STELLAR" ] || STELLAR="$(command -v stellar)"
NETWORK=testnet
ADMIN_IDENTITY="${ADMIN_IDENTITY:-feasibility}"
DEMO_IDENTITY="${DEMO_IDENTITY:-medianguard-demo}"

# Real testnet oracle feeds (verified live 2026-12-16).
REFLECTOR_CEX=CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63
REFLECTOR_DEX=CAVLP5DH2GJPZMVO7IJY4CVOD5MWEFTJFVPD2YY2FQXOQHRGHK4D6HLP
DEX_BTC_SAC=CBIJBDNZNF4X35BJ4FFZWCDBSCKOP5NB4PLG4SNENRMLAPYG4P5FM6VN
REDSTONE_ADAPTER=CBIHT4HVRIT5OMVLSXZ44J2ZAXYBDDGOSCN3LTN2DOC6SWHDS5IP6BK3

echo "==> Building contracts"
source "$HOME/.cargo/env" 2>/dev/null || true
for pkg in median-guard mock-oracle safe-vault; do
  (cd "contracts/$pkg" && "$STELLAR" contract build --package "$pkg" >/dev/null)
done
WASM_DIR="$ROOT/target/wasm32v1-none/release"
ls -la "$WASM_DIR"/*.wasm | awk '{print $5, $9}'

echo "==> Identities"
if ! "$STELLAR" keys ls 2>/dev/null | grep -qx "$DEMO_IDENTITY"; then
  "$STELLAR" keys generate "$DEMO_IDENTITY" >/dev/null 2>&1 || true
fi
ADMIN_ADDR="$("$STELLAR" keys address "$ADMIN_IDENTITY")"
DEMO_ADDR="$("$STELLAR" keys address "$DEMO_IDENTITY")"
for addr in "$ADMIN_ADDR" "$DEMO_ADDR"; do
  curl -s "https://friendbot.stellar.org?addr=$addr" >/dev/null || true
done
echo "admin=$ADMIN_ADDR demo=$DEMO_ADDR"

deploy() { # wasm, source, constructor args...
  local wasm="$1" source="$2"; shift 2
  "$STELLAR" contract deploy --wasm "$wasm" --source "$source" --network "$NETWORK" -- "$@" 2>/dev/null | tail -1
}

echo "==> Deploying mock oracles (XLM/USD, 14 decimals, admin = demo account)"
MOCKS=()
for i in 1 2 3; do
  id="$(deploy "$WASM_DIR/mock_oracle.wasm" "$ADMIN_IDENTITY" \
    --admin "$DEMO_ADDR" --asset XLM --decimals 14)"
  echo "mock$i=$id"
  MOCKS+=("$id")
done

# Seed mock prices from the live Reflector XLM/USD reading so the demo
# starts at the real market price.
XLM_RAW="$("$STELLAR" contract invoke --id "$REFLECTOR_CEX" --source "$ADMIN_IDENTITY" \
  --network "$NETWORK" --send=no -- lastprice --asset '{"Other":"XLM"}' 2>/dev/null \
  | python3 -c 'import json,sys; print(json.load(sys.stdin)["price"])')"
NOW="$(date +%s)"
echo "seeding mocks at XLM raw price $XLM_RAW (14dp), ts $NOW"
for id in "${MOCKS[@]}"; do
  "$STELLAR" contract invoke --id "$id" --source "$DEMO_IDENTITY" --network "$NETWORK" \
    -- set_price --price "$XLM_RAW" --timestamp "$NOW" >/dev/null 2>&1
done

echo "==> Deploying MedianGuard LIVE (BTC/USD: Reflector CEX/DEX + Reflector DEX + RedStone)"
LIVE_FEEDS="[{\"Sep40\":{\"oracle\":\"$REFLECTOR_CEX\",\"asset\":{\"Other\":\"BTC\"}}},{\"Sep40\":{\"oracle\":\"$REFLECTOR_DEX\",\"asset\":{\"Stellar\":\"$DEX_BTC_SAC\"}}},{\"RedStone\":{\"adapter\":\"$REDSTONE_ADAPTER\",\"feed_id\":\"BTC\"}}]"
# Testnet feeds update sparsely (Reflector 300s cadence, RedStone pull-based
# and sometimes ~1h old), so max_age is 2h — the UI shows each feed's age.
GUARD_LIVE="$(deploy "$WASM_DIR/median_guard.wasm" "$ADMIN_IDENTITY" \
  --admin "$ADMIN_ADDR" --asset BTC --feeds "$LIVE_FEEDS" \
  --max_age_secs 7200 --min_feeds 2 --min_quorum 2)"
echo "guard_live=$GUARD_LIVE"

echo "==> Deploying MedianGuard DEMO (XLM/USD: 3 mock oracles)"
DEMO_FEEDS="[{\"Sep40\":{\"oracle\":\"${MOCKS[0]}\",\"asset\":{\"Other\":\"XLM\"}}},{\"Sep40\":{\"oracle\":\"${MOCKS[1]}\",\"asset\":{\"Other\":\"XLM\"}}},{\"Sep40\":{\"oracle\":\"${MOCKS[2]}\",\"asset\":{\"Other\":\"XLM\"}}}]"
GUARD_DEMO="$(deploy "$WASM_DIR/median_guard.wasm" "$ADMIN_IDENTITY" \
  --admin "$ADMIN_ADDR" --asset XLM --feeds "$DEMO_FEEDS" \
  --max_age_secs 3600 --min_feeds 2 --min_quorum 2)"
echo "guard_demo=$GUARD_DEMO"

echo "==> Deploying SafeVault (native XLM, guarded by demo MedianGuard, 100 bps)"
NATIVE_SAC="$("$STELLAR" contract id asset --asset native --network "$NETWORK")"
VAULT="$(deploy "$WASM_DIR/safe_vault.wasm" "$ADMIN_IDENTITY" \
  --admin "$ADMIN_ADDR" --guard "$GUARD_DEMO" --token "$NATIVE_SAC" --threshold_bps 100)"
echo "vault=$VAULT native_sac=$NATIVE_SAC"

echo "==> Extending TTLs (~31 days)"
for id in "${MOCKS[@]}" "$GUARD_LIVE" "$GUARD_DEMO" "$VAULT"; do
  "$STELLAR" contract extend --id "$id" --source "$ADMIN_IDENTITY" --network "$NETWORK" \
    --ledgers-to-extend 535680 >/dev/null 2>&1 || echo "TTL extend failed for $id (non-fatal)"
done

echo "==> Writing deployments.json + frontend/config.js"
DEMO_SECRET="$("$STELLAR" keys show "$DEMO_IDENTITY")"
python3 - "$GUARD_LIVE" "$GUARD_DEMO" "$VAULT" "${MOCKS[0]}" "${MOCKS[1]}" "${MOCKS[2]}" \
  "$ADMIN_ADDR" "$DEMO_ADDR" "$DEMO_SECRET" "$NATIVE_SAC" <<'PYEOF'
import json, sys, datetime
guard_live, guard_demo, vault, m1, m2, m3, admin, demo, demo_secret, native = sys.argv[1:11]
dep = {
    "network": "testnet",
    "deployed_at": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "admin": admin,
    "demo_account": demo,
    "median_guard_live_btc": guard_live,
    "median_guard_demo_xlm": guard_demo,
    "safe_vault": vault,
    "mock_oracles": [m1, m2, m3],
    "native_xlm_sac": native,
}
open("deployments.json", "w").write(json.dumps(dep, indent=2) + "\n")
config = f"""// Generated by scripts/deploy.sh — testnet only.
// demoSecret is a throwaway TESTNET keypair (worthless testnet XLM) embedded
// so judges can trigger fault injection in one click. Never reuse it.
window.MEDIANGUARD_CONFIG = {{
  rpcUrl: "https://soroban-testnet.stellar.org",
  networkPassphrase: "Test SDF Network ; September 2015",
  guardLive: "{guard_live}",
  guardDemo: "{guard_demo}",
  safeVault: "{vault}",
  mockOracles: ["{m1}", "{m2}", "{m3}"],
  demoAccount: "{demo}",
  demoSecret: "{demo_secret}",
}};
"""
open("frontend/config.js", "w").write(config)
print(json.dumps(dep, indent=2))
PYEOF
echo "==> Done"
