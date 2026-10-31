//! Mine scenarios. Every step is a real transaction against the deployed Gate and
//! Mine programs, in the order a miner takes them: a currency, a seeded epoch, a
//! committed proof, an uploaded and verified proof, an admitted claim.
use super::fixture::*;

/// A bound on verifier steps, so a verifier that never finishes fails the test.
const MAXIMUM_STEPS: usize = 128;

/// One LiteSVM bank holding a created currency, plus the founder who pays for
/// every scenario step.
pub struct Mine {
    pub svm: LiteSVM,
    pub payer: Keypair,
    pub currency: Address,
    pub mint: Address,
    pub token: Address,
}

impl Mine {
    /// Loads the deployed Gate and Mine, sets the
    /// clock to t=100 at slot 10 and creates a currency from the published test
    /// vector's parameters, except that the first window opens then
    /// (`earliest_start` 100). `configure` adjusts the parameters before creation.
    pub fn currency(
        identity: [u8; 32],
        token: Address,
        configure: impl FnOnce(&mut solana::CurrencyParameters),
    ) -> Self {
        Self::currency_founded_by(Keypair::new(), identity, token, configure)
    }

    /// [`Mine::currency`] founded by `payer`. A fixed payer makes the currency
    /// address, and so every proof in it, the same on every run.
    pub fn currency_founded_by(
        payer: Keypair,
        identity: [u8; 32],
        token: Address,
        configure: impl FnOnce(&mut solana::CurrencyParameters),
    ) -> Self {
        let mut svm = LiteSVM::new();
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!(concat!(
                env!("COREMINE_EMBEDDED_SBF_DIR"),
                "/coremine_token_gate.so"
            )),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/solana.so")),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters(identity);
        params.earliest_start = 100;
        configure(&mut params);
        let currency = currency_address(&payer, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &mint, params, token),
        );
        Self {
            svm,
            payer,
            currency,
            mint,
            token,
        }
    }

    /// Adds the native signature-verification precompiles, for Ed25519 consent.
    pub fn with_precompiles(mut self) -> Self {
        self.svm = self.svm.with_precompiles();
        self
    }

    /// Installs the adversarial advance proxy, the controller that signs for
    /// program-derived recipients, at its fixed test address.
    pub fn with_advance_proxy(mut self) -> Self {
        self.svm
            .add_program(
                ADVANCE_PROXY,
                include_bytes!(concat!(
                    env!("COREMINE_EMBEDDED_SBF_DIR"),
                    "/coremine_advance_proxy.so"
                )),
            )
            .unwrap();
        self
    }

    pub fn state<T: bytemuck::Pod>(&self, address: Address) -> T {
        state(&self.svm, address)
    }

    /// Starts the epoch after the currency's latest one and fixes its seed.
    /// The caller has already moved the clock past the previous commit window.
    /// When an epoch-advance prefix already started that epoch and its commit
    /// window is still open, only seeds it.
    pub fn seeded_epoch(&mut self) -> Address {
        let config: solana::NativeCurrency = self.state(self.currency);
        if config.latest_epoch > 0 && config.last_seeded_epoch != config.latest_epoch {
            let latest = epoch_address(self.currency, config.latest_epoch);
            let started: solana::NativeEpoch = self.state(latest);
            let clock: solana_clock::Clock = self.svm.get_sysvar();
            if (clock.unix_timestamp as u64) < started.commit_deadline {
                seed(&mut self.svm, &self.payer, self.currency, latest);
                return latest;
            }
        }
        let previous =
            (config.latest_epoch > 0).then(|| epoch_address(self.currency, config.latest_epoch));
        let last = (config.last_seeded_epoch > 0)
            .then(|| epoch_address(self.currency, config.last_seeded_epoch));
        let epoch = start(
            &mut self.svm,
            &self.payer,
            self.currency,
            config.latest_epoch + 1,
            previous,
            last,
        );
        seed(&mut self.svm, &self.payer, self.currency, epoch);
        epoch
    }

    /// Sends the epoch-advance prefix alone and returns its transaction's
    /// compute units; it starts or seeds an epoch when one is due.
    pub fn advance_epoch(&mut self) -> u64 {
        let config: solana::NativeCurrency = self.state(self.currency);
        let latest =
            (config.latest_epoch > 0).then(|| epoch_address(self.currency, config.latest_epoch));
        let last = (config.last_seeded_epoch > 0)
            .then(|| epoch_address(self.currency, config.last_seeded_epoch));
        let call = advance_epoch_instruction(
            &self.payer,
            self.currency,
            latest,
            config.latest_epoch + 1,
            last,
        );
        send(&mut self.svm, &self.payer, None, call)
    }

    /// The reference miner's untipped proof for `recipient` in this seeded epoch.
    pub fn proof(&self, epoch: Address, recipient: Address) -> Proof {
        proof(&self.svm, &self.payer, self.currency, epoch, recipient)
    }

    /// Records the proof's commitment, inside the epoch's commit window.
    pub fn committed_proof(&mut self, epoch: Address, recipient: Address) -> (Proof, Address) {
        let p = self.proof(epoch, recipient);
        let commitment = commitment(&mut self.svm, &self.payer, self.currency, epoch, &p);
        (p, commitment)
    }

    /// Begins the proof account and writes every chunk; needs the proof window open.
    pub fn upload(&mut self, epoch: Address, p: &Proof) {
        upload(&mut self.svm, &self.payer, self.currency, epoch, p);
    }

    /// Moves the clock to the epoch's commit deadline, which opens its proof window.
    pub fn open_proof_window(&mut self, epoch: Address) {
        let e: solana::NativeEpoch = self.state(epoch);
        let clock: solana_clock::Clock = self.svm.get_sysvar();
        time(&mut self.svm, e.commit_deadline as i64, clock.slot + 1);
    }

    /// Moves the clock to the epoch's proof deadline, after which claims collect.
    pub fn close_proof_window(&mut self, epoch: Address) {
        let e: solana::NativeEpoch = self.state(epoch);
        let clock: solana_clock::Clock = self.svm.get_sysvar();
        time(&mut self.svm, e.proof_deadline as i64, clock.slot + 1);
    }

    /// Runs every `advance_native_proof` step of an uploaded proof, inside its
    /// proof window, and returns the compute units each step consumed.
    pub fn verify(&mut self, epoch: Address, p: &Proof) -> Vec<u64> {
        let mut units = Vec::new();
        while state::<solana::NativeVerification>(&self.svm, p.address)
            .core
            .verified
            == 0
        {
            assert!(units.len() < MAXIMUM_STEPS, "the proof did not verify within {MAXIMUM_STEPS} steps");
            let step = advance(self.currency, epoch, p, units.len() as u64);
            units.push(send(&mut self.svm, &self.payer, None, step));
        }
        units
    }

    /// A committed, uploaded and fully verified proof; leaves the proof window open.
    pub fn verified_proof(&mut self, epoch: Address, recipient: Address) -> (Proof, Address) {
        let (p, commitment) = self.committed_proof(epoch, recipient);
        self.open_proof_window(epoch);
        self.upload(epoch, &p);
        self.verify(epoch, &p);
        (p, commitment)
    }

    /// An untipped claim admitted from a verified proof; returns the proof and claim.
    pub fn admitted_claim(&mut self, epoch: Address, recipient: Address) -> (Proof, Address) {
        let (p, commitment) = self.verified_proof(epoch, recipient);
        send(
            &mut self.svm,
            &self.payer,
            None,
            admit(&self.payer, self.currency, epoch, &p, commitment),
        );
        (p, claim_address(epoch, recipient))
    }
}

/// A currency with a long work window and no epoch yet, for epoch start/seed tests.
pub fn epoch_fixture(identity: [u8; 32]) -> (LiteSVM, Keypair, Address) {
    let Mine {
        svm,
        payer,
        currency,
        ..
    } = Mine::currency(identity, anchor_spl::token::Token::id(), |parameters| {
        parameters.work_window = 1000;
        parameters.earliest_start = 0;
    });
    (svm, payer, currency)
}
