//! MedianGuardRouter — one contract ID, many guarded assets.
//!
//! Each asset is backed by its own MedianGuard instance (its own feeds,
//! staleness bound and quorum). The router exposes the full SEP-40
//! interface (`assets` / `lastprice` / `decimals` / `resolution` / `base`)
//! plus MedianGuard's circuit breaker (`guard` / `check`) keyed by asset,
//! so a lending pool can price BTC and ETH collateral through a single
//! oracle address and still get quorum-trimmed medians per asset.
//!
//! The router holds no price logic of its own: every call delegates to the
//! per-asset guard, so a broken asset instance cannot poison another asset.

#![no_std]

use soroban_sdk::{
    contract, contractclient, contracterror, contractevent, contractimpl, contracttype, vec,
    Address, Env, Map, Symbol, Vec,
};

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

/// Mirror of MedianGuard's GuardReport (XDR-compatible).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuardReport {
    pub ok: bool,
    pub median: i128,
    pub max_deviation_bps: u32,
    pub fresh_count: u32,
    pub quorum_count: u32,
    pub filtered_count: u32,
    pub reason: u32,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
pub enum Error {
    UnknownAsset = 1,
    Divergence = 2,
    Stale = 3,
    NotEnoughFeeds = 4,
    InvalidConfig = 5,
}

#[contractclient(name = "GuardClient")]
pub trait Guard {
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn decimals(env: Env) -> u32;
    fn resolution(env: Env) -> u32;
    fn guard(env: Env, max_deviation_bps: u32) -> Result<i128, soroban_sdk::Error>;
    fn check(env: Env, max_deviation_bps: u32) -> GuardReport;
}

#[contractevent]
pub struct RouteSet {
    #[topic]
    pub asset: Symbol,
    pub guard: Address,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Routes,
}

#[contract]
pub struct MedianGuardRouter;

#[contractimpl]
impl MedianGuardRouter {
    pub fn __constructor(
        env: Env,
        admin: Address,
        routes: Map<Symbol, Address>,
    ) -> Result<(), Error> {
        if routes.is_empty() {
            return Err(Error::InvalidConfig);
        }
        let s = env.storage().instance();
        s.set(&DataKey::Admin, &admin);
        s.set(&DataKey::Routes, &routes);
        Ok(())
    }

    pub fn admin(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    /// Add or replace the guard instance for an asset. Admin only.
    pub fn set_route(env: Env, asset: Symbol, guard: Address) {
        Self::admin(env.clone()).require_auth();
        let mut routes = Self::routes(env.clone());
        routes.set(asset.clone(), guard.clone());
        env.storage().instance().set(&DataKey::Routes, &routes);
        RouteSet { asset, guard }.publish(&env);
    }

    pub fn routes(env: Env) -> Map<Symbol, Address> {
        env.storage().instance().get(&DataKey::Routes).unwrap()
    }

    pub fn route(env: Env, asset: Symbol) -> Option<Address> {
        Self::routes(env).get(asset)
    }

    // -- SEP-40 -------------------------------------------------------------

    pub fn assets(env: Env) -> Vec<Asset> {
        let mut out = Vec::new(&env);
        for asset in Self::routes(env.clone()).keys() {
            out.push_back(Asset::Other(asset));
        }
        out
    }

    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        let symbol = match &asset {
            Asset::Other(s) => s.clone(),
            Asset::Stellar(_) => return None,
        };
        let guard = Self::route(env.clone(), symbol)?;
        GuardClient::new(&env, &guard).try_lastprice(&asset).ok()?.ok()?
    }

    pub fn decimals(_env: Env) -> u32 {
        14
    }

    pub fn resolution(env: Env) -> u32 {
        // Tightest bound among routed guards.
        let mut best = u32::MAX;
        for guard in Self::routes(env.clone()).values() {
            if let Ok(Ok(r)) = GuardClient::new(&env, &guard).try_resolution() {
                if r < best {
                    best = r;
                }
            }
        }
        if best == u32::MAX {
            0
        } else {
            best
        }
    }

    pub fn base(env: Env) -> Asset {
        Asset::Other(Symbol::new(&env, "USD"))
    }

    // -- Circuit breaker, keyed by asset ------------------------------------

    pub fn guard(env: Env, asset: Symbol, max_deviation_bps: u32) -> Result<i128, Error> {
        let guard = Self::route(env.clone(), asset).ok_or(Error::UnknownAsset)?;
        match GuardClient::new(&env, &guard).try_guard(&max_deviation_bps) {
            Ok(Ok(price)) => Ok(price),
            Ok(Err(e)) => Err(map_guard_error(e)),
            Err(_) => Err(Error::NotEnoughFeeds),
        }
    }

    pub fn check(env: Env, asset: Symbol, max_deviation_bps: u32) -> GuardReport {
        let guard = match Self::route(env.clone(), asset) {
            Some(g) => g,
            None => {
                return GuardReport {
                    ok: false,
                    median: 0,
                    max_deviation_bps: 0,
                    fresh_count: 0,
                    quorum_count: 0,
                    filtered_count: 0,
                    reason: 3,
                }
            }
        };
        match GuardClient::new(&env, &guard).try_check(&max_deviation_bps) {
            Ok(Ok(report)) => report,
            _ => GuardReport {
                ok: false,
                median: 0,
                max_deviation_bps: 0,
                fresh_count: 0,
                quorum_count: 0,
                filtered_count: 0,
                reason: 3,
            },
        }
    }
}

/// MedianGuard error codes: 1 Divergence, 2 Stale, 3 NotEnoughFeeds.
fn map_guard_error(e: soroban_sdk::Error) -> Error {
    match e.get_code() {
        1 => Error::Divergence,
        2 => Error::Stale,
        _ => Error::NotEnoughFeeds,
    }
}

// Keep `vec` import used on all SDK feature combos.
#[allow(dead_code)]
fn _vec_marker(env: &Env) -> Vec<u32> {
    vec![env, 0]
}

#[cfg(test)]
mod test;
