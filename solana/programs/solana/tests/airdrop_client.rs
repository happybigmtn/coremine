//! The actual Kit client sends signed wire transactions to a persistent local
//! SVM. This is an IPC test transport, not a claim about public RPC or latency.
use anchor_lang::Id;
use anchor_v2_testing::{litesvm::LiteSVM, Keypair, Signer, VersionedTransaction};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use solana_clock::Clock;
use solana_slot_hashes::SlotHashes;
use std::{
    collections::HashMap,
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    str::FromStr,
};

#[test]
fn durable_v3_airdrop_classic_recovers_lost_upload_and_claim() {
    run_airdrop_client(anchor_spl::token::Token::id(), false);
}
#[test]
fn durable_v3_airdrop_token_extensions_recovers_lost_upload_and_claim() {
    run_airdrop_client(anchor_spl::token_2022::Token2022::id(), false);
}
#[test]
fn durable_v3_airdrop_classic_requires_finalized_era_before_terminal_expiry() {
    run_airdrop_client(anchor_spl::token::Token::id(), true);
}
#[test]
fn durable_v3_airdrop_extensions_requires_finalized_era_before_terminal_expiry() {
    run_airdrop_client(anchor_spl::token_2022::Token2022::id(), true);
}
fn run_airdrop_client(token_program: anchor_lang::Address, expiry_only: bool) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    let sponsor = Keypair::new();
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
    svm.airdrop(&sponsor.pubkey(), 10_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    let mut clock: Clock = svm.get_sysvar();
    clock.slot = 100;
    clock.unix_timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
        - 120;
    svm.set_sysvar(&clock);
    let directory = std::env::temp_dir().join(format!(
        "coremine-kit-airdrop-{}-{}",
        std::process::id(),
        payer.pubkey()
    ));
    std::fs::create_dir(&directory).unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700)).unwrap();
    let mut statuses: HashMap<String, Value> = HashMap::new();
    let mut lose_next = false;
    let mut lost = 0;
    let mut committed = 0;
    let mut finalized_snapshot: Option<LiteSVM> = None;
    let phases = if expiry_only {
        vec!["setup", "external-era"]
    } else {
        vec![
            "setup",
            "begin",
            "upload",
            "uncertain-upload",
            "resume",
            "uncertain-claim",
            "external-receipt",
            "external-final",
            "claim-resume",
            "closed-restart",
            "recreated-proof",
        ]
    };
    for phase in phases {
        if phase == "uncertain-claim" {
            finalized_snapshot = Some(svm.clone());
        }
        // Keep the deliberately withheld historical cleanup wire live across
        // the next phase, as real recent blockhashes remain valid for many slots.
        if phase != "external-final" {
            svm.expire_blockhash();
        }
        clock.slot += 1;
        svm.set_sysvar(&clock);
        let mut child = Command::new("node")
            .args(["--import", "tsx", "tests/airdrop_client_svm.ts", phase])
            .arg(&directory)
            .arg(token_program.to_string())
            .current_dir(&root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        for line in output.lines() {
            let request: Value = serde_json::from_str(&line.unwrap()).unwrap();
            let method = request["method"].as_str().unwrap();
            let params = &request["params"];
            let mut error = None;
            let result = match method {
                "testWallet" => json!({"bytes":payer.to_bytes().to_vec()}),
                "testSponsorWallet" => json!({"bytes":sponsor.to_bytes().to_vec()}),
                "testFinalizedSnapshot" => {
                    finalized_snapshot = Some(svm.clone());
                    json!(true)
                }
                "testFinalizeCurrent" => {
                    finalized_snapshot = None;
                    json!(true)
                }
                "testDropNextSendResponse" => {
                    lose_next = true;
                    json!(true)
                }
                "testWarp" => {
                    clock.unix_timestamp = params[0].as_i64().unwrap();
                    clock.slot += 1;
                    svm.set_sysvar(&clock);
                    let hashes = SlotHashes::new(&[(clock.slot - 1, [19u8; 32].into())]);
                    svm.set_sysvar(&hashes);
                    json!(true)
                }
                "getGenesisHash" => {
                    json!(solana_keccak_hasher::Hash::new_from_array([7; 32]).to_string())
                }
                "getSlot" | "getBlockHeight" => json!(clock.slot),
                "getEpochInfo" => {
                    json!({"absoluteSlot":clock.slot,"blockHeight":clock.slot,"epoch":0,"slotIndex":clock.slot,"slotsInEpoch":432000,"transactionCount":committed})
                }
                "getLatestBlockhash" => {
                    json!({"context":{"slot":clock.slot},"value":{"blockhash":svm.latest_blockhash().to_string(),"lastValidBlockHeight":10000}})
                }
                "getRecentPrioritizationFees" => json!([]),
                "getBlock" => {
                    json!({"blockhash":solana_keccak_hasher::Hash::new_from_array([19;32]).to_string(),"previousBlockhash":solana_keccak_hasher::Hash::new_from_array([18;32]).to_string(),"parentSlot":clock.slot-1,"blockTime":clock.unix_timestamp,"blockHeight":clock.slot})
                }
                "getAccountInfo" => {
                    let address =
                        anchor_lang::Address::from_str(params[0].as_str().unwrap()).unwrap();
                    let bank =
                        if params[1]["commitment"].as_str().unwrap_or("finalized") == "finalized" {
                            finalized_snapshot.as_ref().unwrap_or(&svm)
                        } else {
                            &svm
                        };
                    let bank_clock: Clock = bank.get_sysvar();
                    if let Some(minimum) = params[1]["minContextSlot"].as_u64() {
                        assert!(
                            bank_clock.slot >= minimum,
                            "test bank must respect the durable read fence"
                        );
                    }
                    let value=bank.get_account(&address).map(|a|json!({"data":[STANDARD.encode(&a.data),"base64"],"owner":a.owner.to_string(),"lamports":a.lamports,"executable":a.executable,"rentEpoch":0,"space":a.data.len()}));
                    json!({"context":{"slot":bank_clock.slot},"value":value})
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
                    } else if statuses.contains_key(&signature) {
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
                        let addresses = tx.message.static_account_keys().to_vec();
                        let before: Vec<_> = addresses.iter().map(|a| svm.get_account(a)).collect();
                        match svm.send_transaction(tx) {
                            Ok(meta) => {
                                committed += 1;
                                statuses.insert(signature.clone(),json!({"slot":clock.slot,"confirmations":null,"err":null,"status":{"Ok":null},"confirmationStatus":"finalized"}));
                                let after: Vec<_> =
                                    addresses.iter().map(|a| svm.get_account(a)).collect();
                                let rent_created: u64 = before
                                    .iter()
                                    .zip(&after)
                                    .filter_map(|(a, b)| {
                                        if a.is_none() {
                                            b.as_ref().map(|a| a.lamports)
                                        } else {
                                            None
                                        }
                                    })
                                    .sum();
                                let rent_closed: u64 = before
                                    .iter()
                                    .zip(&after)
                                    .filter_map(|(a, b)| {
                                        if b.is_none() {
                                            a.as_ref().map(|a| a.lamports)
                                        } else {
                                            None
                                        }
                                    })
                                    .sum();
                                println!(
                                    "{}",
                                    json!({"airdrop_client_transaction":{"index":committed,"compute_units":meta.compute_units_consumed,"fee_lamports":meta.fee,"packet_bytes":bytes.len(),"loaded_account_bytes":meta.loaded_accounts_data_size,"writable_accounts":writes,"instruction_count":instruction_count,"phase":phase,"token_program":token_program.to_string(),"created_rent_lamports":rent_created,"closed_rent_lamports":rent_closed,"account_count":addresses.len(),"payer_before":before[0].as_ref().map(|a|a.lamports),"payer_after":after[0].as_ref().map(|a|a.lamports)}})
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
        let status = child.wait().unwrap();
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
    }
    assert_eq!(
        lost,
        if expiry_only { 0 } else { 2 },
        "committed response losses are fixed"
    );
    assert_eq!(
        committed,
        if expiry_only { 7 } else { 10 },
        "fixed actual setup/epoch or claim/closure transactions; no repeated upload or benefit"
    );
    let receipts: Vec<_> = svm.get_account(&payer.pubkey()).into_iter().collect();
    assert_eq!(receipts.len(), 1);
    std::fs::remove_dir_all(&directory).unwrap();
}
