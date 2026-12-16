#!/usr/bin/env bash
# Extend TTL for all MedianGuard testnet contracts (~31 days).
# Run before judging / after any testnet reset check (deploy.sh redeploys).
set -euo pipefail
cd "$(dirname "$0")/.."
STELLAR="${STELLAR:-$PWD/../bin/stellar}"
[ -x "$STELLAR" ] || STELLAR="$(command -v stellar)"
python3 -c '
import json
d = json.load(open("deployments.json"))
ids = [d["median_guard_live_btc"], d["median_guard_demo_xlm"], d["safe_vault"]] + d["mock_oracles"]
print("\n".join(ids))
' | while read -r id; do
  echo "extend $id"
  "$STELLAR" contract extend --id "$id" --source "${ADMIN_IDENTITY:-feasibility}" \
    --network testnet --ledgers-to-extend 535680 || echo "  failed (non-fatal)"
done
echo "done"
