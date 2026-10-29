//! Existing Dragon companion record; persistence encoding is unchanged.
pub(super) use super::super::private_store::{invalid, Identity};
use crate::{dragon_tiger::rules::continuation::PreparedContinuation, economy::units::BookId};
use serde::{Deserialize, Serialize};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::economy::owner) struct Record {
    pub anchor: Option<BookId>,
    pub transition: PreparedContinuation,
}
pub(in crate::economy::owner) type Store = super::super::private_store::Store<Record>;
