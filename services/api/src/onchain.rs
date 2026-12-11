//! Reads the devnet depth registry for the API, so browsers never need an RPC key.

use anchor_lang::AccountDeserialize;
use anchor_lang::prelude::Pubkey;
use base64::Engine;
use depth_registry::TokenDepth;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

pub const PROGRAM_ID: &str = "4ySwidNifs2gXY8aCj3K4Qn21f6MiZRxd6pBLEC2fjzZ";

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct OnChainDepth {
    pub address: String,
    pub spot_price_micro_usd: u64,
    pub haircut_bps: [u16; 4],
    pub max_clean_exit_usd: u64,
    pub confidence: u8,
    pub flags: u16,
    pub version: u64,
    pub updated_slot: u64,
    pub updated_unix: i64,
}

pub fn depth_address(mint: &str) -> Option<Pubkey> {
    let program = Pubkey::from_str(PROGRAM_ID).ok()?;
    let mint = Pubkey::from_str(mint).ok()?;
    Some(Pubkey::find_program_address(&[b"depth", mint.as_ref()], &program).0)
}

/// Decodes a TokenDepth account, checking the Anchor discriminator.
pub fn decode(address: &Pubkey, data: &[u8]) -> Option<OnChainDepth> {
    let account = TokenDepth::try_deserialize(&mut &data[..]).ok()?;
    Some(OnChainDepth {
        address: address.to_string(),
        spot_price_micro_usd: account.spot_price_micro_usd,
        haircut_bps: account.haircut_bps,
        max_clean_exit_usd: account.max_clean_exit_usd,
        confidence: account.confidence,
        flags: account.flags,
        version: account.version,
        updated_slot: account.updated_slot,
        updated_unix: account.updated_unix,
    })
}

#[derive(Deserialize)]
struct RpcResponse<T> {
    result: Option<T>,
}
#[derive(Deserialize)]
struct MultipleAccounts {
    value: Vec<Option<AccountData>>,
}
#[derive(Deserialize)]
struct AccountData {
    data: (String, String),
    owner: String,
}

/// Reads depth accounts for the given mints in chunks of 100. Missing accounts are `None`.
/// Errors never include the RPC URL.
pub async fn read_depths(
    http: &reqwest::Client,
    rpc_url: &str,
    mints: &[String],
) -> Result<(Vec<Option<OnChainDepth>>, Option<u64>), String> {
    let addresses: Vec<Option<Pubkey>> = mints.iter().map(|mint| depth_address(mint)).collect();
    let mut depths = Vec::with_capacity(mints.len());
    for chunk in addresses.chunks(100) {
        let keys: Vec<String> = chunk
            .iter()
            .map(|address| address.map(|value| value.to_string()).unwrap_or_default())
            .collect();
        let body = serde_json::json!({
            "jsonrpc": "2.0",
            "id": "cashout-registry",
            "method": "getMultipleAccounts",
            "params": [keys, {"encoding": "base64", "commitment": "confirmed"}]
        });
        let response = http
            .post(rpc_url)
            .json(&body)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| format!("registry RPC failed: {}", error.without_url()))?
            .json::<RpcResponse<MultipleAccounts>>()
            .await
            .map_err(|error| format!("registry RPC body: {}", error.without_url()))?;
        let values = response
            .result
            .map(|result| result.value)
            .unwrap_or_default();
        for (address, account) in chunk
            .iter()
            .zip(values.into_iter().chain(std::iter::repeat_with(|| None)))
        {
            let decoded = match (address, account) {
                (Some(address), Some(account))
                    if account.owner == PROGRAM_ID && account.data.1 == "base64" =>
                {
                    base64::engine::general_purpose::STANDARD
                        .decode(&account.data.0)
                        .ok()
                        .and_then(|bytes| decode(address, &bytes))
                }
                _ => None,
            };
            depths.push(decoded);
        }
    }
    let slot = http
        .post(rpc_url)
        .json(&serde_json::json!({"jsonrpc": "2.0", "id": "cashout-slot", "method": "getSlot", "params": [{"commitment": "confirmed"}]}))
        .send()
        .await
        .ok();
    let slot = match slot {
        Some(response) => response
            .json::<RpcResponse<u64>>()
            .await
            .ok()
            .and_then(|body| body.result),
        None => None,
    };
    Ok((depths, slot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchor_lang::AccountSerialize;

    #[test]
    fn derives_the_live_vine_pda() {
        let address = depth_address("6AJcP7wuLwmRYLBNbi825wgguaPsWzPBEHcHndpRpump")
            .map(|value| value.to_string());
        assert_eq!(
            address.as_deref(),
            Some("63xK4zP5to9zuxJcpkL27PJZ4msAQ82ba1m2fUxeubxk")
        );
        assert!(depth_address("not a key").is_none());
    }

    #[test]
    fn decodes_and_rejects() {
        let account = TokenDepth {
            mint: Pubkey::new_unique(),
            updated_slot: 7,
            updated_unix: 9,
            spot_price_micro_usd: 6_563,
            haircut_bps: [47, 115, 442, 1495],
            max_clean_exit_usd: 10_064,
            confidence: 50,
            flags: 0,
            version: 6,
            bump: 255,
        };
        let mut bytes = Vec::new();
        account.try_serialize(&mut bytes).expect("serialize");
        let address = Pubkey::new_unique();
        let decoded = decode(&address, &bytes).expect("decodes");
        assert_eq!(decoded.haircut_bps, [47, 115, 442, 1495]);
        assert_eq!(decoded.version, 6);
        assert!(decode(&address, &[1_u8; 92]).is_none());
    }
}
