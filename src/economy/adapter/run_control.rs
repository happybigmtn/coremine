//! UI round routing consumes only an authenticated owner-issued Run capability.
use crate::economy::{
    adapter::{NativePlay, Wallet},
    owner::EconomyError,
    quote::types::QuoteRequest,
    run_draw::NativeInputs,
    run_session::{RunError, RunRound},
};

#[derive(Debug, thiserror::Error)]
pub(crate) enum TablePlayError {
    #[error(transparent)]
    Economy(#[from] EconomyError),
    #[error(transparent)]
    Run(#[from] RunError),
}

pub(crate) fn play(
    wallet: &Wallet,
    token: Option<RunRound>,
    request: QuoteRequest,
    inputs: NativeInputs,
) -> Result<NativePlay, TablePlayError> {
    match token {
        Some(token) => Ok(wallet.play_recoverable_run_round(token, inputs)?),
        None => Ok(wallet.play_recoverable(request, inputs)?),
    }
}
