// Reuse the actual handler-backed native fixture without synthetic Mine state.
include!("native_lifecycle.rs");

#[test]
fn native_root_missing_path_and_actual_signed_transport_baseline() {
    let mut svm=LiteSVM::new();let payer=Keypair::new();svm.airdrop(&payer.pubkey(),5_000_000_000).unwrap();
    svm.add_program(coremine_token_gate::ID,include_bytes!("../../../target/deploy/coremine_token_gate.so")).unwrap();
    svm.add_program(solana::id(),include_bytes!("../../../target/deploy/solana.so")).unwrap();
    time(&mut svm,100,10);let mut params=parameters([105;32]);params.earliest_start=100;
    let currency=currency_address(&payer,&params);let mint=mint_address(currency,&params.genesis);
    send(&mut svm,&payer,None,create(&payer,&mint,params));
    let epoch=start(&mut svm,&payer,currency,1,None,None);seed(&mut svm,&payer,currency,epoch);
    let value=[21;32];let root=Address::find_program_address(&[b"native-root",epoch.as_ref(),&value],&solana::id()).0;
    let mut call=ix(solana::instruction::RecordCommitment{value},solana::accounts::RecordCommitmentAccountConstraints {
        payer:payer.pubkey(),currency,epoch,commitment:root,system_program:System::id(),instructions:solana_sdk_ids::sysvar::instructions::id(),
    });
    call.data[..8].copy_from_slice(&anchor_lang::solana_program::hash::hash(b"global:record_native_root").to_bytes()[..8]);
    let prefix=advance_epoch_instruction(&payer,currency,Some(epoch),2,Some(epoch));
    let tx=pda_tip_transaction(&svm,&payer,vec![prefix,call]);
    let result=svm.send_transaction(tx);println!("{}",json!({"root_missing_handler":{"error":result.as_ref().err().map(|r|format!("{:?}",r.err)),"root_exists":svm.get_account(&root).is_some(),"count":state::<solana::NativeEpoch>(&svm,epoch).count}}));
    // Actual signed candidate one-shot payload (not a generated/accepted ABI):
    // existing paid admission wire + u64position +Vec<[u8;32]> depth24.
    let addresses:Vec<_>=(1..=11).map(|n|Address::new_from_array([n;32])).collect();
    let mut accounts=vec![anchor_lang::solana_program::instruction::AccountMeta::new(payer.pubkey(),true)];
    accounts.extend(addresses.iter().map(|a|anchor_lang::solana_program::instruction::AccountMeta::new_readonly(*a,false)));
    let mut data=solana::instruction::AdmitNativeTip{tip:2,payee:Some(Address::new_from_array([44;32]))}.data();
    data.extend(0u64.to_le_bytes());data.extend(24u32.to_le_bytes());data.extend([7;32].repeat(24));
    let candidate=Instruction::new_with_bytes(solana::id(),&data,accounts);
    let packet=pda_tip_transaction(&svm,&payer,vec![candidate]);
    println!("{}",json!({"proposed_depth24_one_shot":{"instruction_bytes":data.len(),"signed_packet_bytes":wincode::serialize(&packet).unwrap().len(),"wire_limit":1232,"program_execution_claim":false}}));
    assert!(svm.get_account(&root).is_some(),"native root-recording handler is missing");
}
