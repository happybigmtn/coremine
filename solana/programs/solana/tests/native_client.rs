//! The actual Kit client sends signed wire transactions to a persistent local
//! SVM. This is an IPC test transport, not a claim about public RPC or latency.
#[allow(dead_code, unused_imports)]
mod common;
use anchor_lang::{Discriminator, Id};
use anchor_v2_testing::{litesvm::LiteSVM, Keypair, Signer, VersionedTransaction};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use solana_clock::Clock;
use solana_slot_hashes::SlotHashes;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    process::{Child, Command, Stdio},
    str::FromStr,
};

struct OwnedChild {
    child: Child,
}

impl OwnedChild {
    fn spawn(command: &mut Command) -> std::io::Result<Self> {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
        Ok(Self {
            child: command.spawn()?,
        })
    }
}

impl Drop for OwnedChild {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        let group = -i32::try_from(self.child.id()).expect("fixture child PID fits i32");
        unsafe {
            kill(group, 9);
        }
        let _ = self.child.wait();
    }
}

// SOURCE ONLY: these bank observations and their proposed controls are UNRUN.
// This fixture quotes only the bank's current blockhash. It does not invent a
// historical blockhash queue or resolve durable-nonce fees from outside state.
fn native_bank_observation(bank: &LiteSVM, method: &str, params: &Value) -> Result<Value, Value> {
    let invalid = || json!({"code":-32602,"message":"Invalid owned-bank observation parameters"});
    let clock: Clock = bank.get_sysvar();
    let config = params.get(1);
    if let Some(minimum) = config.and_then(|value| value.get("minContextSlot")) {
        let minimum = minimum.as_u64().ok_or_else(invalid)?;
        if clock.slot < minimum {
            return Err(
                json!({"code":-32016,"message":"Minimum context slot has not been reached",
                "data":{"contextSlot":clock.slot}}),
            );
        }
    }
    match method {
        "getBalance" => {
            let address = anchor_lang::Address::from_str(params[0].as_str().ok_or_else(invalid)?)
                .map_err(|_| invalid())?;
            // RPC balance of an absent account is zero; this comes from actual
            // bank absence, not an invented balance for unavailable observations.
            Ok(
                json!({"context":{"slot":clock.slot},"value":bank.get_balance(&address).unwrap_or(0)}),
            )
        }
        "getMinimumBalanceForRentExemption" => {
            let length =
                usize::try_from(params[0].as_u64().ok_or_else(invalid)?).map_err(|_| invalid())?;
            Ok(json!(bank.minimum_balance_for_rent_exemption(length)))
        }
        "getFeeForMessage" => {
            let bytes = STANDARD
                .decode(params[0].as_str().ok_or_else(invalid)?)
                .map_err(|_| invalid())?;
            let message: solana_message::VersionedMessage =
                wincode::deserialize(&bytes).map_err(|_| invalid())?;
            let message = solana_message::SanitizedVersionedMessage::try_from(message)
                .map_err(|_| invalid())?;
            if message.message.recent_blockhash() != &bank.latest_blockhash() {
                return Ok(json!({"context":{"slot":clock.slot},"value":null}));
            }
            // Reserved write-lock demotion does not enter either fee calculation
            // or compute-budget parsing. Actual lookup tables use this bank.
            let message = solana_message::SanitizedMessage::try_new(
                message,
                bank.accounts_db(),
                &std::collections::HashSet::new(),
            )
            .map_err(|_| invalid())?;
            let config = solana_runtime_transaction::transaction_meta::TransactionConfiguration
                ::try_from_sanitized_message(&message, bank.get_feature_set_ref())
                .map_err(|_| invalid())?;
            let fee = solana_fee::calculate_fee(
                &message,
                bank.get_fee_structure().lamports_per_signature,
                config.priority_fee_lamports,
                solana_fee::FeeFeatures {},
            );
            Ok(json!({"context":{"slot":clock.slot},"value":fee}))
        }
        _ => Err(invalid()),
    }
}

// A batch always uses ONE selected owned bank and that bank's actual Clock.
fn native_bank_accounts(bank: &LiteSVM, params: &Value) -> Result<Value, Value> {
    let invalid = || json!({"code":-32602,"message":"Invalid owned-bank account batch parameters"});
    let addresses = params[0].as_array().ok_or_else(invalid)?;
    if addresses.len() > 100 || params[1]["encoding"] != "base64" {
        return Err(invalid());
    }
    let clock: Clock = bank.get_sysvar();
    if let Some(minimum) = params[1].get("minContextSlot") {
        let minimum = minimum.as_u64().ok_or_else(invalid)?;
        if clock.slot < minimum {
            return Err(
                json!({"code":-32016,"message":"Minimum context slot has not been reached",
                "data":{"contextSlot":clock.slot}}),
            );
        }
    }
    let mut values = Vec::with_capacity(addresses.len());
    for value in addresses {
        let address = anchor_lang::Address::from_str(value.as_str().ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        values.push(bank.get_account(&address).map(|account| json!({
            "data":[STANDARD.encode(&account.data),"base64"],"owner":account.owner.to_string(),
            "lamports":account.lamports,"executable":account.executable,"rentEpoch":0,"space":account.data.len()
        })).unwrap_or(Value::Null));
    }
    Ok(json!({"context":{"slot":clock.slot},"value":values}))
}

// Pinned LiteSVM0.18 MAINNET_ACTIVE_FEATURES maximum (features.rs), checked
// against the constructor policy separately from actual bank/RPC observations.
const ADMISSION_INSTALLATION_SLOT: u64 = 447_552_000;

/// The independent source of a program's code pin: a fixed hash identifying a LiteSVM-embedded
/// artifact, or the path of the exact-source build artifact this fixture installed,
/// which the client process reads and hashes itself before any RPC.
enum ArtifactPin {
    Fixed(&'static str),
    Built(&'static str),
}

// Expected byte inputs are provided out-of-band BEFORE any Node RPC request.
// These expected loader bytes are never installed as fabricated bank state.
fn native_admission_program_input(
    bank: &LiteSVM,
    program: anchor_lang::Address,
    loader: anchor_lang::Address,
    code: &[u8],
    artifact: ArtifactPin,
) -> Value {
    use solana_loader_v3_interface::state::UpgradeableLoaderState;
    let mut input = json!({"program":program.to_string(),"owner":loader.to_string(),
        "codeBase64":STANDARD.encode(code)});
    match artifact {
        ArtifactPin::Fixed(sha256) => input["artifactSha256"] = json!(sha256),
        ArtifactPin::Built(path) => input["artifact"] = json!(path),
    }
    let expected = if loader == solana_sdk_ids::bpf_loader_upgradeable::id() {
        let (data_address, _) =
            anchor_lang::Address::find_program_address(&[program.as_ref()], &loader);
        let metadata = wincode::serialize(&UpgradeableLoaderState::ProgramData {
            slot: ADMISSION_INSTALLATION_SLOT,
            upgrade_authority_address: None,
        })
        .unwrap();
        let mut data = metadata;
        data.resize(UpgradeableLoaderState::size_of_programdata_metadata(), 0);
        data.extend_from_slice(code);
        let actual = bank.get_account(&data_address).unwrap();
        assert_eq!(actual.owner, loader);
        assert!(!actual.executable);
        assert_eq!(
            actual.data, data,
            "owned installation must match independently reconstructed artifact/loader inputs"
        );
        input["programData"] = json!({"address":data_address.to_string(),"accountBase64":STANDARD.encode(&data),"upgradeAuthority":null});
        wincode::serialize(&UpgradeableLoaderState::Program {
            programdata_address: data_address,
        })
        .unwrap()
    } else {
        code.to_vec()
    };
    let actual = bank.get_account(&program).unwrap();
    assert_eq!(actual.owner, loader);
    assert!(actual.executable);
    assert_eq!(actual.data, expected);
    input["accountBase64"] = json!(STANDARD.encode(expected));
    input
}

/// Whether a transaction's last instruction is a verifier step, at the default or a batched size.
fn verifier_step(transaction: &VersionedTransaction) -> bool {
    transaction
        .message
        .instructions()
        .last()
        .is_some_and(|instruction| {
            instruction
                .data
                .starts_with(solana::instruction::AdvanceNativeProof::DISCRIMINATOR)
                || instruction
                    .data
                    .starts_with(solana::instruction::AdvanceNativeProofBatch::DISCRIMINATOR)
        })
}

fn native_admission_inputs(
    bank: &LiteSVM,
    payer: anchor_lang::Address,
    token: anchor_lang::Address,
) -> Value {
    let upgradeable = solana_sdk_ids::bpf_loader_upgradeable::id();
    let classic =
        anchor_lang::Address::from_str("TokenkegQfeZyiNwAJbNbGKPFXCWuBvf9Ss623VQ5DA").unwrap();
    let associated =
        anchor_lang::Address::from_str("ATokenGPvbdGVxr1b2hvZbsiqW5xWH25efTNsLJA8knL").unwrap();
    let replacement = bank
        .get_feature_set_ref()
        .is_active(&agave_feature_set::replace_spl_token_with_p_token::ID);
    // Fixed hashes identify the pinned LiteSVM embedded artifact, independently
    // of either its installed account bytes or the tested IPC/RPC observations.
    let (token_loader, token_sha) = if token == classic && !replacement {
        (
            solana_sdk_ids::bpf_loader::id(),
            "7b44674b9704fa7640fbebfac68389f338b500b8c2bc29175c27ed66838b5a3c",
        )
    } else if token == classic {
        (
            upgradeable,
            "53e587eee80c786bcfba1450397d92179a0f01def776d19fb4ddf690d64431cc",
        )
    } else {
        assert_eq!(token, anchor_spl::token_2022::Token2022::id());
        (
            upgradeable,
            "495e9d7680dd555cb126a6a8e5464af5be9b01f02f2cd70634352722d22e3cad",
        )
    };
    let token_code = if token_loader == upgradeable {
        let (data, _) = anchor_lang::Address::find_program_address(&[token.as_ref()], &upgradeable);
        bank.get_account(&data).unwrap().data[45..].to_vec()
    } else {
        bank.get_account(&token).unwrap().data
    };
    let associated_code = bank.get_account(&associated).unwrap().data;
    json!({"version":1,"payer":payer.to_string(),"genesis":solana_keccak_hasher::Hash::new_from_array([7;32]).to_string(),
    "programs":{
        "mining":native_admission_program_input(bank,solana::ID,upgradeable,
            include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/solana.so")),ArtifactPin::Built(concat!(env!("COREMINE_ARTIFACT_DIR"), "/solana.so"))),
        "gate":native_admission_program_input(bank,coremine_token_gate::ID,upgradeable,
            include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/coremine_token_gate.so")),ArtifactPin::Built(concat!(env!("COREMINE_ARTIFACT_DIR"), "/coremine_token_gate.so"))),
        "token":native_admission_program_input(bank,token,token_loader,&token_code,ArtifactPin::Fixed(token_sha)),
        "associated":native_admission_program_input(bank,associated,solana_sdk_ids::bpf_loader::id(),&associated_code,
            ArtifactPin::Fixed("6804554e69fd3a58caa191dc4a58f4c67223d30ca28ab8987f39fc18d2f7374d"))
    }})
}

#[test]
fn native_bank_observations_match_real_fee_balance_and_rent() {
    let mut bank = LiteSVM::new();
    let payer = Keypair::new();
    let recipient = Keypair::new();
    bank.airdrop(&payer.pubkey(), 1_000_000_000).unwrap();
    let consent = [43u8; 32];
    let instructions = [
        solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(100_003),
        solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_price(123),
        solana_ed25519_program::new_ed25519_instruction_with_signature(
            &consent,
            recipient.sign_message(&consent).as_array(),
            recipient.pubkey().as_array(),
        ),
        solana_system_interface::instruction::transfer(
            &payer.pubkey(),
            &recipient.pubkey(),
            1_000_000,
        ),
    ];
    let message = solana_message::Message::new_with_blockhash(
        &instructions,
        Some(&payer.pubkey()),
        &bank.latest_blockhash(),
    );
    let message = solana_message::VersionedMessage::Legacy(message);
    let wire = STANDARD.encode(wincode::serialize(&message).unwrap());
    let quote = native_bank_observation(&bank, "getFeeForMessage", &json!([wire])).unwrap();
    let before = bank.get_balance(&payer.pubkey()).unwrap();
    let transaction = VersionedTransaction::try_new(message, &[&payer]).unwrap();
    let receipt = bank.send_transaction(transaction).unwrap();
    assert_eq!(quote["value"].as_u64().unwrap(), receipt.fee);
    assert_eq!(
        before - bank.get_balance(&payer.pubkey()).unwrap(),
        1_000_000 + receipt.fee
    );
    assert_eq!(
        native_bank_observation(&bank, "getBalance", &json!([payer.pubkey().to_string()])).unwrap()
            ["value"],
        bank.get_balance(&payer.pubkey()).unwrap()
    );
    assert_eq!(
        native_bank_observation(
            &bank,
            "getBalance",
            &json!([Keypair::new().pubkey().to_string()])
        )
        .unwrap()["value"],
        0
    );
    for length in [0, 165, 4096] {
        assert_eq!(
            native_bank_observation(&bank, "getMinimumBalanceForRentExemption", &json!([length]))
                .unwrap(),
            json!(bank.minimum_balance_for_rent_exemption(length))
        );
    }
    // Two actual transaction signatures are distinct from precompile signatures.
    let instructions = [
        solana_system_interface::instruction::transfer(&payer.pubkey(), &recipient.pubkey(), 1),
        solana_system_interface::instruction::transfer(&recipient.pubkey(), &payer.pubkey(), 1),
    ];
    let message =
        solana_message::VersionedMessage::Legacy(solana_message::Message::new_with_blockhash(
            &instructions,
            Some(&payer.pubkey()),
            &bank.latest_blockhash(),
        ));
    let quote = native_bank_observation(
        &bank,
        "getFeeForMessage",
        &json!([STANDARD.encode(wincode::serialize(&message).unwrap())]),
    )
    .unwrap();
    let receipt = bank
        .send_transaction(VersionedTransaction::try_new(message, &[&payer, &recipient]).unwrap())
        .unwrap();
    assert_eq!(quote["value"].as_u64().unwrap(), receipt.fee);
}

#[test]
fn native_bank_observations_refuse_invalid_and_unavailable_inputs() {
    let bank = LiteSVM::new();
    assert_eq!(
        native_bank_observation(&bank, "getFeeForMessage", &json!(["not base64!"])).unwrap_err()
            ["code"],
        -32602
    );
    assert_eq!(
        native_bank_observation(
            &bank,
            "getFeeForMessage",
            &json!([STANDARD.encode([255; 4])])
        )
        .unwrap_err()["code"],
        -32602
    );
    assert_eq!(
        native_bank_observation(&bank, "getBalance", &json!(["invalid address"])).unwrap_err()
            ["code"],
        -32602
    );
    assert_eq!(
        native_bank_observation(&bank, "getMinimumBalanceForRentExemption", &json!([-1]))
            .unwrap_err()["code"],
        -32602
    );
    let clock: Clock = bank.get_sysvar();
    assert_eq!(
        native_bank_observation(
            &bank,
            "getBalance",
            &json!([solana::ID.to_string(),{"minContextSlot":clock.slot+1}])
        )
        .unwrap_err()["code"],
        -32016
    );
    let mut message = solana_message::Message::new_with_blockhash(
        &[],
        Some(&Keypair::new().pubkey()),
        &bank.latest_blockhash(),
    );
    message.recent_blockhash = [99; 32].into();
    let bytes = wincode::serialize(&solana_message::VersionedMessage::Legacy(message)).unwrap();
    assert!(
        native_bank_observation(&bank, "getFeeForMessage", &json!([STANDARD.encode(bytes)]))
            .unwrap()["value"]
            .is_null()
    );
}

#[test]
fn bridge_panic_cleans_only_its_owned_process_group() {
    let mut bridge_command = Command::new("sh");
    bridge_command
        .args(["-c", "sleep 60 & echo $!; wait"])
        .stdout(Stdio::piped());
    let mut bridge = OwnedChild::spawn(&mut bridge_command).unwrap();
    let mut output = BufReader::new(bridge.child.stdout.take().unwrap());
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    let descendant = line.trim().parse::<u32>().unwrap();

    let mut unrelated_command = Command::new("sleep");
    unrelated_command.arg("60");
    let mut unrelated = OwnedChild::spawn(&mut unrelated_command).unwrap();
    let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _bridge = bridge;
        panic!("intentional bridge-owner failure");
    }));
    assert!(failure.is_err());

    for attempt in 0..100 {
        let running = std::fs::read_to_string(format!("/proc/{descendant}/stat"))
            .is_ok_and(|stat| stat.split_whitespace().nth(2) != Some("Z"));
        if !running {
            break;
        }
        assert!(attempt < 99, "owned bridge descendant survived cleanup");
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        unrelated.child.try_wait().unwrap().is_none(),
        "bridge cleanup killed an unrelated process"
    );
}

/// The Token program a scenario's currency mints through.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Token {
    Classic,
    Extensions,
}
impl Token {
    fn program(self) -> anchor_lang::Address {
        match self {
            Token::Classic => anchor_spl::token::Token::id(),
            Token::Extensions => anchor_spl::token_2022::Token2022::id(),
        }
    }
}

/// Who authorizes the reward's tip route (the client's mode argument).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Authority {
    /// An untipped gift: the reward recipient receives the whole reward.
    Gift,
    /// A paid tip the recipient key signs in the admission transaction.
    Key,
    /// A paid tip authorized by the recipient key's detached Ed25519 signature.
    Detached,
    /// A program-derived recipient: pre-work receipt, then the PDA handoff.
    Pda,
}
impl Authority {
    fn mode(self) -> &'static str {
        match self {
            Authority::Gift => "direct",
            Authority::Key => "paid",
            Authority::Detached => "detached",
            Authority::Pda => "pda",
        }
    }
}

fn register_client_helper(
    svm: &mut LiteSVM,
    payer: &Keypair,
    recipient: &Keypair,
    recipient_address: anchor_lang::Address,
    authority: Authority,
    currency: anchor_lang::Address,
) {
    if recipient_address == payer.pubkey()
        || svm
            .get_account(&common::helper_address(
                currency,
                recipient_address,
                payer.pubkey(),
            ))
            .is_some()
    {
        return;
    }
    let expires = u64::try_from(svm.get_sysvar::<common::Clock>().unix_timestamp)
        .expect("fixture time must be nonnegative")
        .checked_add(3600)
        .expect("fixture helper expiry overflow");
    if authority == Authority::Pda {
        let pda =
            anchor_lang::Address::find_program_address(&[b"tip-recipient"], &common::ADVANCE_PROXY)
                .0;
        assert_eq!(recipient_address, pda);
        let register = common::register_pda_helper_instruction(
            currency,
            pda,
            payer.pubkey(),
            expires,
            1000,
            true,
        );
        svm.send_transaction(common::transaction(svm, payer, None, register))
            .unwrap();
    } else {
        let rent = svm.minimum_balance_for_rent_exemption(
            solana::NativeHelper::DISCRIMINATOR.len() + std::mem::size_of::<solana::NativeHelper>(),
        );
        let balance = svm.get_balance(&recipient.pubkey()).unwrap_or(0);
        svm.airdrop(&recipient.pubkey(), rent.saturating_sub(balance))
            .unwrap();
        let before_payer = svm.get_balance(&payer.pubkey()).unwrap();
        let register =
            common::register_helper_instruction(recipient, currency, payer.pubkey(), expires, 1000);
        let receipt = svm
            .send_transaction(common::transaction(svm, payer, Some(recipient), register))
            .unwrap();
        assert_eq!(
            before_payer - svm.get_balance(&payer.pubkey()).unwrap(),
            receipt.fee
        );
        assert_eq!(
            balance + rent.saturating_sub(balance)
                - svm.get_balance(&recipient.pubkey()).unwrap_or(0),
            rent
        );
        let record = svm
            .get_account(&common::helper_address(
                currency,
                recipient_address,
                payer.pubkey(),
            ))
            .unwrap();
        assert_eq!(record.lamports, rent);
    }
}

/// How admission proves the commitment was recorded.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Evidence {
    /// A direct commitment record.
    Direct,
    /// A recorded aggregate root with a staged full-depth path.
    Root,
    /// Published leaves whose root is recorded, with a staged path.
    Leaves,
}
impl Evidence {
    /// The client's aggregate argument; `None` for direct commitments.
    fn aggregate(self) -> Option<&'static str> {
        match self {
            Evidence::Direct => None,
            Evidence::Root => Some("root"),
            Evidence::Leaves => Some("leaves"),
        }
    }
}

/// The client journey the scenario drives (the client's cleanup argument).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Journey {
    /// Mine one epoch and close each account with its own transaction.
    Independent,
    /// Close the direct journey's accounts in one atomic transaction.
    Atomic,
    /// The atomic close is refused unsigned; fall back to independent closes.
    Fallback,
    /// The finite caller starts and seeds the first epoch.
    EpochBootstrap,
    /// Replace an epoch whose starting hash expired early.
    EpochEarlyExpiry,
    /// Replace an epoch whose commit deadline passed unseeded.
    EpochDeadline,
    /// Independent cleanup under a mining budget.
    Budget,
    /// Atomic cleanup under a mining budget.
    BudgetAtomic,
    /// Deployment admission from trusted inputs, with no mining.
    Admission,
    /// Deployment admission of the offline-prepared creation instruction.
    PreparedAdmission,
    /// Mining from a deployment with no epoch yet.
    Cold,
    /// Proof steps land after the latest epoch's boundary moved.
    EpochBoundary,
    /// The worker command over two epochs, killed and resumed.
    Worker,
}
impl Journey {
    fn cleanup(self) -> &'static str {
        match self {
            Journey::Independent => "independent",
            Journey::Atomic => "atomic",
            Journey::Fallback => "fallback",
            Journey::EpochBootstrap => "epoch-bootstrap",
            Journey::EpochEarlyExpiry => "epoch-early-expiry",
            Journey::EpochDeadline => "epoch-deadline",
            Journey::Budget => "budget",
            Journey::BudgetAtomic => "budget-atomic",
            Journey::Admission => "admission",
            Journey::PreparedAdmission => "prepared-admission",
            Journey::Cold => "cold",
            Journey::EpochBoundary => "epoch-boundary",
            Journey::Worker => "worker",
        }
    }
    fn admission(self) -> bool {
        matches!(self, Journey::Admission | Journey::PreparedAdmission)
    }
    fn replacement(self) -> bool {
        matches!(self, Journey::EpochEarlyExpiry | Journey::EpochDeadline)
    }
    /// Journeys that only start and seed epochs through the finite caller.
    fn bootstrap(self) -> bool {
        self == Journey::EpochBootstrap || self.replacement()
    }
    /// Journeys whose bank starts with the pinned default installation.
    fn installed(self) -> bool {
        self.admission() || self == Journey::Worker
    }
    /// Journeys that start their own epochs.
    fn epochs(self) -> bool {
        self.bootstrap() || self == Journey::Cold || self == Journey::Worker
    }
}

/// One Kit client scenario against an owned bank: named values, not positional flags.
#[derive(Clone, Copy, Debug)]
struct Scenario {
    token: Token,
    authority: Authority,
    evidence: Evidence,
    journey: Journey,
    profile: &'static str,
}
impl Scenario {
    /// An untipped direct-commitment epoch with independent cleanup.
    fn new(token: Token) -> Self {
        Scenario {
            token,
            authority: Authority::Gift,
            evidence: Evidence::Direct,
            journey: Journey::Independent,
            profile: "example-local-profile",
        }
    }
    fn authority(self, authority: Authority) -> Self {
        Scenario { authority, ..self }
    }
    fn evidence(self, evidence: Evidence) -> Self {
        Scenario { evidence, ..self }
    }
    fn journey(self, journey: Journey) -> Self {
        Scenario { journey, ..self }
    }
    fn profile(self, profile: &'static str) -> Self {
        Scenario { profile, ..self }
    }
    fn paid(&self) -> bool {
        self.authority != Authority::Gift
    }
    fn run(self) {
        // Membership evidence and tip authority are exercised only by the
        // independent and budgeted mining journeys.
        assert!(
            matches!(self.journey, Journey::Independent | Journey::Budget)
                || (self.evidence == Evidence::Direct && self.authority == Authority::Gift),
            "{self:?} combines a journey with evidence or authority it does not exercise"
        );
        run_native_client_scenario(self);
    }
    /// The client phases, each run as its own process against the same bank.
    fn phases(&self) -> &'static [&'static str] {
        match self.journey {
            Journey::Worker => &["worker-setup", "worker-run"],
            Journey::Admission | Journey::PreparedAdmission => {
                &["admission-setup", "admission-controls"]
            }
            Journey::Cold => &[
                "cold-setup",
                "uncertain-cold-start",
                "cold-after-start",
                "uncertain-cold-seed",
                "cold-seeded",
                "upload",
                "uncertain-submit",
                "selection-controls",
                "verify-resume",
                "collect-only",
                "cleanup-controls",
                "uncertain-cleanup",
                "collect",
                "closed-restart",
            ],
            Journey::EpochDeadline => &[
                "epoch-setup",
                "epoch-no-sign",
                "uncertain-epoch-start",
                "epoch-after-start",
                "epoch-hash-controls",
                "uncertain-epoch-first-seed",
                "epoch-first-seeded",
                "uncertain-epoch-replace",
                "epoch-after-replace",
                "uncertain-epoch-seed",
                "epoch-finalized-read",
                "epoch-idempotent",
            ],
            Journey::EpochEarlyExpiry => &[
                "epoch-setup",
                "epoch-no-sign",
                "uncertain-epoch-start",
                "epoch-after-start",
                "epoch-hash-controls",
                "uncertain-epoch-replace",
                "epoch-after-replace",
                "uncertain-epoch-seed",
                "epoch-finalized-read",
                "epoch-idempotent",
            ],
            Journey::EpochBootstrap => &[
                "epoch-setup",
                "epoch-no-sign",
                "uncertain-epoch-start",
                "epoch-after-start",
                "epoch-hash-controls",
                "uncertain-epoch-seed",
                "epoch-finalized-read",
                "epoch-idempotent",
            ],
            Journey::EpochBoundary => &[
                "setup-commit",
                "upload",
                "boundary-retry",
                "uncertain-submit",
                "verify-resume",
                "collect",
                "closed-restart",
                "expired-new-worker",
            ],
            Journey::Atomic | Journey::Fallback | Journey::BudgetAtomic => &[
                "setup-commit",
                "upload",
                "uncertain-submit",
                "verify-resume",
                "collect-only",
                "cleanup-controls",
                "uncertain-cleanup",
                "collect",
                "closed-restart",
                "expired-new-worker",
            ],
            Journey::Independent | Journey::Budget => match (self.evidence, self.authority) {
                (Evidence::Root | Evidence::Leaves, _) => &[
                    "setup-commit",
                    "upload",
                    "uncertain-submit",
                    "verify-resume",
                    "uncertain-membership",
                    "membership-resume",
                    "uncertain-admit",
                    "admit-resume",
                    "uncertain-collect",
                    "collect",
                    "closed-restart",
                    "expired-new-worker",
                ],
                (Evidence::Direct, Authority::Pda) => &[
                    "setup-commit",
                    "upload",
                    "uncertain-submit",
                    "verify-resume",
                    "uncertain-admit",
                    "admit-resume",
                    "retire-prework",
                    "uncertain-collect",
                    "observed-route",
                    "collect",
                    "closed-restart",
                    "expired-new-worker",
                ],
                (Evidence::Direct, Authority::Key | Authority::Detached) => &[
                    "setup-commit",
                    "upload",
                    "uncertain-submit",
                    "verify-resume",
                    "uncertain-admit",
                    "admit-resume",
                    "uncertain-collect",
                    "observed-route",
                    "collect",
                    "closed-restart",
                    "expired-new-worker",
                ],
                (Evidence::Direct, Authority::Gift) => &[
                    "setup-commit",
                    "upload",
                    "uncertain-submit",
                    "verify-resume",
                    "collect",
                    "closed-restart",
                    "expired-new-worker",
                ],
            },
        }
    }
    /// Uncertain submissions that committed before their response was lost.
    fn lost_responses(&self) -> u64 {
        match self.journey {
            Journey::EpochDeadline => 4,
            Journey::EpochEarlyExpiry => 3,
            Journey::EpochBootstrap => 2,
            Journey::Cold => 4,
            Journey::EpochBoundary => 1,
            Journey::Atomic | Journey::Fallback | Journey::BudgetAtomic => 2,
            Journey::Admission | Journey::PreparedAdmission | Journey::Worker => 0,
            Journey::Independent | Journey::Budget => {
                if self.evidence != Evidence::Direct {
                    4
                } else if self.paid() {
                    3
                } else {
                    1
                }
            }
        }
    }
    /// Transactions a mining journey commits: shared setup and the full proof with its
    /// `advances` verifier transactions, plus staged membership, minus atomic cleanup's
    /// saving, plus a competitor's start.
    fn mining_transactions(&self, advances: u64) -> u64 {
        // Currency, epoch start and seed; commit, begin, five uploads, admit, collect and
        // three closes; close-tip when paid; a PDA's pre-work consent and its retirement.
        let base = match self.authority {
            Authority::Pda => 18,
            Authority::Key | Authority::Detached => 16,
            Authority::Gift => 15,
        } + advances;
        let membership = match self.evidence {
            Evidence::Direct => 0,
            Evidence::Root => 5,
            Evidence::Leaves => 3,
        };
        let cleanup_saving = match self.journey {
            Journey::Atomic | Journey::BudgetAtomic | Journey::Cold => 2,
            _ => 0,
        };
        let competitor = u64::from(self.journey == Journey::EpochBoundary);
        base + membership - cleanup_saving + competitor
    }
    /// Transactions a bootstrap journey commits: currency setup and its starts and seeds.
    fn bootstrap_transactions(&self) -> u64 {
        match self.journey {
            Journey::EpochDeadline => 5,
            Journey::EpochEarlyExpiry => 4,
            Journey::EpochBootstrap => 3,
            journey => unreachable!("{journey:?} is not a bootstrap journey"),
        }
    }
}

#[test]
fn real_kit_client_restarts_after_upload_and_uncertain_committed_submission() {
    Scenario::new(Token::Classic).run();
}
#[test]
fn real_kit_client_collects_token_extensions_rewards_after_restart() {
    Scenario::new(Token::Extensions).run();
}
#[test]
fn finite_paid_tip_classic_resumes_actual_admission_and_atomic_collection() {
    Scenario::new(Token::Classic)
        .authority(Authority::Key)
        .run();
}
#[test]
fn finite_paid_tip_extensions_resumes_actual_admission_and_atomic_collection() {
    Scenario::new(Token::Extensions)
        .authority(Authority::Key)
        .run();
}
#[test]
fn finite_paid_tip_classic_detached_real_signature_recovery() {
    Scenario::new(Token::Classic)
        .authority(Authority::Detached)
        .run();
}
#[test]
fn finite_paid_tip_extensions_detached_real_signature_recovery() {
    Scenario::new(Token::Extensions)
        .authority(Authority::Detached)
        .run();
}
#[test]
fn finite_pda_worker_classic_prework_and_paid_recovery() {
    Scenario::new(Token::Classic)
        .authority(Authority::Pda)
        .run();
}
#[test]
fn finite_pda_worker_extensions_prework_and_paid_recovery() {
    Scenario::new(Token::Extensions)
        .authority(Authority::Pda)
        .run();
}
#[test]
fn aggregate_root_classic_full_depth_recovery() {
    Scenario::new(Token::Classic).evidence(Evidence::Root).run();
}
#[test]
fn aggregate_root_extensions_full_depth_recovery() {
    Scenario::new(Token::Extensions)
        .evidence(Evidence::Root)
        .run();
}
#[test]
fn aggregate_leaves_classic_paid_self_recovery() {
    Scenario::new(Token::Classic)
        .evidence(Evidence::Leaves)
        .authority(Authority::Key)
        .run();
}
#[test]
fn aggregate_leaves_extensions_paid_self_recovery() {
    Scenario::new(Token::Extensions)
        .evidence(Evidence::Leaves)
        .authority(Authority::Key)
        .run();
}
#[test]
fn aggregate_root_classic_paid_detached_recovery() {
    Scenario::new(Token::Classic)
        .evidence(Evidence::Root)
        .authority(Authority::Detached)
        .run();
}
#[test]
fn aggregate_root_extensions_paid_detached_recovery() {
    Scenario::new(Token::Extensions)
        .evidence(Evidence::Root)
        .authority(Authority::Detached)
        .run();
}
#[test]
fn aggregate_leaves_classic_paid_pda_recovery() {
    Scenario::new(Token::Classic)
        .evidence(Evidence::Leaves)
        .authority(Authority::Pda)
        .run();
}
#[test]
fn aggregate_leaves_extensions_paid_pda_recovery() {
    Scenario::new(Token::Extensions)
        .evidence(Evidence::Leaves)
        .authority(Authority::Pda)
        .run();
}
#[test]
fn direct_cleanup_classic_atomic_lost_reply_recovery() {
    Scenario::new(Token::Classic).journey(Journey::Atomic).run();
}
#[test]
fn direct_cleanup_extensions_atomic_lost_reply_recovery() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Atomic)
        .run();
}
#[test]
fn direct_cleanup_classic_unsigned_refusal_keeps_independent_route() {
    Scenario::new(Token::Classic)
        .journey(Journey::Fallback)
        .run();
}
#[test]
fn direct_cleanup_extensions_unsigned_refusal_keeps_independent_route() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Fallback)
        .run();
}
// Finite caller controls, independent of all mining journeys.
#[test]
fn finite_epoch_bootstrap_classic_caller_recovery() {
    Scenario::new(Token::Classic)
        .journey(Journey::EpochBootstrap)
        .run();
}
#[test]
fn finite_epoch_bootstrap_extensions_caller_recovery() {
    Scenario::new(Token::Extensions)
        .journey(Journey::EpochBootstrap)
        .run();
}
// Replacement acceptance; the previous eight-phase results remain historical.
#[test]
fn finite_epoch_replacement_early_classic() {
    Scenario::new(Token::Classic)
        .journey(Journey::EpochEarlyExpiry)
        .run();
}
#[test]
fn finite_epoch_replacement_early_extensions() {
    Scenario::new(Token::Extensions)
        .journey(Journey::EpochEarlyExpiry)
        .run();
}
#[test]
fn finite_epoch_replacement_deadline_classic() {
    Scenario::new(Token::Classic)
        .journey(Journey::EpochDeadline)
        .run();
}
#[test]
fn finite_epoch_replacement_deadline_extensions() {
    Scenario::new(Token::Extensions)
        .journey(Journey::EpochDeadline)
        .run();
}
// Optional mining budget on full existing work/recovery.
#[test]
fn budgeted_native_direct_classic_recovery() {
    Scenario::new(Token::Classic).journey(Journey::Budget).run();
}
#[test]
fn budgeted_native_direct_extensions_recovery() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Budget)
        .run();
}
#[test]
fn budgeted_native_atomic_classic_recovery() {
    Scenario::new(Token::Classic)
        .journey(Journey::BudgetAtomic)
        .run();
}
#[test]
fn budgeted_native_atomic_extensions_recovery() {
    Scenario::new(Token::Extensions)
        .journey(Journey::BudgetAtomic)
        .run();
}
#[test]
fn budgeted_native_root_paid_classic_recovery() {
    Scenario::new(Token::Classic)
        .evidence(Evidence::Root)
        .authority(Authority::Detached)
        .journey(Journey::Budget)
        .run();
}
#[test]
fn budgeted_native_root_paid_extensions_recovery() {
    Scenario::new(Token::Extensions)
        .evidence(Evidence::Root)
        .authority(Authority::Detached)
        .journey(Journey::Budget)
        .run();
}
// One bank from no epoch through finite caller and full mining recovery.
#[test]
fn finite_deployment_admission_classic_inputs() {
    Scenario::new(Token::Classic)
        .journey(Journey::Admission)
        .run();
}
#[test]
fn finite_deployment_admission_extensions_inputs() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Admission)
        .run();
}
// The offline-prepared unsigned v3 instruction, signed only by the founder here,
// creates a currency that the unchanged deployment admission check accepts.
#[test]
fn prepared_deployment_admission_classic_inputs() {
    Scenario::new(Token::Classic)
        .journey(Journey::PreparedAdmission)
        .run();
}
#[test]
fn prepared_deployment_admission_extensions_inputs() {
    Scenario::new(Token::Extensions)
        .journey(Journey::PreparedAdmission)
        .run();
}
#[test]
fn finite_cold_mining_classic_recovery() {
    Scenario::new(Token::Classic).journey(Journey::Cold).run();
}
#[test]
fn finite_cold_mining_extensions_recovery() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Cold)
        .run();
}
// Signed proof bytes land in a finalized block only after the latest epoch's
// boundary moved. Their atomic check/advance prefix failure must not end the journey.
#[test]
fn epoch_boundary_prefix_failure_retries_classic() {
    Scenario::new(Token::Classic)
        .journey(Journey::EpochBoundary)
        .run();
}
// One worker command takes a fresh state root from cold start through two collected epochs
// over real-time HTTP JSON-RPC bridged to this owned bank, resuming after a SIGKILL in the
// middle of the first, a fee-cap refusal and a funds refusal, and continuing after a SIGTERM
// and a stop command that end its held native miner; preflight refusals sign nothing, and
// status totals match chain state.
#[test]
fn native_worker_classic_two_epochs_with_kill_and_resume() {
    Scenario::new(Token::Classic).journey(Journey::Worker).run();
}
#[test]
fn native_worker_extensions_two_epochs_with_kill_and_resume() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Worker)
        .run();
}
// The worker run over each named configuration profile (configs/<name>.json), so both named
// configurations create a currency and mine, kill, resume and collect on the program.
#[test]
fn native_worker_named_prrp_profile_two_epochs_with_kill_and_resume() {
    Scenario::new(Token::Classic)
        .journey(Journey::Worker)
        .profile("prrp-local")
        .run();
}
#[test]
fn native_worker_named_copper_profile_two_epochs_with_kill_and_resume() {
    Scenario::new(Token::Extensions)
        .journey(Journey::Worker)
        .profile("copper-local")
        .run();
}
fn run_native_client_scenario(scenario: Scenario) {
    let check_dirs = [
        "COREMINE_TEST_SBF_DIR",
        "COREMINE_TEST_IDL_DIR",
        "COREMINE_TEST_RESULT_DIR",
    ];
    if check_dirs
        .iter()
        .any(|name| std::env::var_os(name).is_some())
    {
        for name in check_dirs.into_iter().chain(["COREMINE_TEST_MINER_DIR"]) {
            let path =
                std::env::var_os(name).expect("all current-build test directories are required");
            assert!(
                std::path::Path::new(&path).is_absolute(),
                "{name} must be absolute"
            );
        }
    }
    println!(
        "{}",
        json!({"native_artifact_sha256":{
            "current_solana.so":common::sha256_hex(include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/solana.so"))),
            "current_coremine_token_gate.so":common::sha256_hex(include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/coremine_token_gate.so"))),
            "current_coremine_advance_proxy.so":common::sha256_hex(include_bytes!(concat!(env!("COREMINE_EMBEDDED_SBF_DIR"), "/coremine_advance_proxy.so")))
        }})
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let token_program = scenario.token.program();
    let journey = scenario.journey;
    let admission = journey.admission();
    let bootstrap = journey.bootstrap();
    // The worker command starts from a cold, admitted deployment and drives its own epoch.
    let worker = journey == Journey::Worker;
    let installed = journey.installed();
    let epochs = journey.epochs();
    let script = if worker {
        "tests/native_worker_svm.ts"
    } else {
        "tests/native_client_svm.ts"
    };
    static MINER_BUILD: std::sync::Once = std::sync::Once::new();
    if !bootstrap && !admission {
        MINER_BUILD.call_once(|| {
            let mut make = Command::new("make");
            make.args(["-s", "-C", "perp_miner"])
                .current_dir(root.parent().unwrap());
            if let Some(dir) = std::env::var_os("COREMINE_TEST_MINER_DIR") {
                assert!(
                    std::path::Path::new(&dir).is_absolute(),
                    "COREMINE_TEST_MINER_DIR must be absolute"
                );
                let mut build = std::ffi::OsString::from("BUILD=");
                build.push(dir);
                make.arg(build);
            }
            assert!(make.status().unwrap().success());
        });
    }
    let mut svm = LiteSVM::new();
    let installation_clock: Clock = svm.get_sysvar();
    if installed {
        assert_eq!(
            anchor_v2_testing::litesvm::MAINNET_DEFAULT_SLOT,
            ADMISSION_INSTALLATION_SLOT,
            "pinned cached default installation policy"
        );
        assert_eq!(
            installation_clock.slot, ADMISSION_INSTALLATION_SLOT,
            "pinned default installation slot"
        );
    }
    let payer = Keypair::new();
    let recipient = Keypair::new();
    let recipient_address = match scenario.authority {
        Authority::Gift | Authority::Key => payer.pubkey(),
        Authority::Detached => recipient.pubkey(),
        Authority::Pda => {
            anchor_lang::Address::find_program_address(&[b"tip-recipient"], &common::ADVANCE_PROXY)
                .0
        }
    };
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    if scenario.authority == Authority::Pda {
        svm.airdrop(&recipient_address, 5_000_000).unwrap();
    }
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
    if scenario.authority == Authority::Pda {
        svm.add_program(
            anchor_lang::Address::new_from_array([37; 32]),
            include_bytes!(concat!(
                env!("COREMINE_EMBEDDED_SBF_DIR"),
                "/coremine_advance_proxy.so"
            )),
        )
        .unwrap();
    }
    let mut clock: Clock = svm.get_sysvar();
    clock.slot = if installed {
        ADMISSION_INSTALLATION_SLOT
    } else {
        100
    };
    clock.unix_timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 120;
    svm.set_sysvar(&clock);
    let directory = std::env::temp_dir().join(format!(
        "coremine-kit-client-{}-{}",
        std::process::id(),
        payer.pubkey()
    ));
    std::fs::create_dir(&directory).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    if installed {
        use std::os::unix::fs::OpenOptionsExt;
        let trusted = native_admission_inputs(&svm, payer.pubkey(), token_program);
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(directory.join("trusted-deployment-inputs.json"))
            .unwrap();
        file.write_all(&serde_json::to_vec(&trusted).unwrap())
            .unwrap();
        file.sync_all().unwrap();
    }
    let mut statuses: HashMap<String, Value> = HashMap::new();
    let mut lose_next = false;
    let mut hold_next = false;
    let mut held: Option<(String, VersionedTransaction)> = None;
    let mut lost = 0;
    let mut committed = 0;
    // Committed verifier transactions, and the schedule the client planned for its actual proof.
    let mut verifier_transactions: u64 = 0;
    let mut planned_advances: Option<u64> = None;
    // Fees and net rent moved from the payer by every committed send, for exact reconciliation.
    let mut fee_lamports: u64 = 0;
    let mut rent_held_lamports: i128 = 0;
    let mut worker_committed: Option<u64> = None;
    let mut before_collection: Option<LiteSVM> = None;
    let mut before_prework: Option<LiteSVM> = None;
    let mut finalized_before_prework = false;
    let mut finalized_before_collection = false;
    let mut finalized_filter: Option<anchor_lang::Address> = None;
    let mut epoch_start_hash = None;
    let phases = scenario.phases();
    for &phase in phases {
        let mut command = Command::new("node");
        command
            .env("COREMINE_SOLANA_PROFILE", scenario.profile)
            .args(["--import", "tsx", script, phase])
            .arg(&directory)
            .arg(token_program.to_string())
            .arg(scenario.authority.mode())
            .arg(scenario.evidence.aggregate().unwrap_or("direct"))
            .arg(journey.cleanup())
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        let mut child = OwnedChild::spawn(&mut command).unwrap();
        let mut input = child.child.stdin.take().unwrap();
        let output = BufReader::new(child.child.stdout.take().unwrap());
        for line in output.lines() {
            let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let method = request["method"].as_str().unwrap();
            let params = &request["params"];
            let mut error = None;
            let result = match method {
                "testWallet" => json!({"bytes":payer.to_bytes().to_vec()}),
                "testRecipientWallet" => json!({"bytes":recipient.to_bytes().to_vec()}),
                "testCleanupRollback" => {
                    // Execute the deliberately wrong-refund bundle only in a
                    // genuine fork of this already-collected bank. The live
                    // journey remains available for its real recovery path.
                    let bytes = STANDARD.decode(params[0].as_str().unwrap()).unwrap();
                    assert!(bytes.len() <= 1232);
                    let transaction: VersionedTransaction = wincode::deserialize(&bytes).unwrap();
                    assert!(transaction.verify_and_hash_message().is_ok());
                    let mut bank = svm.clone();
                    let before_payer = bank.get_account(&payer.pubkey()).unwrap().lamports;
                    let before: Vec<_> = transaction
                        .message
                        .static_account_keys()
                        .iter()
                        .filter(|address| **address != payer.pubkey())
                        .map(|address| (*address, bank.get_account(address)))
                        .collect();
                    let failed = bank.send_transaction(transaction).unwrap_err();
                    let failure = serde_json::to_value(&failed.err).unwrap();
                    assert_eq!(
                        failure["InstructionError"][0], 5,
                        "second close must refuse after the first close was invoked"
                    );
                    for (address, account) in before {
                        assert_eq!(
                            bank.get_account(&address),
                            account,
                            "failed cleanup must restore account data, owners and rent"
                        );
                    }
                    assert_eq!(
                        before_payer - bank.get_account(&payer.pubkey()).unwrap().lamports,
                        failed.meta.fee
                    );
                    println!(
                        "{}",
                        json!({"cleanup_rollback":{"error":failure,"fee_lamports":failed.meta.fee,
                        "packet_bytes":bytes.len(),"compute_units":failed.meta.compute_units_consumed,
                        "all_nonpayer_accounts_unchanged":true,"payer_fee_only":true}})
                    );
                    json!({"err":failure,"logs":failed.meta.logs,"unitsConsumed":failed.meta.compute_units_consumed})
                }
                "testFinalizedBeforeWork" => {
                    finalized_before_prework = params[0].as_bool().unwrap();
                    assert!(before_prework.is_some());
                    json!(true)
                }
                "testFinalizedBeforeCollection" => {
                    finalized_before_collection = params[0].as_bool().unwrap();
                    finalized_filter = params[1]
                        .as_str()
                        .map(|value| anchor_lang::Address::from_str(value).unwrap());
                    assert!(before_collection.is_some());
                    json!(true)
                }
                "testLedger" => {
                    json!({"committed":committed,"feeLamports":fee_lamports,"rentHeldLamports":rent_held_lamports as i64})
                }
                "testDropNextSendResponse" => {
                    lose_next = true;
                    json!(true)
                }
                "testHoldNextSend" => {
                    // The next signed wire is acknowledged but stays in flight;
                    // rebroadcasts of the same signature remain undelivered.
                    assert!(held.is_none());
                    hold_next = true;
                    json!(true)
                }
                "testLandHeld" => {
                    // Deliver the in-flight wire into a finalized block now.
                    let (signature, transaction) = held.take().unwrap();
                    let before_payer = svm.get_account(&payer.pubkey()).unwrap().lamports;
                    let step = verifier_step(&transaction);
                    match svm.send_transaction(transaction) {
                        Ok(_) => {
                            committed += 1;
                            verifier_transactions += u64::from(step);
                            statuses.insert(signature,json!({"slot":clock.slot,"confirmations":null,"err":null,"status":{"Ok":null},"confirmationStatus":"finalized"}));
                            Value::Null
                        }
                        Err(failure) => {
                            assert_eq!(
                                before_payer - svm.get_account(&payer.pubkey()).unwrap().lamports,
                                failure.meta.fee,
                                "a finalized failure charges only its fee"
                            );
                            let err = serde_json::to_value(&failure.err).unwrap();
                            statuses.insert(signature,json!({"slot":clock.slot,"confirmations":null,"err":err,"status":{"Err":err},"confirmationStatus":"finalized"}));
                            err
                        }
                    }
                }
                "testWarp" => {
                    clock.unix_timestamp = params[0].as_i64().unwrap();
                    clock.slot += 1;
                    svm.set_sysvar(&clock);
                    let hashes = SlotHashes::new(&[(clock.slot - 1, [19u8; 32].into())]);
                    svm.set_sysvar(&hashes);
                    json!(true)
                }
                "testEpochHashes" => {
                    assert!(epochs);
                    let addresses: Value = serde_json::from_slice(
                        &std::fs::read(directory.join("addresses.json")).unwrap(),
                    )
                    .unwrap();
                    let epoch =
                        anchor_lang::Address::from_str(addresses["epoch"].as_str().unwrap())
                            .unwrap();
                    let account = svm.get_account(&epoch).unwrap();
                    let epoch =
                        bytemuck::pod_read_unaligned::<solana::NativeEpoch>(&account.data[8..]);
                    clock.slot += 1;
                    clock.unix_timestamp = i64::try_from(if params[0] == "deadline" {
                        epoch.commit_deadline
                    } else {
                        epoch.start_time + 1
                    })
                    .unwrap();
                    svm.set_sysvar(&clock);
                    // LiteSVM has no consensus block producer. Retain its actual
                    // starting-bank hash and rotate its real blockhash cache;
                    // only canonical block-history sysvar conditions are controlled.
                    let hash = epoch_start_hash.unwrap();
                    svm.expire_blockhash();
                    let entries = match params[0].as_str().unwrap() {
                        "missing" => vec![(epoch.start_slot.checked_sub(1).unwrap(), hash)],
                        "zero-equality" => vec![(epoch.start_slot, [0u8; 32].into())],
                        "empty" | "deadline" => vec![],
                        "expired" => vec![(clock.slot - 1, hash)],
                        "available" => vec![(epoch.start_slot, hash)],
                        other => panic!("unsupported epoch hash mode {other}"),
                    };
                    svm.set_sysvar(&SlotHashes::new(&entries));
                    json!({"startSlot":epoch.start_slot,"currentSlot":clock.slot,"timestamp":clock.unix_timestamp,
                        "oldestRetainedSlot":entries.iter().map(|(slot,_)|*slot).min(),
                        "startingBankHash":hash.to_string()})
                }
                "getGenesisHash" => {
                    json!(solana_keccak_hasher::Hash::new_from_array([7; 32]).to_string())
                }
                "getSlot" | "getBlockHeight" => json!(clock.slot),
                "getEpochInfo" => {
                    json!({"absoluteSlot":clock.slot,"blockHeight":clock.slot,"epoch":0,"slotIndex":clock.slot,"slotsInEpoch":432000,"transactionCount":committed})
                }
                "getLatestBlockhash" => {
                    json!({"context":{"slot":clock.slot},"value":{"blockhash":svm.latest_blockhash().to_string(),"lastValidBlockHeight":if worker {clock.slot+10_000} else {10_000}}})
                }
                "getFeeForMessage" | "getBalance" | "getMinimumBalanceForRentExemption" => {
                    // Match the actual finalized fork selected by account reads.
                    // Balance filtering is account-specific; fees/rent use that
                    // same snapshot when a finalized-fork control is active.
                    let finalized = params
                        .get(1)
                        .and_then(|value| value.get("commitment"))
                        .is_none_or(|value| value == "finalized");
                    let balance_address = if method == "getBalance" {
                        params[0]
                            .as_str()
                            .and_then(|value| anchor_lang::Address::from_str(value).ok())
                    } else {
                        None
                    };
                    let bank = if finalized && finalized_before_prework {
                        before_prework.as_ref().unwrap()
                    } else if finalized
                        && finalized_before_collection
                        && (method != "getBalance"
                            || finalized_filter
                                .is_none_or(|filter| Some(filter) == balance_address))
                    {
                        before_collection.as_ref().unwrap()
                    } else {
                        &svm
                    };
                    match native_bank_observation(bank, method, params) {
                        Ok(value) => value,
                        Err(failure) => {
                            error = Some(failure);
                            Value::Null
                        }
                    }
                }
                "getRecentPrioritizationFees" => json!([]),
                "getBlock" => {
                    json!({"blockhash":solana_keccak_hasher::Hash::new_from_array([19;32]).to_string(),"previousBlockhash":solana_keccak_hasher::Hash::new_from_array([18;32]).to_string(),"parentSlot":clock.slot-1,"blockTime":clock.unix_timestamp,"blockHeight":clock.slot})
                }
                "getMultipleAccounts" => {
                    let finalized = params[1]
                        .get("commitment")
                        .is_none_or(|value| value == "finalized");
                    let includes_filter = params[0].as_array().is_some_and(|addresses| {
                        finalized_filter.is_none_or(|filter| {
                            addresses.iter().any(|value| {
                                value
                                    .as_str()
                                    .and_then(|text| anchor_lang::Address::from_str(text).ok())
                                    == Some(filter)
                            })
                        })
                    });
                    // A filtered old-fork observation selects the WHOLE batch;
                    // never mix old and current account state under one context.
                    let bank = if finalized && finalized_before_prework {
                        before_prework.as_ref().unwrap()
                    } else if finalized && finalized_before_collection && includes_filter {
                        before_collection.as_ref().unwrap()
                    } else {
                        &svm
                    };
                    match native_bank_accounts(bank, params) {
                        Ok(value) => value,
                        Err(failure) => {
                            error = Some(failure);
                            Value::Null
                        }
                    }
                }
                "getAccountInfo" => {
                    let address =
                        anchor_lang::Address::from_str(params[0].as_str().unwrap()).unwrap();
                    // Genuine fork of the owned pre-collection bank; no forged
                    // program state and no outside provider/consensus claim.
                    let bank = if finalized_before_prework
                        && (params[1].get("commitment").is_none()
                            || params[1]["commitment"] == "finalized")
                    {
                        before_prework.as_ref().unwrap()
                    } else if finalized_before_collection
                        && (params[1].get("commitment").is_none()
                            || params[1]["commitment"] == "finalized")
                        && finalized_filter.is_none_or(|filter| filter == address)
                    {
                        before_collection.as_ref().unwrap()
                    } else {
                        &svm
                    };
                    let value=bank.get_account(&address).map(|a|json!({"data":[STANDARD.encode(&a.data),"base64"],"owner":a.owner.to_string(),"lamports":a.lamports,"executable":a.executable,"rentEpoch":0,"space":a.data.len()}));
                    let bank_clock: Clock = bank.get_sysvar();
                    if epochs
                        && params[1]
                            .get("minContextSlot")
                            .and_then(Value::as_u64)
                            .is_some_and(|minimum| bank_clock.slot < minimum)
                    {
                        error = Some(
                            json!({"code":-32016,"message":"Minimum context slot has not been reached",
                            "data":{"contextSlot":bank_clock.slot}}),
                        );
                        Value::Null
                    } else {
                        json!({"context":{"slot":bank_clock.slot},"value":value})
                    }
                }
                "getSignatureStatuses" => {
                    json!({"context":{"slot":clock.slot},"value":params[0].as_array().unwrap().iter().map(|s|statuses.get(s.as_str().unwrap()).cloned().unwrap_or(Value::Null)).collect::<Vec<_>>()})
                }
                "simulateTransaction" | "sendTransaction" => {
                    let bytes = STANDARD.decode(params[0].as_str().unwrap()).unwrap();
                    assert!(
                        bytes.len() <= 1232,
                        "actual Kit signed packet exceeds limit"
                    );
                    let tx: VersionedTransaction = wincode::deserialize(&bytes).unwrap();
                    // Authorize through the production instruction before the client's first begin.
                    // Wallet recipients sign directly; the PDA's controller uses invoke_signed.
                    {
                        let keys = tx.message.static_account_keys();
                        for instruction in tx.message.instructions() {
                            let data = &instruction.data;
                            let disc = solana::instruction::BeginNativeProof::DISCRIMINATOR;
                            if data.starts_with(disc) && instruction.accounts.len() > 4 {
                                let currency = keys[usize::from(instruction.accounts[1])];
                                let record = keys[usize::from(instruction.accounts[4])];
                                register_client_helper(
                                    &mut svm,
                                    &payer,
                                    &recipient,
                                    recipient_address,
                                    scenario.authority,
                                    currency,
                                );
                                assert_eq!(
                                    record,
                                    if recipient_address == payer.pubkey() {
                                        solana::ID
                                    } else {
                                        common::helper_address(
                                            currency,
                                            recipient_address,
                                            payer.pubkey(),
                                        )
                                    }
                                );
                            }
                        }
                    }
                    let signature = tx.signatures[0].to_string();
                    if method == "simulateTransaction" {
                        assert_eq!(params[1]["sigVerify"], false);
                        assert!(tx
                            .signatures
                            .iter()
                            .all(|signature| signature.as_ref() == [0u8; 64]));
                        assert!(tx.verify_and_hash_message().is_err());
                        assert!(svm.get_sigverify());
                        assert!(svm.clone().send_transaction(tx.clone()).is_err());
                        // Disable signature checks only in the isolated simulation
                        // bank. Broadcasts below retain real signature verification.
                        let simulation = svm.clone().with_sigverify(false);
                        match simulation.simulate_transaction(tx) {
                            Ok(meta) => {
                                json!({"context":{"slot":clock.slot},"value":{"err":null,"logs":meta.meta.logs,"unitsConsumed":meta.meta.compute_units_consumed,"returnData":null}})
                            }
                            Err(failure) => {
                                json!({"context":{"slot":clock.slot},"value":{"err":failure.err,"logs":failure.meta.logs,"unitsConsumed":failure.meta.compute_units_consumed}})
                            }
                        }
                    } else if statuses.contains_key(&signature)
                        || held
                            .as_ref()
                            .is_some_and(|(pending, _)| *pending == signature)
                    {
                        json!(signature)
                    } else if hold_next {
                        hold_next = false;
                        held = Some((signature.clone(), tx));
                        json!(signature)
                    } else {
                        assert!(tx
                            .message
                            .address_table_lookups()
                            .is_none_or(|lookups| lookups.is_empty()));
                        let writes: Vec<_> = tx
                            .message
                            .static_account_keys()
                            .iter()
                            .enumerate()
                            .filter(|(index, _)| {
                                tx.message.is_maybe_writable_with_reserved_addresses(
                                    *index,
                                    None::<&std::collections::HashSet<_>>,
                                )
                            })
                            .map(|(_, address)| address.to_string())
                            .collect();
                        let instruction_count = tx.message.instructions().len();
                        let before_payer = svm.get_account(&payer.pubkey()).unwrap().lamports;
                        let before_other: Vec<_> = writes
                            .iter()
                            .filter_map(|value| {
                                let address = anchor_lang::Address::from_str(value).unwrap();
                                (address != payer.pubkey()).then(|| {
                                    (
                                        address,
                                        svm.get_account(&address).map(|a| a.lamports).unwrap_or(0),
                                    )
                                })
                            })
                            .collect();
                        let data = tx.message.instructions().last().unwrap().data.as_slice();
                        let stage = if epochs
                            && data.starts_with(solana::instruction::StartEpoch::DISCRIMINATOR)
                        {
                            "epoch-start"
                        } else if epochs
                            && data.starts_with(solana::instruction::FixSeed::DISCRIMINATOR)
                        {
                            "epoch-seed"
                        } else if data
                            .starts_with(solana::instruction::AdmitNativeTip::DISCRIMINATOR)
                            || data
                                .starts_with(solana::instruction::AdmitNativePdaTip::DISCRIMINATOR)
                        {
                            "admit_native_tip"
                        } else if data
                            .starts_with(solana::instruction::AdmitNativeRootTip::DISCRIMINATOR)
                            || data.starts_with(
                                solana::instruction::AdmitNativePdaRootTip::DISCRIMINATOR,
                            )
                        {
                            "admit_native_root_tip"
                        } else if data
                            .starts_with(solana::instruction::RecordNativeLeaves::DISCRIMINATOR)
                        {
                            "record_native_leaves"
                        } else if data
                            .starts_with(solana::instruction::RecordNativeRoot::DISCRIMINATOR)
                        {
                            "record_native_root"
                        } else if data
                            .starts_with(solana::instruction::BeginNativeRootPath::DISCRIMINATOR)
                        {
                            "begin_native_root_path"
                        } else if data
                            .starts_with(solana::instruction::WriteNativeRootPath::DISCRIMINATOR)
                        {
                            "write_native_root_path"
                        } else if data
                            .starts_with(solana::instruction::CloseNativePdaWork::DISCRIMINATOR)
                        {
                            "close_native_pda_work"
                        } else if data
                            .starts_with(solana::instruction::CollectNativeTip::DISCRIMINATOR)
                        {
                            "collect_native_tip"
                        } else if data
                            .starts_with(solana::instruction::CloseNativeTip::DISCRIMINATOR)
                        {
                            "close_native_tip"
                        } else {
                            "other"
                        };
                        if data
                            .starts_with(solana::instruction::AuthorizeNativePdaWork::DISCRIMINATOR)
                        {
                            before_prework = Some(svm.clone());
                        }
                        if stage == "collect_native_tip" {
                            before_collection = Some(svm.clone());
                        }
                        let started_epoch = if epochs && stage == "epoch-start" {
                            Some(
                                tx.message.static_account_keys()[usize::from(
                                    tx.message.instructions().last().unwrap().accounts[2],
                                )],
                            )
                        } else {
                            None
                        };
                        let step = verifier_step(&tx);
                        match svm.send_transaction(tx) {
                            Ok(meta) => {
                                committed += 1;
                                verifier_transactions += u64::from(step);
                                if epochs && stage == "epoch-start" {
                                    epoch_start_hash = Some(svm.latest_blockhash());
                                }
                                let after_payer =
                                    svm.get_account(&payer.pubkey()).unwrap().lamports;
                                let mut other_delta = 0i128;
                                let account_deltas:Vec<_>=before_other.iter().map(|(address,before)|{
                                    let after=svm.get_account(address).map(|a|a.lamports).unwrap_or(0);
                                    other_delta+=i128::from(after)-i128::from(*before);
                                    json!({"address":address.to_string(),"before":before,"after":after})
                                }).collect();
                                assert_eq!(i128::from(before_payer)-i128::from(after_payer),i128::from(meta.fee)+other_delta,
                                    "actual payer debit equals fee plus net rent held by other writable accounts");
                                fee_lamports += meta.fee;
                                rent_held_lamports += other_delta;
                                if epochs && stage == "epoch-start" {
                                    let epoch_address = started_epoch.unwrap();
                                    assert!(before_other
                                        .iter()
                                        .any(|(address, lamports)| *address == epoch_address
                                            && *lamports == 0));
                                    let account = svm.get_account(&epoch_address).unwrap();
                                    let actual_rent =
                                        svm.minimum_balance_for_rent_exemption(account.data.len());
                                    assert_eq!(account.owner, solana::ID);
                                    assert_eq!(account.lamports, actual_rent);
                                    assert_eq!(other_delta, i128::from(actual_rent));
                                    println!(
                                        "{}",
                                        json!({"epoch_bootstrap_rent":{"token_program":token_program.to_string(),
                                        "epoch":epoch_address.to_string(),"epoch_account_bytes":account.data.len(),
                                        "rent_lamports":actual_rent,"fee_lamports":meta.fee,
                                        "payer_before":before_payer,"payer_after":after_payer}})
                                    );
                                }
                                if epochs && stage == "epoch-seed" {
                                    assert_eq!(other_delta, 0);
                                    let addresses: Value = serde_json::from_slice(
                                        &std::fs::read(directory.join("addresses.json")).unwrap(),
                                    )
                                    .unwrap();
                                    let epoch_address = anchor_lang::Address::from_str(
                                        addresses["epoch"].as_str().unwrap(),
                                    )
                                    .unwrap();
                                    let currency_address = anchor_lang::Address::from_str(
                                        addresses["currency"].as_str().unwrap(),
                                    )
                                    .unwrap();
                                    let epoch = bytemuck::pod_read_unaligned::<solana::NativeEpoch>(
                                        &svm.get_account(&epoch_address).unwrap().data[8..],
                                    );
                                    let currency =
                                        bytemuck::pod_read_unaligned::<solana::NativeCurrency>(
                                            &svm.get_account(&currency_address).unwrap().data[8..],
                                        );
                                    let mut number = [0u8; 32];
                                    number[24..].copy_from_slice(&epoch.number.to_be_bytes());
                                    let hash = epoch_start_hash.unwrap().to_bytes();
                                    let expected = solana_keccak_hasher::hashv(&[
                                        b"Coremine-solana-seed-v1",
                                        &currency.genesis,
                                        solana::ID.as_ref(),
                                        currency_address.as_ref(),
                                        &number,
                                        &epoch.previous_seed,
                                        &epoch.previous_digest,
                                        &hash,
                                    ])
                                    .to_bytes();
                                    assert_eq!(epoch.seed,expected,"actual handler seed binds exact starting-bank hash and native domain");
                                    assert_eq!(
                                        currency.seeded_count,
                                        if journey == Journey::EpochDeadline || worker {
                                            epoch.number
                                        } else {
                                            1
                                        }
                                    );
                                    assert_eq!(epoch.currency, currency_address);
                                    println!(
                                        "{}",
                                        json!({"epoch_bootstrap_seed":{"token_program":token_program.to_string(),
                                        "epoch":epoch_address.to_string(),"actual_seed":epoch.seed,"starting_bank_hash":hash,
                                        "slot":clock.slot,"fee_lamports":meta.fee,"payer_before":before_payer,"payer_after":after_payer}})
                                    );
                                }
                                statuses.insert(signature.clone(),json!({"slot":clock.slot,"confirmations":null,"err":null,"status":{"Ok":null},"confirmationStatus":"finalized"}));
                                println!(
                                    "{}",
                                    json!({"kit_transaction":{"index":committed,"paid_client":scenario.paid(),"detached":scenario.authority == Authority::Detached,"token_program":token_program.to_string(),
                                        "stage":stage,"pda_worker":scenario.authority == Authority::Pda,"aggregate_mode":scenario.evidence.aggregate(),"cleanup_mode":journey.cleanup(),"payer":payer.pubkey().to_string(),"payer_before":before_payer,"payer_after":after_payer,
                                        "other_lamports_delta":other_delta,"account_lamport_deltas":account_deltas,"compute_units":meta.compute_units_consumed,"fee_lamports":meta.fee,"packet_bytes":bytes.len(),"loaded_account_bytes":meta.loaded_accounts_data_size,"writable_accounts":writes,"instruction_count":instruction_count}})
                                );
                                if lose_next {
                                    lose_next = false;
                                    lost += 1;
                                    error = Some(
                                        json!({"code":-32005,"message":"test transport response lost after actual SVM commitment"}),
                                    );
                                }
                                json!(signature)
                            }
                            Err(failure) => {
                                error = Some(
                                    json!({"code":-32002,"message":"SVM transaction refused","data":{"err":failure.err,"logs":failure.meta.logs}}),
                                );
                                Value::Null
                            }
                        }
                    }
                }
                "testResult" => {
                    assert_eq!(params[0]["phase"], phase);
                    if let Some(planned) = params[0]["plannedAdvances"].as_u64() {
                        assert!(
                            planned_advances.is_none_or(|reported| reported == planned),
                            "one actual proof has one verifier schedule"
                        );
                        planned_advances = Some(planned);
                    }
                    if worker && phase == "worker-run" {
                        worker_committed = Some(params[0]["result"]["committed"].as_u64().unwrap());
                    }
                    if admission {
                        println!("{}", json!({"admission_result":params[0]}));
                    }
                    json!(true)
                }
                _ => panic!("unsupported client method {method}"),
            };
            let response = if let Some(error) = error {
                json!({"jsonrpc":"2.0","id":request["id"],"error":error})
            } else {
                json!({"jsonrpc":"2.0","id":request["id"],"result":result})
            };
            writeln!(input, "{response}").unwrap();
            input.flush().unwrap();
        }
        let status = child.child.wait().unwrap();
        if phase.starts_with("uncertain-") {
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(
                status.signal(),
                Some(9),
                "forced crash after actual commitment must be retained"
            );
        } else {
            assert!(status.success(), "client phase {phase} failed");
        }
        if epochs && (phase == "epoch-after-start" || phase == "epoch-after-replace") {
            before_collection = Some(svm.clone());
        }
    }
    if admission {
        assert_eq!(lost, scenario.lost_responses());
        assert_eq!(
            committed, 1,
            "only genuine currency creation; no epoch/miner/proof transaction"
        );
        std::fs::remove_dir_all(&directory).unwrap();
        return;
    }
    if worker {
        assert_eq!(lost, scenario.lost_responses());
        assert!(held.is_none());
        // Currency creation, then exactly one transaction per worker journal action (the first
        // epoch's start and seed, then per epoch its commitment, begin, uploads, the planned
        // verifier steps and admission, collection and one atomic cleanup); refused preflights,
        // the kill and resume add none.
        assert_eq!(
            committed,
            1 + worker_committed.unwrap(),
            "only currency creation and the worker's journal actions commit"
        );
        std::fs::remove_dir_all(&directory).unwrap();
        return;
    }
    if bootstrap {
        assert_eq!(
            lost,
            scenario.lost_responses(),
            "actual finite caller operations committed before killed lost responses"
        );
        assert_eq!(
            committed,
            scenario.bootstrap_transactions(),
            "only currency setup and finite API start/seed operations commit"
        );
        std::fs::remove_dir_all(&directory).unwrap();
        return;
    }
    assert_eq!(
        lost,
        scenario.lost_responses(),
        "each uncertain submission actually committed before response loss"
    );
    assert!(held.is_none(), "every in-flight wire was delivered");
    let planned =
        planned_advances.expect("collection reports the verifier schedule of its actual proof");
    assert_eq!(
        verifier_transactions, planned,
        "each committed verifier transaction is one planned step of the actual proof"
    );
    assert_eq!(committed,scenario.mining_transactions(planned),"shared setup and the original full proof remain included; cleanup changes only its send count");
    std::fs::remove_dir_all(&directory).unwrap();
}
