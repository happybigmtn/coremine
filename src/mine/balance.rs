//! The wallet's COREMINE balance: its token accounts of the currency's mint, read from
//! finalized chain state over JSON-RPC. Errors never quote the endpoint, whose URL can carry
//! a provider key.
use serde_json::{json, Value};
use std::time::Duration;

/// A token amount in the mint's atomic units.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Balance {
    pub atomic: u128,
    pub decimals: u8,
}

pub(super) fn read(
    rpc_url: &str,
    wallet: &str,
    mint: &str,
    decimals: u8,
) -> Result<Balance, String> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "getTokenAccountsByOwner",
        "params": [wallet, { "mint": mint }, { "encoding": "jsonParsed", "commitment": "finalized" }] });
    let mut response = agent
        .post(rpc_url)
        .header("content-type", "application/json")
        .send(body.to_string())
        .map_err(|_| "the RPC endpoint did not answer".to_owned())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the RPC endpoint answered HTTP {status}"));
    }
    let text = response
        .body_mut()
        .read_to_string()
        .map_err(|_| "the RPC endpoint's answer could not be read".to_owned())?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| "the RPC endpoint's answer is not JSON".to_owned())?;
    if !value["error"].is_null() {
        return Err("the RPC endpoint refused the balance read".to_owned());
    }
    let accounts = value["result"]["value"]
        .as_array()
        .ok_or_else(|| "the RPC endpoint's answer has no token accounts".to_owned())?;
    let mut atomic: u128 = 0;
    for account in accounts {
        let info = &account["account"]["data"]["parsed"]["info"];
        if info["mint"].as_str() != Some(mint) {
            return Err("the RPC endpoint answered with another mint".to_owned());
        }
        let amount = info["tokenAmount"]["amount"]
            .as_str()
            .and_then(|text| text.parse::<u128>().ok())
            .ok_or_else(|| "a token account has no amount".to_owned())?;
        atomic = atomic
            .checked_add(amount)
            .ok_or_else(|| "the token amounts overflow".to_owned())?;
    }
    Ok(Balance { atomic, decimals })
}

/// `atomic` in whole units with at least two decimals and no trailing zeros past them, then
/// `symbol`: 1234500000 at 6 decimals is `1234.50 CMLOC`, 333333 is `0.333333 CMLOC`.
#[must_use]
pub fn amount(atomic: u128, decimals: u8, symbol: &str) -> String {
    let scale = 10_u128.pow(u32::from(decimals));
    let whole = atomic / scale;
    let mut fraction = format!("{:0width$}", atomic % scale, width = usize::from(decimals));
    while fraction.len() > 2 && fraction.ends_with('0') {
        fraction.pop();
    }
    while fraction.len() < 2 {
        fraction.push('0');
    }
    format!("{whole}.{fraction} {symbol}")
}
