#!/usr/bin/env bash
# Continuous verification for MedianGuard (Stellar testnet, simulation only).
# No transactions are sent (--send=no) and no keys are needed: anyone can
# re-run this at any time to check the deployed guard still behaves.
#
# Usage:
#   scripts/verify-live.sh            # one pass
#   INTERVAL=300 scripts/verify-live.sh --watch   # repeat every 5 minutes
#
# Requires the Stellar CLI (https://developers.stellar.org/docs/tools/cli).
set -u
RPC="${RPC:-https://soroban-testnet.stellar.org}"
PASS="Test SDF Network ; September 2015"
LIVE=CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI
DEMO=CBLIAWUINXMKPDG6YYOGQI2E4CH3NA6OUN7YCOSRHFWRMG3I47UJJQ5H
VAULT=CA2TWFX7UUOB454MDNPKLCSTSGZ7ZJDAK3YQCZSR4LNU3RHFBYZOY4ZJ
DEMO_ACCOUNT=GAVPEJVTU2Z5HEKMVKIQHA2FD43WJMFGKJFHJNVE7XX3MCVCZQTTMW2O

invoke() { # contract method [args...]
  stellar contract invoke --id "$1" --rpc-url "$RPC" \
    --network-passphrase "$PASS" --source-account "$DEMO_ACCOUNT" \
    --send=no -- "${@:2}"
}

pass() {
  echo "== $(date -u +%FT%TZ) MedianGuard continuous verification =="
  echo "-- LIVE quote (fresh/stale per feed, RedStone stale = excluded) --"
  invoke "$LIVE" quote
  echo "-- LIVE check(100 bps): expect ok=true, quorum>=2, or a typed block --"
  invoke "$LIVE" check --max_deviation_bps 100
  echo "-- DEMO check(100 bps): expect ok=true on honest baseline --"
  invoke "$DEMO" check --max_deviation_bps 100
  echo "-- SafeVault demo balance (stroops; refill via Deposit if 0) --"
  invoke "$VAULT" balance_of --who "$DEMO_ACCOUNT"
}

if [ "${1:-}" = "--watch" ]; then
  while true; do pass; sleep "${INTERVAL:-300}"; done
else
  pass
fi
