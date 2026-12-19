//! Concentrated liquidity pools read from their onchain accounts.
//!
//! Each supported program has a decoder written from its open source program code, and the
//! sell simulations walk the real ticks or bins instead of assuming a constant product curve.

pub mod bytes;

pub mod math;

pub mod concentrated;
pub mod whirlpool;

pub mod curve;
pub mod dlmm;
#[cfg(test)]
mod fixture;
pub mod model;
pub mod pumpswap;
pub mod raydium_clmm;
#[cfg(feature = "rpc")]
pub mod rpc;
