# MedianGuard — multi-oracle median price guard for Soroban

<img src="docs/logo.svg" width="160" alt="MedianGuard logo">

[![CI](https://github.com/nauquu/median-guard/actions/workflows/ci.yml/badge.svg)](https://github.com/nauquu/median-guard/actions/workflows/ci.yml)

**The damage scenario.** A lending pool prices collateral from a single oracle feed.
That feed flash-spikes +50% for one update — a bug, a manipulated source, a stale
publisher. In the same ledger, an attacker borrows against inflated collateral and
drains the pool; or honest users get liquidated at a price that never existed.
The pool did nothing wrong except trust one feed's word.

MedianGuard removes that single point of failure. It reads multiple
oracle feeds (multi-feed — see Honest limitations), normalizes them to one scale, drops stale readings, trims outliers
by quorum, and only vouches for a price when enough feeds mutually agree.
Consumers call `guard()` and abort when it refuses — demonstrated end-to-end by
**SafeVault**, a collateral vault whose withdrawals fail on-chain when feeds
diverge or freeze.

**▶ Live demo: https://nauquu.github.io/median-guard/frontend/** — watch the
live BTC/USD feeds, or open the
[fault-injection mode](https://nauquu.github.io/median-guard/frontend/#demo)
and break the oracles yourself (real testnet transactions, no wallet needed).

**Judge it in 60 seconds:** ① Open the [live demo](https://nauquu.github.io/median-guard/frontend/) —
three real BTC/USD feeds, guarded median, PASS/BLOCKED at your deviation
budget. ② Switch to
[fault injection](https://nauquu.github.io/median-guard/frontend/#demo):
**Inject spike** (+50% on one feed) → quorum trims it, **Withdraw** still
works. ③ **Inject divergence** or **staleness** → **Withdraw** fails
on-chain with a verifiable hash, no funds move. ④ **Reset feeds** to restore.
No wallet needed; every action is a real Stellar testnet transaction.

**Screenshots & video:** fault-injection/live gallery on the [BUIDL page](https://dorahacks.io/build/54870); 71s real-motion demo video: https://github.com/nauquu/median-guard/releases/download/demo-2026-12-26/medianguard-demo.mp4

![MedianGuard architecture: feeds, quorum guard, SafeVault, SEP-40 tier](docs/architecture.svg)

## Live on Stellar testnet

| Contract | ID |
|---|---|
| MedianGuardRouter (SEP-40, BTC+ETH) | [`CBMRP7QTUA327B3VXXILS2JWSLJLDDHCWI2BRJV5EMDHBH2DTHIZ3D6I`](https://stellar.expert/explorer/testnet/contract/CBMRP7QTUA327B3VXXILS2JWSLJLDDHCWI2BRJV5EMDHBH2DTHIZ3D6I) |
| MedianGuard LIVE (BTC/USD) | [`CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI`](https://stellar.expert/explorer/testnet/contract/CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI) |
| MedianGuard LIVE (ETH/USD) | [`CBPBGONNA5ARJF5REJU3UW2VTSCJACJPLU5WJSKDVBPKFPYC6ISU64QH`](https://stellar.expert/explorer/testnet/contract/CBPBGONNA5ARJF5REJU3UW2VTSCJACJPLU5WJSKDVBPKFPYC6ISU64QH) |
| MedianGuard DEMO (XLM/USD, mock feeds) | [`CBLIAWUINXMKPDG6YYOGQI2E4CH3NA6OUN7YCOSRHFWRMG3I47UJJQ5H`](https://stellar.expert/explorer/testnet/contract/CBLIAWUINXMKPDG6YYOGQI2E4CH3NA6OUN7YCOSRHFWRMG3I47UJJQ5H) |
| SafeVault (native XLM) | [`CA2TWFX7UUOB454MDNPKLCSTSGZ7ZJDAK3YQCZSR4LNU3RHFBYZOY4ZJ`](https://stellar.expert/explorer/testnet/contract/CA2TWFX7UUOB454MDNPKLCSTSGZ7ZJDAK3YQCZSR4LNU3RHFBYZOY4ZJ) |
| Mock oracle A | [`CDZMQTVAGCMJHUONQJ3LM3KPHRDD7RJYQLNHT4MPMZSMANFC7J32JT2F`](https://stellar.expert/explorer/testnet/contract/CDZMQTVAGCMJHUONQJ3LM3KPHRDD7RJYQLNHT4MPMZSMANFC7J32JT2F) |
| Mock oracle B | [`CB3MJ2A3MDWYZ4YRAPCBLR5MWUOJJP4RZUBNBC67ZACMYPYBFWQEULGO`](https://stellar.expert/explorer/testnet/contract/CB3MJ2A3MDWYZ4YRAPCBLR5MWUOJJP4RZUBNBC67ZACMYPYBFWQEULGO) |
| Mock oracle C | [`CBOEPATBVSARPOAUPJSIL772PBFR3J3DAKLXTUGHFUSMDFHL4XZ66OT2`](https://stellar.expert/explorer/testnet/contract/CBOEPATBVSARPOAUPJSIL772PBFR3J3DAKLXTUGHFUSMDFHL4XZ66OT2) |
| Reflector CEX/DEX feed (upstream) | [`CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63`](https://stellar.expert/explorer/testnet/contract/CCYOZJCOPG34LLQQ7N24YXBM7LL62R7ONMZ3G6WZAAYPB5OYKOMJRN63) |
| Reflector DEX feed (upstream) | [`CAVLP5DH2GJPZMVO7IJY4CVOD5MWEFTJFVPD2YY2FQXOQHRGHK4D6HLP`](https://stellar.expert/explorer/testnet/contract/CAVLP5DH2GJPZMVO7IJY4CVOD5MWEFTJFVPD2YY2FQXOQHRGHK4D6HLP) |
| Chainlink Data Feeds proxy (upstream) | [`CBUF6IADAWPWIDWRTHJNINKXHG2UTIQ6TU2F2HRAXWAI7OT3KJPKK6O4`](https://stellar.expert/explorer/testnet/contract/CBUF6IADAWPWIDWRTHJNINKXHG2UTIQ6TU2F2HRAXWAI7OT3KJPKK6O4) |
| RedStone adapter (upstream) | [`CBIHT4HVRIT5OMVLSXZ44J2ZAXYBDDGOSCN3LTN2DOC6SWHDS5IP6BK3`](https://stellar.expert/explorer/testnet/contract/CBIHT4HVRIT5OMVLSXZ44J2ZAXYBDDGOSCN3LTN2DOC6SWHDS5IP6BK3) |

Sample transactions (2026-12-16):

- ✅ **Guard pass** — `check(100 bps)` on the live BTC guard, quorum 3/3, max deviation 53 bps:
  [`9b34386e…fff7ad6`](https://stellar.expert/explorer/testnet/tx/9b34386e7f9753e702eb56eb67b1a85c7b480c6a2f45c5a178e7bb509fff7ad6)
- ⛔ **Divergence block** — SafeVault withdrawal after injecting +50%/−50% mock feeds, failed on-chain, no funds moved:
  [`d5fe7082…f06334`](https://stellar.expert/explorer/testnet/tx/d5fe7082f6fb4d5f5f980567409e59fe70693fe190b0bbcf79ea9d9625f06334)
- ⛔ **Stale block** — SafeVault withdrawal after freezing 2 of 3 feeds for 2h (max age 1h), failed on-chain:
  [`dd884740…67c34`](https://stellar.expert/explorer/testnet/tx/dd884740c426940dae6970bb133346cff478fb9256695feb945ad9cd7e767c34)
- ✅ **Vault withdrawal at guarded price** ($0.117434):
  [`52388c1a…e86f3c`](https://stellar.expert/explorer/testnet/tx/52388c1ad1eb566eb45fec08edc4e1028226d6fc3dbd4786dd570ccc65e86f3c)

Re-verified 2026-12-27 00:25 Asia/Saigon (2026-12-26 17:25 UTC) via
testnet RPC simulation — proof: `docs/proof-snapshot-2026-12-27.json`.
Router `assets()` → BTC, ETH; BTC `check(100 bps)` ok, median
$49,379.28 (testnet oracle values, not mainnet BTC), 3 fresh feeds across
2 operators (Reflector x2 290s old + Chainlink heartbeat-fresh 12,576s),
quorum 3, max deviation 61 bps, RedStone 23,450s old, stale and excluded;
ETH `check(100 bps)` ok, median $1,575.35, Reflector + Chainlink quorum 2,
max deviation 10 bps, RedStone stale/excluded; demo guard passes 3/3
(max deviation 0 bps), SafeVault holds 30 XLM, 48/48 tests pass.

At deploy time the live guard read BTC/USD (live testnet oracle feed values)
from three feeds across two operators
(two Reflector feeds share one operator; RedStone is the second) —
Reflector CEX/DEX $44,723.70, Reflector DEX $44,965.15 (+53 bps), RedStone
$44,699.80 (−5 bps) — median **$44,723.70**, guard passing at a 100 bps budget.

## How it works

```
 Reflector CEX/DEX ─┐  SEP-40, 14dp
 Reflector DEX ─────┤  SEP-40, 14dp        ┌─────────────┐   guard(bps)    ┌───────────┐
 RedStone adapter ──┘  pull, 8dp     ───▶  │ MedianGuard │ ──────────────▶ │ SafeVault │
   (any SEP-40 / RedStone feed)            │ normalize   │  median or      │ withdraw  │
                                           │ drop stale  │  typed error    │ only if   │
                                           │ quorum trim │                 │ guard ok  │
                                           └─────────────┘                 └───────────┘
                                                  ▲
                       SEP-40 drop-in: lastprice() = fresh-feed median
                       (staleness + min_feeds gates only — see tiers below)
```

1. **Normalize** every feed to 14 decimals in `i128` (feeds in the wild return
   7/8/14 decimals — all handled before any median or bps math).
2. **Drop stale** readings older than `max_age_secs`; unreadable/broken oracles
   are skipped, never fatal.
3. **Quorum outlier trimming:** fresh feeds are clustered by mutual agreement
   within the caller's deviation budget. If the largest cluster has at least
   `min_quorum` feeds, `guard()` returns the cluster median and emits
   `OutlierFiltered` per excluded feed — one broken oracle neither poisons the
   price nor DoSes consumers. Only when agreeing feeds drop below quorum does
   it fail with `Divergence`.
4. **Typed errors:** `Divergence` / `Stale` / `NotEnoughFeeds`, so consumers
   and UIs can react precisely. `check()` is the non-failing variant that
   returns a full report and records `GuardRejected` events on-chain.
5. **Deployed quorum parameters (no ambiguity):** both live and demo instances
   run `min_feeds = 2, min_quorum = 2`. With 2 fresh feeds both must agree
   within budget; with only 1 fresh feed the guard **blocks**
   (`Stale`/`NotEnoughFeeds`) — it never "keeps serving" on a single feed.
   RedStone going stale therefore degrades 3→2 feeds, never 2→1 silently.
6. **Even-count median:** with an even number of fresh feeds (e.g. exactly 2
   when RedStone is stale) the median is the **average of the two middle
   values** — never the upper feed. In 2-feed mode no outlier can be trimmed,
   so `guard()` passes only if both feeds agree within the caller's deviation
   budget; otherwise it blocks. The demo UI labels this mode explicitly.
7. **Two integration tiers — read this before integrating:**

   | Tier | Call | Protection |
   |---|---|---|
   | SEP-40 drop-in | `lastprice(asset)` | Median over fresh feeds, gated **only** by `max_age_secs` staleness and `min_feeds`. **No deviation budget, no quorum trimming** — a fresh-but-wrong feed still moves the median. Zero code change for existing SEP-40 consumers. |
   | Full guard | `guard(max_deviation_bps)` | Quorum-cluster median, outlier trimming with `OutlierFiltered` events, typed `Divergence`/`Stale`/`NotEnoughFeeds` errors. This is what SafeVault calls before withdrawals. |

   The drop-in tier is a compatibility shim, not the security product; value-moving
   consumers should call `guard()`.

### Contract API (MedianGuard)

| Function | Returns |
|---|---|
| `quote()` | Per-feed price/age/deviation + median over fresh feeds (never fails) |
| `median_price()` | Median, or `Stale` / `NotEnoughFeeds` |
| `guard(max_deviation_bps)` | Quorum-cluster median, or typed error |
| `check(max_deviation_bps)` | `GuardReport { ok, median, max_deviation_bps, fresh_count, quorum_count, filtered_count, reason }` |
| `lastprice(asset)` / `decimals()` / `resolution()` / `base()` / `assets()` | SEP-40 interface. `lastprice()` returns the median over fresh feeds, or `None` when fresh feeds < `min_feeds`. It applies **no bps deviation threshold** — staleness (`max_age_secs`) and `min_feeds` from `set_params` are its only gates; consumers that need deviation enforcement call `guard(bps)` |
| `set_feeds` / `set_params(max_age_secs, min_feeds, min_quorum)` / `transfer_admin` | Admin only, emit `ConfigUpdated` |

SafeVault: `deposit(from, amount)`, `withdraw(to, amount)` (guard-gated),
`balance_of(who)`, `collateral_value_usd(who)`.

Integrating is a one-line change. SEP-40 consumers keep their code and just
point the oracle address at MedianGuard; or call `guard()` directly for a
deviation budget (this is exactly what SafeVault does before withdrawals):

```rust
#[contractclient(name = "MedianGuardClient")]
pub trait MedianGuardInterface {
    fn guard(env: Env, max_deviation_bps: u32) -> Result<i128, soroban_sdk::Error>;
}
// In the consumer, before moving funds (price is 14-decimal USD):
let price = MedianGuardClient::new(&env, &guard_addr)
    .try_guard(&100u32)               // 100 bps budget, quorum-trimmed
    .map_err(|_| Error::PriceUntrusted)?;
```

## Demo UI

`frontend/index.html` — a single static page (Stellar SDK via CDN, RPC
simulation for reads, no wallet needed to watch):

- **Live Testnet mode:** real Reflector + RedStone BTC/USD feeds, per-feed
  price/age/deviation, guarded median, adjustable deviation budget. Testnet
  feeds update sparsely, so this instance allows 2h-old readings and shows
  each feed's age instead of pretending to be real-time. A stale RedStone card
  is annotated in the UI (pull-oracle payload excluded by design), and 2-feed
  mode is labeled with its average-of-two median rule.
- **Fault-Injection mode:** three mock XLM/USD oracles + SafeVault. One-click
  real testnet transactions: deposit, withdraw, inject a +50% spike (trimmed
  by quorum, withdrawal still works), inject divergence or staleness
  (withdrawal fails on-chain with a verifiable hash), reset. If a previous
  visitor left the feeds spiked/diverged/stale, a **"Demo state modified"**
  banner with a one-click reset appears. Every transaction in the log links
  to its stellar.expert testnet page.

Serve it with any static server, e.g. `python3 -m http.server -d frontend`.
The demo signs with an embedded throwaway **testnet** keypair (worthless
testnet XLM) so judges can trigger fault injection without a wallet. Never
reuse that key anywhere else. Before every fault-injection action the page
checks the demo wallet's XLM balance and auto-tops-up via friendbot when it
drops below 100 XLM, so the demo cannot die from an empty gas tank.

## Build, test, deploy

```bash
cargo test                 # 48 unit tests (30 MedianGuard + 9 SafeVault + 6 Router + 3 LendingPool)
./scripts/deploy.sh        # build + deploy everything to testnet, write
                           # deployments.json + frontend/config.js, extend TTLs
./scripts/extend-ttl.sh    # re-extend contract TTLs (~31 days)
```

Requires Rust (stable) + `wasm32v1-none` target (`rustup target add
wasm32v1-none`) and Stellar CLI ≥ 30 for deploy/TTL scripts; `cargo test`
alone needs only Rust. Clean-copy verified 2026-12-26: fresh copy without
`target/`, `cargo test` → 48/48 pass. TTLs for all 6 deployed contracts
re-extended 2026-12-26 (`./scripts/extend-ttl.sh`, ~31 days). `deploy.sh` is
the one-command redeploy for testnet resets/archival; it seeds mock prices
from the live Reflector XLM/USD reading.

## Verification & Ops Notes

A sanitized, machine-readable proof snapshot is committed at
[`docs/proof-snapshot-2026-12-27.json`](docs/proof-snapshot-2026-12-27.json).
It records the 2026-12-26 17:25 UTC RPC-simulation outputs (router BTC+ETH,
per-feed ages), contract IDs,
RedStone age, quorum counts, and SafeVault balance. It contains public IDs
and simulation outputs only — no secret keys or admin credentials.

### DEMO vs LIVE guardrails

| Instance | Feeds | `max_age_secs` | `min_feeds` / `min_quorum` | What judges may change |
|---|---|---:|---:|---|
| MedianGuard LIVE (BTC/USD) | Reflector CEX/DEX, Reflector DEX, Chainlink, RedStone adapter | 7,200 (Chainlink heartbeat-aware 86,400) | 3 / 2 | Nothing in the UI; read-only live testnet feeds. RedStone may be stale and excluded; 3 fresh feeds across 2 operators (Reflector x2 + Chainlink) must agree or block. |
| MedianGuard LIVE (ETH/USD, via Router) | Reflector CEX/DEX, Chainlink, RedStone adapter | 7,200 (Chainlink 86,400) | 2 / 2 | Read-only; RedStone stale/excluded, Reflector + Chainlink quorum 2. |
| MedianGuard DEMO (XLM/USD) | Three mock oracles | 3,600 | 2 / 2 | Mock prices/timestamps via fault-injection buttons, using the embedded throwaway testnet demo key. SafeVault withdrawals call the demo guard at 100 bps. |

Do not transfer conclusions between the two without noting the feed source:
LIVE proves integration with real testnet oracle contracts; DEMO proves the
consumer failure path under controlled faults. Both fail closed below two
agreeing fresh feeds.

### SafeVault runway and refill

The proof snapshot shows **70 XLM** in SafeVault for the demo account. At the
UI default withdrawal amount of 10 XLM, that is **seven withdrawals** before
the demo vault balance reaches zero, assuming no deposits and no other
visitors. This is vault principal, not gas. Refill it with **Deposit to
SafeVault** in fault-injection mode. Demo-wallet gas is separate: the page
checks it before fault-injection actions and requests a friendbot top-up
when it falls below 100 XLM. If withdrawals start failing because the vault
is empty rather than because the guard blocks, deposit first and then repeat
the fault injection; the transaction log distinguishes the decoded guard
error from an ordinary balance failure.

### Reproduce the quorum proof in 3 commands

These are simulation-only (`--send=no`); they submit no transaction and need
no secret key. The public demo account is used only as the simulation source.

```bash
stellar contract invoke --network testnet --source-account GAVPEJVTU2Z5HEKMVKIQHA2FD43WJMFGKJFHJNVE7XX3MCVCZQTTMW2O --send=no --id CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI -- quote
stellar contract invoke --network testnet --source-account GAVPEJVTU2Z5HEKMVKIQHA2FD43WJMFGKJFHJNVE7XX3MCVCZQTTMW2O --send=no --id CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI -- check --max_deviation_bps 100
stellar contract invoke --network testnet --source-account GAVPEJVTU2Z5HEKMVKIQHA2FD43WJMFGKJFHJNVE7XX3MCVCZQTTMW2O --send=no --id CBLIAWUINXMKPDG6YYOGQI2E4CH3NA6OUN7YCOSRHFWRMG3I47UJJQ5H -- check --max_deviation_bps 100
```

Expected shape, with prices/ages varying by ledger: command 1 shows each LIVE
feed's `age_secs` and `fresh` flag (including RedStone); command 2 returns
`ok`, `fresh_count`, `quorum_count`, `filtered_count`, and
`max_deviation_bps` for LIVE at a 100 bps budget; command 3 returns the same
quorum fields for DEMO. In the committed 2026-12-27 snapshot, LIVE was
`ok=true`, fresh 3, quorum 3, filtered 0, max deviation 61 bps, with
RedStone stale at 23,450s; DEMO was `ok=true`, fresh 3, quorum 3,
filtered 0, max deviation 0 bps.

### Continuous verification (not just a snapshot)

Verification is repeatable at any time, not a one-off screenshot:
[`scripts/verify-live.sh`](scripts/verify-live.sh) runs the LIVE quote,
LIVE `check(100)`, DEMO `check(100)`, and SafeVault balance as RPC
simulations (`--send=no`, no keys, no fees). One pass:

```bash
scripts/verify-live.sh
```

or continuously (default every 300s, `INTERVAL` to change):

```bash
INTERVAL=300 scripts/verify-live.sh --watch
```

Verified run 2026-12-26 17:24:49 UTC: LIVE `ok=true`, fresh 3, quorum 3,
max deviation 61 bps, RedStone age 23,450s stale/excluded; DEMO `ok=true`,
fresh 3, quorum 3; SafeVault balance 300,000,000 stroops (30 XLM). The demo
page itself also re-reads both guards every 15s via RPC simulation.

Sanitized verification output from that snapshot (2026-12-26 17:25 UTC,
RPC simulation, `--send=no`; full machine-readable record in
[`docs/proof-snapshot-2026-12-27.json`](docs/proof-snapshot-2026-12-27.json)):

| Feed / result | Price (testnet USD) | Age | Deviation vs median | Fresh? |
|---|---:|---:|---:|---|
| Reflector CEX/DEX | $49,379.27504585402363 | 290s | 0 bps | ✅ yes |
| Reflector DEX | $49,073.26331722017540 | 290s | −61 bps | ✅ yes |
| Chainlink | $49,463.85906034669000 | 12,576s (≤ 86,400s heartbeat bound) | +17 bps | ✅ yes |
| RedStone adapter | $49,329.05758897000000 | 23,450s (> 7,200s max age) | 0 bps (excluded) | ⛔ stale — rejected |
| **Guard `check(100 bps)`** | **median $49,379.27504585402363** | — | **max deviation 61 bps** | **PASS — `ok=true`, fresh 3, quorum 3, filtered 0** |
| **Router ETH `check(100 bps)`** | **median $1,575.35120568748294** | — | **max deviation 10 bps** | **PASS — `ok=true`, fresh 2, quorum 2, filtered 0** |

This is the stale-rejection proof in one table: RedStone was excluded for
age, not price, and the BTC guard still passed on 3 fresh feeds across
2 operators (Reflector x2 + Chainlink, `min_feeds=3`, `min_quorum=2`).
No secret keys or admin credentials are included in the snapshot.

## Edge cases covered by tests

| Case | Behavior |
|---|---|
| Median, odd / even feed count | Middle value / average of middle two |
| Decimals mismatch 6/7/8/14 dp across feeds | Normalized to 14 dp, exact median |
| One feed flash-spikes +10% | Trimmed by quorum, guard passes, `OutlierFiltered` emitted |
| Feeds pairwise divergent | `Divergence` (agreeing cluster < `min_quorum`) |
| `min_quorum` = all feeds, one outlier | `Divergence` (strict mode) |
| Stale feed with wild price | Excluded from median |
| Quorum lost to staleness | `Stale` error |
| Feed returns no data / contract missing | Skipped; `NotEnoughFeeds` if quorum unmet |
| SEP-40 `lastprice` wrong asset / all stale | `None` |
| Vault withdrawal under divergence / staleness | Fails `PriceUntrusted`, funds unmoved |
| Non-admin reconfiguration | Auth failure |
| Median properties (512 seeded random sets) | Permutation-invariant, bounded by extremes, monotone in each feed; translation/scaling exact |
| Guard iff agreeing quorum (256 seeded random scenarios) | `check()` ok/reason/quorum/filtered/median/max-deviation match an independent recomputation of the clustering rule |
| Deviation exactly at budget / 1 bp under / 1 dollar over | Passes at exactly 100 bps, `Divergence` at 99 bps budget or +101 bps spread (quorum = all feeds) |
| Age exactly `max_age_secs` / +1s; future +60s / +61s; `max_age_secs = 0` | Boundary readings fresh, one second past excluded |
| `min_quorum` > configured feeds | Guard fails closed (`Divergence`) at any budget; median / SEP-40 tier unaffected |
| Overflow-adjacent prices (`i128::MAX`, 7dp upscale overflow) | Normalization saturates, even-count median does not overflow, no panic |
| Extreme decimals (18dp truncation, 100dp → 0) / tiny raw prices (1/2/3) | Downscale exact or excluded as no-data; bps math exact at 5,000 bps boundary |
| Two exactly tied agreeing clusters | Deterministic: lower feed index wins; quote median order-invariant |
| Invalid params (zero `min_feeds`/`min_quorum`, 17 feeds) | `InvalidConfig`, config untouched; exactly 16 feeds accepted |
| Vault zero/negative amounts, exact-full-balance withdrawal | `InvalidAmount` / succeeds, then empty |
| Deposit while price untrusted | Deposit allowed, withdrawal blocked; `collateral_value_usd` still reports the median-tier value (not guard-vouched) |

Randomized tests use a fixed-seed xorshift generator in the test file, so
every run exercises identical inputs — deterministic in CI, no extra
dependencies.

## Cost profile (measured, testnet)

Units: **1 XLM = 10,000,000 stroops**; every fee below is given in both
XLM and stroops, and each stroop total is the sum of its parts
(non-refundable resource fee + refundable fee + 100-stroop inclusion fee).

Real numbers only — fees read from stellar.expert on 2026-12-26 for the
sample transactions linked above (both submitted 2026-12-16), sizes from
the release artifacts of that deploy build. Nothing here is estimated;
where a number was not retrieved, it is omitted rather than guessed.

| Operation | Evidence | Fee charged | Tx size |
|---|---|---|---|
| `check(100 bps)` on live BTC guard (3 fresh feeds, quorum 3/3) | [`9b34386e…fff7ad6`](https://stellar.expert/explorer/testnet/tx/9b34386e7f9753e702eb56eb67b1a85c7b480c6a2f45c5a178e7bb509fff7ad6), ledger 6273618 | 0.0003913 XLM (3,913 stroops = 3,285 non-refundable + 528 refundable + 100 inclusion fee) | 608 bytes |
| SafeVault `withdraw` at guarded price (guard call + token transfer) | [`52388c1a…e86f3c`](https://stellar.expert/explorer/testnet/tx/52388c1ad1eb566eb45fec08edc4e1028226d6fc3dbd4786dd570ccc65e86f3c), ledger 6273622 | 0.0010118 XLM (10,118 stroops = 9,021 non-refundable + 997 refundable + 100 inclusion fee) | 1,100 bytes |
| SafeVault `withdraw` **blocked by divergence** (failed on-chain, no funds moved) | [`d5fe7082…f06334`](https://stellar.expert/explorer/testnet/tx/d5fe7082f6fb4d5f5f980567409e59fe70693fe190b0bbcf79ea9d9625f06334), ledger 6273637 | 0.0009121 XLM (9,121 stroops, fee_charged via Horizon) | — |
| SafeVault `withdraw` **blocked by staleness** (failed on-chain, no funds moved) | [`dd884740…67c34`](https://stellar.expert/explorer/testnet/tx/dd884740c426940dae6970bb133346cff478fb9256695feb945ad9cd7e767c34), ledger 6273684 | 0.0009121 XLM (9,121 stroops, fee_charged via Horizon) | — |
| `quote()` / `check()` reads via RPC simulation (demo UI) | No transaction submitted | No fee charged (simulation only — see note) | — |

Contract WASM sizes (`target/wasm32v1-none/release/`, 2026-12-16 deploy
build; contract logic unchanged since — later changes are tests/docs only):

| Contract | WASM size |
|---|---|
| MedianGuard | 21,112 bytes |
| SafeVault | 7,192 bytes |
| MockOracle (demo only) | 4,333 bytes |

Simulation vs. actual fees: the demo UI reads via RPC `simulateTransaction`,
which charges nothing; its `minResourceFee` is only an estimate of what a
submitted transaction would need. The two fee rows above are the actual
amounts charged on-chain for submitted transactions (non-refundable resource
fee + refundable fee + 100-stroop inclusion fee), read from stellar.expert —
they are not simulation estimates, and a fresh simulation today will quote a
different number because feed ages, footprint, and network resource prices
have moved since 2026-12-16.

Notes: the blocked-withdrawal sample transactions above also paid fees
(failed Soroban invocations still consume resources), but their fee
breakdowns were not retrieved in this check, so no number is quoted for
them. Fees scale with feed count (each feed is a cross-contract call) and
with the network resource prices at submission time; the two rows above
are 3-feed measurements, not a formula.

## Honest limitations

- **Single-operator live mode (canonical note):** when RedStone is stale/excluded, both fresh live feeds are Reflector (one operator). MedianGuard detects disagreement/staleness; it cannot manufacture independent sources. DIA (planned) closes this gap.

- **Quorum trimming cannot fix majority corruption.** If ≥ `min_quorum` feeds
  are manipulated in the same direction, the cluster median is wrong. Feed
  independence is an admin responsibility; MedianGuard makes the tradeoff
  explicit and configurable, it does not eliminate it.
- **RedStone is a pull oracle.** Its adapter only serves prices someone has
  written on-chain; on testnet that payload can be ~1h old. MedianGuard treats
  it as an optional source — missing/stale RedStone data is skipped like any
  other unreadable feed, with Reflector SEP-40 feeds as the backbone.
- **Testnet feed cadence is sparse.** The live instance's 2h `max_age_secs`
  is a testnet concession, shown openly in the UI; production would use
  minutes.
- **One asset per instance** (by design — deploy one MedianGuard per asset,
  each with its own feed set and quorum parameters).
- Demo mock prices are static between injections and the demo key is public
  by design; both are testnet-only demo mechanics, labeled as such in the UI.

## Layout

```
contracts/median-guard/   MedianGuard (quorum median guard + SEP-40 drop-in)
contracts/safe-vault/     SafeVault consumer (guard-gated withdrawals)
contracts/mock-oracle/    Admin-controlled SEP-40 oracle for fault injection
frontend/                 Static demo UI (live + fault-injection modes)
scripts/deploy.sh         One-command testnet redeploy
scripts/extend-ttl.sh     TTL extension for all deployed contracts
deployments.json          Current testnet contract IDs
```

## BUIDL assets

Gallery images live on the BUIDL page; SVG mirrors `docs/logo.svg` / `docs/architecture.svg` render inline here. Fresh fault-injection frame (clean baseline, no banner): `docs/demo-fault-injection-fresh.png` in the release/BUIDL gallery.

## Roadmap (not integrated — do not score as shipped)

- **DIA oracle feed (planned):** a third independent provider via the same
  SEP-40 feed interface; shown dashed in the architecture diagram. Not wired
  into any deployed instance today.
- Mainnet deployment, multi-asset registry, TWAP — out of scope for this build.

## Demo video

71s demo video (release asset, linked above) — real-motion recording of the live
demo after the 2026-12-26 banner fix, burned-in captions, flow: live
BTC/USD guard PASS → deviation slider 100→10 bps (BLOCKED · DIVERGENCE)
→ back to 100 bps PASS → fault-injection tab → spike feed A +50%
(quorum trims it, banner correctly appears) → withdraw succeeds →
divergence A +50% / B −50% → withdraw FAILS on-chain with decoded
`SafeVault PriceUntrusted ← MedianGuard Divergence (fresh 3, quorum 1/2)`
→ reset feeds → clean baseline, GUARD PASS, banner hidden again.
Current copy throughout (“Multiple feeds are normalized…”).

MIT licensed. Built for Stellar Hacks: Full Orbit (DoraHacks), testnet only.

## Chainlink second operator (2026-12-26)

Gate check on testnet (RPC simulation): Chainlink Data Feeds proxy
`CBUF6IADAWPWIDWRTHJNINKXHG2UTIQ6TU2F2HRAXWAI7OT3KJPKK6O4`, BTC/USD
data_id `01a0b4d920000332000000000000000000000000000000000000000000000000`,
18 decimals, $49,463.86, round 2779, age 11,741s at check (24h heartbeat).
RedStone BTC `CA4ANRUJLWRNEY6JT46LP2O7YM2R7HJWYWWIQUPW3WQEYXTV7GHIPC3L`:
8 decimals, $49,329.06, age 22,610s — stale, same payload as the existing
adapter. So three *independent fresh* operators were not available; three
fresh feeds across two operators (Reflector + Chainlink) were.

MedianGuard now supports a native `Feed::Chainlink` variant with a
heartbeat-aware per-feed `max_age_secs`. New LIVE instance
`CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI`
(Reflector CEX/DEX + Reflector DEX + Chainlink + RedStone, min_feeds 3,
min_quorum 2): live `quote()` fresh_count 3, median $49,353.39;
`check(100)` ok, quorum 3, filtered 0, max deviation 56 bps, RedStone
stale/excluded. Proof: `docs/proof-snapshot-2026-12-27.json` (BTC guard section).
Tests: 48/48 (30 MedianGuard incl. 3 Chainlink + 9 SafeVault + 6 Router + 3 LendingPool).
The previous LIVE instance and the demo/SafeVault are untouched.

## Multi-asset router (2026-12-26)

`MedianGuardRouter` (`CBMRP7QTUA327B3VXXILS2JWSLJLDDHCWI2BRJV5EMDHBH2DTHIZ3D6I`) is one SEP-40 contract ID for many
assets: `assets()` → BTC, ETH; `lastprice(asset)`, `decimals()` 14,
`base()` USD, `resolution()` 7200, plus `guard(asset, bps)` /
`check(asset, bps)` circuit breaker keyed by asset. Each asset delegates
to its own MedianGuard instance — BTC `CAVL4YLQTYVCAYKI7ZQKVTRZIKQXFV5VT6CONQE34GNOEPGPZDLDEDSI`
(3 fresh feeds / 2 operators) and ETH `CBPBGONNA5ARJF5REJU3UW2VTSCJACJPLU5WJSKDVBPKFPYC6ISU64QH` (Reflector fresh +
Chainlink heartbeat-fresh, RedStone stale/excluded, quorum 2). Verified
live 2026-12-26: both `check(100)` ok=true (BTC quorum 3, max dev 62 bps;
ETH quorum 2, max dev 11 bps). Proof: `docs/proof-snapshot-2026-12-27.json` (router section).

Lending/liquidation integration tests (router crate): a single feed
crashing -50% is trimmed and does not liquidate a healthy position; a
consensus crash allows liquidation; three-way divergence blocks
liquidation with a typed error. The consumer knows only the router
address — no consumer code change to gain guarded pricing.

## LendingPool live (2026-12-27)

`LendingPool` (`CBN22MPUODFVBDJZVCEIXMYDLGTY33T34WPD5CKFBBUF2WB2OOCFZM3N`) is a live testnet liquidation consumer gated by the demo MedianGuard. With feeds diverged (A +50%, B −50%, quorum 1) liquidation **failed on-chain** ([tx 8af88555…](https://stellar.expert/explorer/testnet/tx/8af8855518d7f3e96efbb3276efeef807c4a9651bcf0af847ffc65f18c0053d6), PriceUntrusted, position untouched); after reset it liquidated at the guarded price ([tx 5af96aff…](https://stellar.expert/explorer/testnet/tx/5af96aff663f18552fa7bd0fa49a31eebeb0e78e900952295d60eb376cd46595)). Proof: `docs/proof-lending-pool-2026-12-27.json`. Frontend Live tab toggles BTC/USD ↔ ETH/USD.
