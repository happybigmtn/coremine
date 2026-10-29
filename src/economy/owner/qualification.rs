//! Explicit offline qualification. Ordinary and durable owners never select this mode.
use super::{Backing, BookRequest, Economy, EconomyError, Genesis, Journal, Profile};
use crate::economy::{
    clock::Clock,
    journal::ledger::DomainError,
    quote::{policy::PolicyVersion, QuoteService},
    run_draw::DemoSeed,
};
use sha2::{Digest, Sha256};

/// Domain for deterministic native chance in an in-memory Testnet qualification owner.
pub const NATIVE_QUALIFICATION_PROTOCOL: &str = "edge-native-qualification-v1";

/// Offline qualification root. This grants no durable or value-bearing entropy authority.
#[derive(Clone, Copy)]
pub struct QualificationSeed([u8; 32]);

impl QualificationSeed {
    #[must_use]
    pub const fn new(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }
}

impl Economy {
    /// Starts a reproducible, in-memory Testnet qualification economy.
    ///
    /// This constructor cannot open a durable log or select Mainnet. Ordinary constructors
    /// keep OS entropy. Neither journals nor callers can change an existing owner's mode.
    /// # Errors
    /// Quote registry or genesis validation failures, as with [`Self::genesis`].
    pub fn genesis_qualification(
        clock: impl Clock + 'static,
        seed: QualificationSeed,
    ) -> Result<Self, EconomyError> {
        Self::genesis_qualification_under(PolicyVersion::Edge1, clock, seed)
    }

    /// As [`Self::genesis_qualification`], running `version`; COREMINE instances such as
    /// the Table Server's local ledger pass [`PolicyVersion::COREMINE`].
    /// # Errors
    /// As [`Self::genesis_qualification`].
    pub fn genesis_qualification_under(
        version: PolicyVersion,
        clock: impl Clock + 'static,
        seed: QualificationSeed,
    ) -> Result<Self, EconomyError> {
        let policy = version.policy(Profile::Testnet);
        let mut economy = Self::start(
            Backing::Memory(Journal::new(Genesis::of(&policy)?)),
            Box::new(clock),
            QuoteService::embedded(policy)?,
            Vec::new(),
        )?;
        economy.qualification_seed = Some(seed);
        Ok(economy)
    }

    pub(super) fn qualification_native_seed(
        &self,
        seed: QualificationSeed,
        book: &BookRequest,
        contract: &super::native::NativeContract,
    ) -> Result<u64, EconomyError> {
        if !matches!(self.backing, Backing::Memory(_))
            || self.quotes.policy().profile != Profile::Testnet
        {
            return Err(EconomyError::NativeEntropyUnavailable);
        }
        // Accepted ordinal is local to this account/game, so other sessions and refusals
        // cannot consume its stream. The zero-seed plan binds the exact native v1 model,
        // request and external context without sampling or changing sampler identity.
        let ordinal = self
            .state()
            .books
            .values()
            .filter(|record| record.account == book.account && record.table == book.request.game)
            .count();
        let ordinal = u64::try_from(ordinal).map_err(|_| DomainError::Overflow)?;
        let template = contract.prepare(&book.request, DemoSeed::new(0))?;
        let mut hash = Sha256::new();
        hash.update(contract.qualification_domain().as_bytes());
        hash.update(seed.0);
        hash.update(book.account.0.to_be_bytes());
        hash.update(ordinal.to_be_bytes());
        hash.update(template.digest());
        let digest = hash.finalize();
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&digest[..8]);
        Ok(u64::from_be_bytes(bytes))
    }
}
