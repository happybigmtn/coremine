//! The actual Kit client sends signed wire transactions to a persistent local
//! SVM. This is an IPC test transport, not a claim about public RPC or latency.
use anchor_lang::{Discriminator, Id};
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
fn real_kit_client_restarts_after_upload_and_uncertain_committed_submission() {
    run_native_client(anchor_spl::token::Token::id(), false, false);
}
#[test]
fn real_kit_client_collects_token_extensions_rewards_after_restart() {
    run_native_client(anchor_spl::token_2022::Token2022::id(), false, false);
}
#[test]
fn finite_paid_tip_classic_resumes_actual_admission_and_atomic_collection() {
    run_native_client(anchor_spl::token::Token::id(), true, false);
}
#[test]
fn finite_paid_tip_extensions_resumes_actual_admission_and_atomic_collection() {
    run_native_client(anchor_spl::token_2022::Token2022::id(), true, false);
}
#[test]
fn finite_paid_tip_classic_detached_real_signature_recovery() {
    run_native_client(anchor_spl::token::Token::id(), true, true);
}
#[test]
fn finite_paid_tip_extensions_detached_real_signature_recovery() {
    run_native_client(anchor_spl::token_2022::Token2022::id(), true, true);
}
#[test]
fn finite_pda_worker_classic_prework_and_paid_recovery() {
    run_native_client_mode(anchor_spl::token::Token::id(), true, false, true);
}
#[test]
fn finite_pda_worker_extensions_prework_and_paid_recovery() {
    run_native_client_mode(anchor_spl::token_2022::Token2022::id(), true, false, true);
}
fn run_native_client(token_program: anchor_lang::Address, paid: bool, detached: bool) {
    run_native_client_mode(token_program, paid, detached, false);
}
fn run_native_client_mode(
    token_program: anchor_lang::Address,
    paid: bool,
    detached: bool,
    pda: bool,
) {
    run_native_client_aggregate(token_program,paid,detached,pda,None);
}
#[test]
fn aggregate_root_classic_full_depth_recovery() {
    run_native_client_aggregate(anchor_spl::token::Token::id(),false,false,false,Some("root"));
}
#[test]
fn aggregate_root_extensions_full_depth_recovery() {
    run_native_client_aggregate(anchor_spl::token_2022::Token2022::id(),false,false,false,Some("root"));
}
#[test]
fn aggregate_leaves_classic_paid_self_recovery() {
    run_native_client_aggregate(anchor_spl::token::Token::id(),true,false,false,Some("leaves"));
}
#[test]
fn aggregate_leaves_extensions_paid_self_recovery() {
    run_native_client_aggregate(anchor_spl::token_2022::Token2022::id(),true,false,false,Some("leaves"));
}
#[test]
fn aggregate_root_classic_paid_detached_recovery() {
    run_native_client_aggregate(anchor_spl::token::Token::id(),true,true,false,Some("root"));
}
#[test]
fn aggregate_root_extensions_paid_detached_recovery() {
    run_native_client_aggregate(anchor_spl::token_2022::Token2022::id(),true,true,false,Some("root"));
}
#[test]
fn aggregate_leaves_classic_paid_pda_recovery() {
    run_native_client_aggregate(anchor_spl::token::Token::id(),true,false,true,Some("leaves"));
}
#[test]
fn aggregate_leaves_extensions_paid_pda_recovery() {
    run_native_client_aggregate(anchor_spl::token_2022::Token2022::id(),true,false,true,Some("leaves"));
}
fn run_native_client_aggregate(token_program:anchor_lang::Address,paid:bool,detached:bool,pda:bool,aggregate:Option<&str>) {
    run_native_client_cleanup(token_program, paid, detached, pda, aggregate, "independent");
}
// SOURCE-ONLY candidate: these four new equivalent-workload controls are UNRUN.
#[test]
fn direct_cleanup_classic_atomic_lost_reply_recovery() {
    run_native_client_cleanup(anchor_spl::token::Token::id(), false, false, false, None, "atomic");
}
#[test]
fn direct_cleanup_extensions_atomic_lost_reply_recovery() {
    run_native_client_cleanup(anchor_spl::token_2022::Token2022::id(), false, false, false, None, "atomic");
}
#[test]
fn direct_cleanup_classic_unsigned_refusal_keeps_independent_route() {
    run_native_client_cleanup(anchor_spl::token::Token::id(), false, false, false, None, "fallback");
}
#[test]
fn direct_cleanup_extensions_unsigned_refusal_keeps_independent_route() {
    run_native_client_cleanup(anchor_spl::token_2022::Token2022::id(), false, false, false, None, "fallback");
}
fn run_native_client_cleanup(token_program:anchor_lang::Address,paid:bool,detached:bool,pda:bool,
    aggregate:Option<&str>, cleanup:&str) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    static MINER_BUILD: std::sync::Once = std::sync::Once::new();
    MINER_BUILD.call_once(|| {
        assert!(Command::new("make")
            .args(["-s", "-C", "perp_miner"])
            .current_dir(root.parent().unwrap())
            .status()
            .unwrap()
            .success());
    });
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    let recipient = Keypair::new();
    svm.airdrop(&payer.pubkey(), 10_000_000_000).unwrap();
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
    if pda {
        svm.add_program(
            anchor_lang::Address::new_from_array([37; 32]),
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
    }
    let mut clock: Clock = svm.get_sysvar();
    clock.slot = 100;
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
    let mut statuses: HashMap<String, Value> = HashMap::new();
    let mut lose_next = false;
    let mut lost = 0;
    let mut committed = 0;
    let mut before_collection: Option<LiteSVM> = None;
    let mut before_prework: Option<LiteSVM> = None;
    let mut finalized_before_prework = false;
    let mut finalized_before_collection = false;
    let mut finalized_filter: Option<anchor_lang::Address> = None;
    let phases: &[&str] = if cleanup != "independent" {
        &["setup-commit", "upload", "uncertain-submit", "verify-resume", "collect-only",
          "cleanup-controls", "uncertain-cleanup", "collect", "closed-restart", "expired-new-worker"]
    } else if aggregate.is_some() {
        &["setup-commit","upload","uncertain-submit","verify-resume","uncertain-membership","membership-resume",
          "uncertain-admit","admit-resume","uncertain-collect","collect","closed-restart","expired-new-worker"]
    } else if pda {
        &[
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
        ]
    } else if paid {
        &[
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
        ]
    } else {
        &[
            "setup-commit",
            "upload",
            "uncertain-submit",
            "verify-resume",
            "collect",
            "closed-restart",
            "expired-new-worker",
        ]
    };
    for &phase in phases {
        let mut child = Command::new("node")
            .args(["--import", "tsx", "tests/native_client_svm.ts", phase])
            .arg(&directory)
            .arg(token_program.to_string())
            .arg(if pda {
                "pda"
            } else if detached {
                "detached"
            } else if paid {
                "paid"
            } else {
                "direct"
            })
            .arg(aggregate.unwrap_or("direct"))
            .arg(cleanup)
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
                    let before: Vec<_> = transaction.message.static_account_keys().iter()
                        .filter(|address| **address != payer.pubkey())
                        .map(|address| (*address, bank.get_account(address))).collect();
                    let failed = bank.send_transaction(transaction).unwrap_err();
                    let failure = serde_json::to_value(&failed.err).unwrap();
                    assert_eq!(failure["InstructionError"][0], 5,
                        "second close must refuse after the first close was invoked");
                    for (address, account) in before {
                        assert_eq!(bank.get_account(&address), account,
                            "failed cleanup must restore account data, owners and rent");
                    }
                    assert_eq!(before_payer - bank.get_account(&payer.pubkey()).unwrap().lamports, failed.meta.fee);
                    println!("{}", json!({"cleanup_rollback":{"error":failure,"fee_lamports":failed.meta.fee,
                        "packet_bytes":bytes.len(),"compute_units":failed.meta.compute_units_consumed,
                        "all_nonpayer_accounts_unchanged":true,"payer_fee_only":true}}));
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
                        let stage = if data
                            .starts_with(solana::instruction::AdmitNativeTip::DISCRIMINATOR)
                            || data
                                .starts_with(solana::instruction::AdmitNativePdaTip::DISCRIMINATOR)
                        {
                            "admit_native_tip"
                        } else if data.starts_with(solana::instruction::AdmitNativeRootTip::DISCRIMINATOR)
                            || data.starts_with(solana::instruction::AdmitNativePdaRootTip::DISCRIMINATOR) {
                            "admit_native_root_tip"
                        } else if data.starts_with(solana::instruction::RecordNativeLeaves::DISCRIMINATOR) {
                            "record_native_leaves"
                        } else if data.starts_with(solana::instruction::RecordNativeRoot::DISCRIMINATOR) {
                            "record_native_root"
                        } else if data.starts_with(solana::instruction::BeginNativeRootPath::DISCRIMINATOR) {
                            "begin_native_root_path"
                        } else if data.starts_with(solana::instruction::WriteNativeRootPath::DISCRIMINATOR) {
                            "write_native_root_path"
                        } else if data.starts_with(solana::instruction::CloseNativePdaWork::DISCRIMINATOR) {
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
                        match svm.send_transaction(tx) {
                            Ok(meta) => {
                                committed += 1;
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
                                statuses.insert(signature.clone(),json!({"slot":clock.slot,"confirmations":null,"err":null,"status":{"Ok":null},"confirmationStatus":"finalized"}));
                                println!(
                                    "{}",
                                    json!({"kit_transaction":{"index":committed,"paid_client":paid,"detached":detached,"token_program":token_program.to_string(),
                                        "stage":stage,"pda_worker":pda,"aggregate_mode":aggregate,"cleanup_mode":cleanup,"payer":payer.pubkey().to_string(),"payer_before":before_payer,"payer_after":after_payer,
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
        if cleanup != "independent" {2} else if aggregate.is_some(){4}else if paid { 3 } else { 1 },
        "each uncertain submission actually committed before response loss"
    );
    let extra=aggregate.map(|kind|2+if kind=="root"{3}else{1}).unwrap_or(0);
    let cleanup_saving = if cleanup == "atomic" {2} else {0};
    assert_eq!(committed,(if pda {107} else if paid {105} else {104})+extra-cleanup_saving,"shared setup and the original full proof remain included; cleanup changes only its send count");
    std::fs::remove_dir_all(&directory).unwrap();
}
