//! Genuine upgradeable-loader ELF admission, with an explicitly preloaded buffer.
//! This qualifies the loader policy, not buffer upload networking or program ownership.
use anchor_v2_testing::{
    litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction,
};
use serde_json::json;
use solana_loader_v3_interface::{
    instruction::deploy_with_max_program_len, state::UpgradeableLoaderState,
};

#[test]
fn actual_upgradeable_loader_accepts_observed_v2_policy_and_refuses_v3_only_policy() {
    for (label, program_bytes) in [
        (
            "mine",
            include_bytes!("../../../target/deploy/solana.so").as_slice(),
        ),
        (
            "token_gate",
            include_bytes!("../../../target/deploy/coremine_token_gate.so").as_slice(),
        ),
    ] {
        for disable_old_deployments in [false, true] {
            let payer = Keypair::new();
            let program = Keypair::new();
            let buffer = Keypair::new();
            let mut features = LiteSVM::mainnet_feature_set();
            assert!(
                features.is_active(&agave_feature_set::enable_sbpf_v2_deployment_and_execution::ID)
            );
            assert!(
                features.is_active(&agave_feature_set::enable_sbpf_v3_deployment_and_execution::ID)
            );
            assert!(!features.is_active(&agave_feature_set::disable_sbpf_v0_v1_v2_deployment::ID));
            if disable_old_deployments {
                features.activate(&agave_feature_set::disable_sbpf_v0_v1_v2_deployment::ID, 0);
            }
            let mut svm = LiteSVM::new().with_feature_set(features).with_builtins();
            svm.airdrop(&payer.pubkey(), 20_000_000_000).unwrap();
            // Buffer preparation is a test fixture. The final deploy instruction is
            // executed by the real pinned upgradeable loader, never add_program.
            let mut data = wincode::serialize(&UpgradeableLoaderState::Buffer {
                authority_address: Some(payer.pubkey()),
            })
            .unwrap();
            assert_eq!(
                data.len(),
                UpgradeableLoaderState::size_of_buffer_metadata()
            );
            data.extend_from_slice(program_bytes);
            let mut account = svm.get_account(&payer.pubkey()).unwrap();
            account.owner = solana_sdk_ids::bpf_loader_upgradeable::id();
            account.data = data;
            account.lamports = svm.minimum_balance_for_rent_exemption(account.data.len());
            svm.set_account(buffer.pubkey(), account).unwrap();
            let mut instructions = vec![
                solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                    1_400_000,
                ),
            ];
            instructions.extend(
                deploy_with_max_program_len(
                    &payer.pubkey(),
                    &program.pubkey(),
                    &buffer.pubkey(),
                    &payer.pubkey(),
                    svm.minimum_balance_for_rent_exemption(
                        UpgradeableLoaderState::size_of_program(),
                    ),
                    program_bytes.len(),
                    true,
                )
                .unwrap(),
            );
            let message = Message::new_with_blockhash(
                &instructions,
                Some(&payer.pubkey()),
                &svm.latest_blockhash(),
            );
            let transaction = VersionedTransaction::try_new(
                VersionedMessage::Legacy(message),
                &[&payer, &program],
            )
            .unwrap();
            let packet_bytes = wincode::serialize(&transaction).unwrap().len();
            assert!(packet_bytes <= 1232);
            let result = svm.send_transaction(transaction);
            if disable_old_deployments {
                let error = format!("{:?}", result.unwrap_err());
                assert!(error.contains("InvalidAccountData"), "{error}");
                assert!(svm.get_account(&program.pubkey()).is_none());
                println!(
                    "{}",
                    json!({"loader_refused_v2_under_explicit_future_v3_only_policy":error,
                "packet_bytes":packet_bytes,"feature_is_not_observed_active_on_target_clusters":true})
                );
            } else {
                let measured = result.unwrap();
                let account = svm.get_account(&program.pubkey()).unwrap();
                assert!(account.executable);
                assert_eq!(account.owner, solana_sdk_ids::bpf_loader_upgradeable::id());
                println!(
                    "{}",
                    json!({"actual_upgradeable_loader_accepted_v2":true,"program":label,
                "program_bytes":program_bytes.len(),"packet_bytes":packet_bytes,
                "compute_units":measured.compute_units_consumed,"loaded_account_bytes":measured.loaded_accounts_data_size,
                "fee_lamports":measured.fee,"test_limit":"preloaded buffer; final loader admission executed; no public deployment or upload/network measurement"})
                );
            }
        }
    }
}
