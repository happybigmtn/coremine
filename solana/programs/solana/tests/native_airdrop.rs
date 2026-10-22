//! V3 handler acceptance and actual signed-transaction resource measurements.
use anchor_lang::{bytemuck, prelude::Address, programs::System, Discriminator, Id, InstructionData, ToAccountMetas};
use anchor_v2_testing::{litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction};
use coremine_token_gate as gate;
use serde_json::Value;

struct Fixture {
    svm: LiteSVM, founder: Keypair, relayer: Keypair, currency: Address,
    mint: Address, supply: Address, airdrop: Address, token_program: Address,
}
fn state<T: bytemuck::Pod + Copy>(svm: &LiteSVM, address: Address) -> T {
    *bytemuck::from_bytes(&svm.get_account(&address).unwrap().data[8..])
}
fn parameters(ceiling: u64) -> solana::CurrencyParameters {
    let vector: Value = serde_json::from_str(include_str!("../../../../docs/specs/perp-mining-vectors/vectors.json")).unwrap();
    let mut modulus = [0u8;256];
    modulus.copy_from_slice(&hex::decode(vector["modulus"]["N"].as_str().unwrap().trim_start_matches("0x")).unwrap());
    let mut name = [0u8;64]; name[..7].copy_from_slice(b"Airdrop");
    let mut symbol = [0u8;16]; symbol[..3].copy_from_slice(b"AIR");
    solana::CurrencyParameters { identity:[9;32],genesis:[7;32],name,symbol,modulus,decimals:6,
        epoch_budget:5,era_length:2,squarings:1000,work_window:10,proof_window:14,
        earliest_start:100,airdrop_ceiling:ceiling }
}
fn time(svm: &mut LiteSVM, timestamp: i64, slot: u64) {
    let mut clock: solana_clock::Clock = svm.get_sysvar();
    clock.unix_timestamp=timestamp; clock.slot=slot; svm.set_sysvar(&clock);
}
fn transaction(svm: &mut LiteSVM, payer: &Keypair, instruction: anchor_lang::solana_program::instruction::Instruction) -> VersionedTransaction {
    svm.expire_blockhash();
    let budget=solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(1_400_000);
    let mut instructions=vec![budget];
    if let Some(ata)=recipient_ata_instruction(svm,payer.pubkey(),&instruction) {instructions.push(ata);}
    instructions.push(instruction);
    VersionedTransaction::try_new(VersionedMessage::Legacy(Message::new_with_blockhash(
        &instructions,Some(&payer.pubkey()),&svm.latest_blockhash())),&[payer]).unwrap()
}
// Public ATA CreateIdempotent wire layout from pinned interface2.0.0/instruction.rs:
// payer+ATA writable; owner/mint/System/token readonly; data is its CreateIdempotent tag.
fn create_recipient_ata(payer:Address,recipient:Address,mint:Address,token_program:Address)
    ->anchor_lang::solana_program::instruction::Instruction {
    use anchor_lang::solana_program::instruction::{AccountMeta,Instruction};
    const CREATE_IDEMPOTENT:u8=1;
    let ata=anchor_spl::associated_token::get_associated_token_address_with_program_id(&recipient,&mint,&token_program);
    Instruction{program_id:anchor_spl::associated_token::AssociatedToken::id(),accounts:vec![
        AccountMeta::new(payer,true),AccountMeta::new(ata,false),AccountMeta::new_readonly(recipient,false),
        AccountMeta::new_readonly(mint,false),AccountMeta::new_readonly(System::id(),false),
        AccountMeta::new_readonly(token_program,false)],data:vec![CREATE_IDEMPOTENT]}
}
fn recipient_ata_instruction(svm:&LiteSVM,payer:Address,instruction:&anchor_lang::solana_program::instruction::Instruction)
    ->Option<anchor_lang::solana_program::instruction::Instruction> {
    if instruction.program_id!=solana::id() {return None;}
    let one=solana::instruction::ClaimNativeAirdrop::DISCRIMINATOR;
    let staged=solana::instruction::ClaimNativeAirdropStaged::DISCRIMINATOR;
    if !instruction.data.starts_with(one) && !instruction.data.starts_with(staged) {return None;}
    let currency=instruction.accounts.iter().find_map(|meta|svm.get_account(&meta.pubkey)
        .filter(|account|account.owner==solana::id() && account.data.starts_with(solana::NativeCurrency::DISCRIMINATOR))
        .map(|_|state::<solana::NativeCurrency>(svm,meta.pubkey))).unwrap();
    let recipient=if instruction.data.starts_with(one) {
        // Recipient is the first full32-byte native Address argument in this typed ABI.
        Address::new_from_array(instruction.data[one.len()..one.len()+32].try_into().unwrap())
    } else {
        instruction.accounts.iter().find_map(|meta|svm.get_account(&meta.pubkey)
            .filter(|account|account.owner==gate::ID && account.data.starts_with(gate::NativeAirdropProofV3::DISCRIMINATOR))
            .map(|_|state::<gate::NativeAirdropProofV3>(svm,meta.pubkey).recipient)).unwrap()
    };
    let token_program=svm.get_account(&currency.mint).unwrap().owner;
    Some(create_recipient_ata(payer,recipient,currency.mint,token_program))
}
fn send_measured(svm:&mut LiteSVM,transaction:VersionedTransaction)
    ->anchor_v2_testing::litesvm::types::TransactionResult {
    let VersionedMessage::Legacy(message)=&transaction.message else {panic!("fixture expects a legacy message")};
    let addresses=message.account_keys.clone();
    let last=message.instructions.last().unwrap();
    let program=addresses[usize::from(last.program_id_index)].to_string();
    let discriminator=hex::encode(&last.data[..last.data.len().min(8)]);
    let instruction_count=message.instructions.len();
    let before:Vec<_>=addresses.iter().map(|address|svm.get_account(address)).collect();
    let packet_bytes=wincode::serialize(&transaction).unwrap().len();
    let result=svm.send_transaction(transaction);
    let after:Vec<_>=addresses.iter().map(|address|svm.get_account(address)).collect();
    let metadata=match &result {Ok(metadata)=>metadata,Err(failure)=>&failure.meta};
    let created_rent:u64=before.iter().zip(&after).filter_map(|(old,new)|
        if old.is_none(){new.as_ref().map(|account|account.lamports)}else{None}).sum();
    let closed_rent:u64=before.iter().zip(&after).filter_map(|(old,new)|
        if new.is_none(){old.as_ref().map(|account|account.lamports)}else{None}).sum();
    println!("{}",serde_json::json!({"airdrop_transaction":{
        "test":std::thread::current().name(),"success":result.is_ok(),
        "last_program":program,"last_discriminator":discriminator,"instruction_count":instruction_count,
        "error":result.as_ref().err().map(|failure|format!("{:?}",failure.err)),
        "packet_bytes":packet_bytes,"accounts":addresses.len(),
        "account_data_bytes_before":before.iter().flatten().map(|account|account.data.len()).sum::<usize>(),
        "account_data_bytes_after":after.iter().flatten().map(|account|account.data.len()).sum::<usize>(),
        "compute_units":metadata.compute_units_consumed,"loaded_account_bytes":metadata.loaded_accounts_data_size,
        "fee_lamports":metadata.fee,"created_rent_lamports":created_rent,"closed_rent_lamports":closed_rent,
        "created_accounts":addresses.iter().zip(before.iter().zip(&after)).filter_map(|(address,(old,new))|
            if old.is_none(){new.as_ref().map(|account|serde_json::json!({"address":address.to_string(),
                "bytes":account.data.len(),"lamports":account.lamports}))}else{None}).collect::<Vec<_>>(),
        "payer_lamports_before":before[0].as_ref().map(|account|account.lamports),
        "payer_lamports_after":after[0].as_ref().map(|account|account.lamports)}}));
    result
}
fn ix(data: impl InstructionData, accounts: impl ToAccountMetas) -> anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(solana::id(),&data.data(),accounts.to_account_metas(None))
}
fn fixture(token_program: Address, ceiling:u64,
    root: impl FnOnce(&solana::CurrencyParameters,Address,Address,Address,Address)->[u8;32]) -> Fixture {
    let mut svm=LiteSVM::new(); let founder=Keypair::new();let relayer=Keypair::new();
    for payer in [&founder,&relayer] {svm.airdrop(&payer.pubkey(),5_000_000_000).unwrap();}
    svm.add_program(solana::id(),include_bytes!("../../../target/deploy/solana.so")).unwrap();
    svm.add_program(gate::ID,include_bytes!("../../../target/deploy/coremine_token_gate.so")).unwrap();
    time(&mut svm,99,10);
    let parameters=parameters(ceiling);
    let currency=Address::find_program_address(&[b"native-currency",founder.pubkey().as_ref(),&parameters.identity],&solana::id()).0;
    let mint=Address::find_program_address(&[gate::MINT_SEED_V2,currency.as_ref(),&parameters.genesis],&gate::ID).0;
    let supply=Address::find_program_address(&[b"native-supply",currency.as_ref()],&gate::ID).0;
    let airdrop=solana::instructions::airdrop::airdrop_address(&currency);
    let airdrop_root=root(&parameters,currency,mint,founder.pubkey(),relayer.pubkey());
    let create=ix(solana::instruction::CreateCurrencyV3{parameters,airdrop_root},solana::accounts::CreateCurrencyV3AccountConstraints{
        payer:founder.pubkey(),currency,mint,supply,airdrop,token_gate_program:gate::ID,token_program,
        system_program:System::id(),mining_program:solana::id()});
    let tx=transaction(&mut svm,&founder,create);send_measured(&mut svm,tx).unwrap();
    let config:gate::NativeAirdropV3=state(&svm,airdrop);
    assert_eq!(config.root,airdrop_root);assert_eq!(config.ceiling,ceiling);
    assert_eq!(config.currency,currency);assert_eq!(config.mint,mint);assert_eq!(config.genesis,[7;32]);
    assert_eq!(config.airdropped_total,0);assert_eq!(config.decimals,6);
    Fixture{svm,founder,relayer,currency,mint,supply,airdrop,token_program}
}
fn destination(f:&Fixture,recipient:Address)->Address {
    Address::find_program_address(&[recipient.as_ref(),f.token_program.as_ref(),f.mint.as_ref()],
        &anchor_spl::associated_token::AssociatedToken::id()).0
}
fn receipt(f:&Fixture,recipient:Address)->Address {
    Address::find_program_address(&[gate::AIRDROP_CLAIM_SEED_V3,f.airdrop.as_ref(),recipient.as_ref()],&gate::ID).0
}
fn claim(f:&Fixture,recipient_address:Address,amount:u64,position:u64,path:Vec<[u8;32]>) -> anchor_lang::solana_program::instruction::Instruction {
    ix(solana::instruction::ClaimNativeAirdrop{recipient_address,amount,position,path},
        solana::accounts::ClaimNativeAirdropAccountConstraints{
            payer:f.relayer.pubkey(),currency:f.currency,supply:f.supply,airdrop:f.airdrop,
            claim:receipt(f,recipient_address),mint:f.mint,
            destination:destination(f,recipient_address),token_gate_program:gate::ID,token_program:f.token_program,
            system_program:System::id()})
}
fn refused(f:&mut Fixture,instruction:anchor_lang::solana_program::instruction::Instruction) {
    refused_with_code(f,instruction,None);
}
fn refused_with_code(f:&mut Fixture,instruction:anchor_lang::solana_program::instruction::Instruction,code:Option<u32>) {
    let addresses=[f.currency,f.supply,f.airdrop,f.mint,receipt(f,f.founder.pubkey()),destination(f,f.founder.pubkey())];
    let before:Vec<_>=addresses.iter().map(|address|f.svm.get_account(address)).collect();
    let tx=transaction(&mut f.svm,&f.relayer,instruction);
    let failure=send_measured(&mut f.svm,tx).unwrap_err();
    if let Some(code)=code {assert!(format!("{:?}",failure.err).contains(&format!("Custom({code})")),"{failure:?}");}
    for (address,prior) in addresses.iter().zip(before) {
        let after=f.svm.get_account(address);
        assert_eq!(after.as_ref().map(|a|(&a.data,&a.owner,a.lamports)),prior.as_ref().map(|a|(&a.data,&a.owner,a.lamports)));
    }
}
fn accepted(f:&mut Fixture,instruction:anchor_lang::solana_program::instruction::Instruction) {
    let tx=transaction(&mut f.svm,&f.relayer,instruction);
    assert!(wincode::serialize(&tx).unwrap().len()<=1232);
    send_measured(&mut f.svm,tx).unwrap();
}
#[test]
fn airdrop_permissionless_recipient_duplicate_ceiling_burn_and_conservation() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,recipient,other| {
            let left=gate::leaf_v3(&p.genesis,&c,&m,&recipient,7,p.decimals);
            let right=gate::leaf_v3(&p.genesis,&c,&m,&other,1,p.decimals);
            gate::root_from_v3(left,0,&[right]).unwrap()
        });
        let recipient=f.founder.pubkey();let other=f.relayer.pubkey();
        let left=gate::leaf_v3(&[7;32],&f.currency,&f.mint,&recipient,7,6);
        let right=gate::leaf_v3(&[7;32],&f.currency,&f.mint,&other,1,6);
        let good=claim(&f,recipient,7,0,vec![right]);refused(&mut f,good);
        time(&mut f.svm,100,11);
        for bad in [claim(&f,recipient,6,0,vec![right]),claim(&f,recipient,7,1,vec![right]),
            claim(&f,other,7,0,vec![right]),claim(&f,recipient,7,0,vec![[0;32]])] {refused(&mut f,bad);}
        let good=claim(&f,recipient,7,0,vec![right]);accepted(&mut f,good);
        let config:gate::NativeAirdropV3=state(&f.svm,f.airdrop);
        let supply:gate::NativeSupply=state(&f.svm,f.supply);
        let marker:gate::NativeAirdropClaimV3=state(&f.svm,receipt(&f,recipient));
        assert_eq!(config.airdropped_total,7);assert_eq!(supply.mined_total,0);
        assert_eq!(marker.recipient,recipient);assert_eq!(marker.amount,7);assert_eq!(marker.claimed,1);
        let mint=f.svm.get_account(&f.mint).unwrap();
        assert_eq!(mint.owner,token);assert_eq!(&mint.data[4..36],f.supply.as_ref());
        assert_eq!(u64::from_le_bytes(mint.data[36..44].try_into().unwrap()),7);
        let tokens=f.svm.get_account(&destination(&f,recipient)).unwrap();
        assert_eq!(&tokens.data[32..64],recipient.as_ref());
        assert_eq!(u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),7);
        let duplicate=claim(&f,recipient,7,0,vec![right]);refused(&mut f,duplicate);
        let burn=anchor_spl::token_2022::spl_token_2022::instruction::burn_checked(
            &token,&destination(&f,recipient),&f.mint,&recipient,&[],2,6).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,burn);send_measured(&mut f.svm,tx).unwrap();
        let over=claim(&f,other,1,1,vec![left]);refused_with_code(&mut f,over,Some(6003));
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,7);
        assert_eq!(u64::from_le_bytes(f.svm.get_account(&f.mint).unwrap().data[36..44].try_into().unwrap()),5);
        // ATA closure/recreation is allowed only after burning the remaining balance.
        // The permanent Gate claim receipt survives independently of the token account.
        let burn=anchor_spl::token_2022::spl_token_2022::instruction::burn_checked(
            &token,&destination(&f,recipient),&f.mint,&recipient,&[],5,6).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,burn);send_measured(&mut f.svm,tx).unwrap();
        let close=anchor_spl::token_2022::spl_token_2022::instruction::close_account(
            &token,&destination(&f,recipient),&recipient,&recipient,&[]).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,close);send_measured(&mut f.svm,tx).unwrap();
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        let duplicate=claim(&f,recipient,7,0,vec![right]);refused(&mut f,duplicate);
        assert_eq!(state::<gate::NativeAirdropClaimV3>(&f.svm,receipt(&f,recipient)).claimed,1);
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
    }
}
#[test]
fn airdrop_wrong_root_full_deployment_domains_and_zero_entitlement() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        for domain_mutation in 0..7 {
            let mut f=fixture(token,7,|p,c,m,r,_| {
                let mut genesis=p.genesis;let mut currency=c;let mut mint=m;let mut recipient=r;let mut amount=7;let mut decimals=6;
                match domain_mutation {0=>genesis[31]^=1,1=>currency=r,2=>mint=r,3=>recipient=m,4=>amount=6,5=>decimals=7,_=>return [0;32]}
                gate::leaf_v3(&genesis,&currency,&mint,&recipient,amount,decimals)
            });
            time(&mut f.svm,100,11);let attempt=claim(&f,f.founder.pubkey(),7,0,vec![]);refused(&mut f,attempt);
            assert!(f.svm.get_account(&receipt(&f,f.founder.pubkey())).is_none());
        }
        let mut f=fixture(token,0,|p,c,m,r,_|gate::leaf_v3(&p.genesis,&c,&m,&r,0,p.decimals));
        time(&mut f.svm,100,11);let good=claim(&f,f.founder.pubkey(),0,0,vec![]);accepted(&mut f,good);
        let duplicate=claim(&f,f.founder.pubkey(),0,0,vec![]);refused(&mut f,duplicate);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,0);
        // A zero entitlement distinguishes duplicate protection from cap exhaustion:
        // without its permanent receipt, replay would still fit the zero reserve.
        let recipient=f.founder.pubkey();
        let close=anchor_spl::token_2022::spl_token_2022::instruction::close_account(
            &token,&destination(&f,recipient),&recipient,&recipient,&[]).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,close);send_measured(&mut f.svm,tx).unwrap();
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        let duplicate=claim(&f,recipient,0,0,vec![]);refused(&mut f,duplicate);
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        assert_eq!(state::<gate::NativeAirdropClaimV3>(&f.svm,receipt(&f,recipient)).claimed,1);
    }
}
#[test]
// r3: an allocation stays claimable for the currency's whole life. It used to close once the
// second era's first epoch was seeded, which would forfeit an unclaimed team allocation.
fn airdrop_stays_open_after_the_first_era_and_on_any_later_clock() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,r,_|gate::leaf_v3(&p.genesis,&c,&m,&r,7,p.decimals));
        let mut previous=None;
        for number in 1..=3 {
            time(&mut f.svm,100+(number as i64-1)*10,10*number);
            let epoch=Address::find_program_address(&[b"native-epoch",f.currency.as_ref(),&number.to_le_bytes()],&solana::id()).0;
            let start=ix(solana::instruction::StartEpoch{number},solana::accounts::StartEpochAccountConstraints{
                payer:f.relayer.pubkey(),currency:f.currency,epoch,previous_epoch:previous,last_seeded_epoch:previous,
                slot_hashes:solana_sdk_ids::sysvar::slot_hashes::id(),system_program:System::id()});
            accepted(&mut f,start);
            // The second-era epoch exists, but has not yet fixed its seed.
            assert_eq!(state::<solana::NativeCurrency>(&f.svm,f.currency).seeded_count,number-1);
            time(&mut f.svm,101+(number as i64-1)*10,10*number+1);
            f.svm.set_sysvar(&solana_slot_hashes::SlotHashes::new(&[(10*number,[19;32].into())]));
            let fix=ix(solana::instruction::FixSeed{},solana::accounts::FixSeedAccountConstraints{
                currency:f.currency,epoch,slot_hashes:solana_sdk_ids::sysvar::slot_hashes::id()});
            accepted(&mut f,fix);previous=Some(epoch);
            if number == 2 {
                // Exactly H seeds still reports era1. Exercise the actual claim on
                // a cloned owned bank without consuming the main bank's receipt.
                let good=claim(&f,f.founder.pubkey(),7,0,vec![]);
                let mut last_first_era=f.svm.clone();
                let tx=transaction(&mut last_first_era,&f.relayer,good);
                send_measured(&mut last_first_era,tx).unwrap();
                assert!(f.svm.get_account(&receipt(&f,f.founder.pubkey())).is_none());
            }
        }
        assert_eq!(state::<solana::NativeCurrency>(&f.svm,f.currency).seeded_count,3);
        let open=claim(&f,f.founder.pubkey(),7,0,vec![]);accepted(&mut f,open);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,7);
        // Without any seed, even a late clock remains first era; no wall-clock airdrop expiry.
        let mut idle=fixture(token,7,|p,c,m,r,_|gate::leaf_v3(&p.genesis,&c,&m,&r,7,p.decimals));
        time(&mut idle.svm,10_000,10_000);let good=claim(&idle,idle.founder.pubkey(),7,0,vec![]);accepted(&mut idle,good);
    }
}

#[test]
fn airdrop_initialization_overflow_units_and_root_reset_are_atomic_refusals() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,r,_|gate::leaf_v3(&p.genesis,&c,&m,&r,7,p.decimals));
        let original=f.svm.get_account(&f.airdrop).unwrap().data;
        for mutation in 0..4 {
            let mut parameters=parameters(7);parameters.identity=[21+mutation;32];
            match mutation {0=>parameters.airdrop_ceiling=u64::MAX,1=>parameters.decimals=20,
                2=>{parameters.epoch_budget=u64::MAX;parameters.era_length=u64::MAX;},_=>parameters.epoch_budget=0}
            let currency=Address::find_program_address(&[b"native-currency",f.founder.pubkey().as_ref(),&parameters.identity],&solana::id()).0;
            let mint=Address::find_program_address(&[gate::MINT_SEED_V2,currency.as_ref(),&parameters.genesis],&gate::ID).0;
            let supply=Address::find_program_address(&[b"native-supply",currency.as_ref()],&gate::ID).0;
            let airdrop=solana::instructions::airdrop::airdrop_address(&currency);
            let create=ix(solana::instruction::CreateCurrencyV3{parameters,airdrop_root:[9;32]},
                solana::accounts::CreateCurrencyV3AccountConstraints{payer:f.founder.pubkey(),currency,mint,supply,airdrop,
                    token_gate_program:gate::ID,token_program:token,system_program:System::id(),mining_program:solana::id()});
            let tx=transaction(&mut f.svm,&f.founder,create);assert!(send_measured(&mut f.svm,tx).is_err());
            for address in [currency,mint,supply,airdrop] {assert!(f.svm.get_account(&address).is_none());}
        }
        let reset=ix(solana::instruction::CreateCurrencyV3{parameters:parameters(7),airdrop_root:[9;32]},
            solana::accounts::CreateCurrencyV3AccountConstraints{payer:f.founder.pubkey(),currency:f.currency,mint:f.mint,
                supply:f.supply,airdrop:f.airdrop,token_gate_program:gate::ID,token_program:token,
                system_program:System::id(),mining_program:solana::id()});
        let tx=transaction(&mut f.svm,&f.founder,reset);assert!(send_measured(&mut f.svm,tx).is_err());
        assert_eq!(f.svm.get_account(&f.airdrop).unwrap().data,original);
    }
}


#[test]
fn airdrop_valid_self_paid_entitlement_allows_payer_recipient_alias() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,1,|p,c,m,_,self_payer|gate::leaf_v3(&p.genesis,&c,&m,&self_payer,1,p.decimals));
        time(&mut f.svm,100,11);
        let self_claim=claim(&f,f.relayer.pubkey(),1,0,vec![]);accepted(&mut f,self_claim);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,1);
        assert_eq!(state::<gate::NativeAirdropClaimV3>(&f.svm,receipt(&f,f.relayer.pubkey())).claimed,1);
        let tokens=f.svm.get_account(&destination(&f,f.relayer.pubkey())).unwrap();
        assert_eq!(&tokens.data[32..64],f.relayer.pubkey().as_ref());
        assert_eq!(u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),1);
    }
}
fn gate_ix(data:impl InstructionData,accounts:impl ToAccountMetas)->anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(gate::ID,&data.data(),accounts.to_account_metas(None))
}
fn proof_address(f:&Fixture,transcript:&[u8;32])->Address {
    Address::find_program_address(&[gate::AIRDROP_PROOF_SEED_V3,f.airdrop.as_ref(),f.relayer.pubkey().as_ref(),transcript],&gate::ID).0
}
fn begin_proof(f:&Fixture,recipient_address:Address,amount:u64,position:u64,depth:u8,transcript:[u8;32])
    ->anchor_lang::solana_program::instruction::Instruction {
    gate_ix(gate::instruction::BeginAirdropProofV3{recipient_address,amount,position,depth,transcript},
        gate::accounts::BeginAirdropProofV3AccountConstraints{authority:f.relayer.pubkey(),airdrop:f.airdrop,
            proof:proof_address(f,&transcript),system_program:System::id()})
}
fn append_proof(f:&Fixture,proof:Address,expected_offset:u8,siblings:Vec<[u8;32]>)
    ->anchor_lang::solana_program::instruction::Instruction {
    gate_ix(gate::instruction::AppendAirdropProofV3{expected_offset,siblings},
        gate::accounts::AppendAirdropProofV3AccountConstraints{authority:f.relayer.pubkey(),airdrop:f.airdrop,proof})
}
fn finalize_proof(f:&Fixture,proof:Address,recipient:Address)
    ->anchor_lang::solana_program::instruction::Instruction {
    ix(solana::instruction::ClaimNativeAirdropStaged{},solana::accounts::ClaimNativeAirdropStagedAccountConstraints{
        payer:f.relayer.pubkey(),currency:f.currency,supply:f.supply,airdrop:f.airdrop,proof,
        claim:receipt(f,recipient),mint:f.mint,destination:destination(f,recipient),token_gate_program:gate::ID,
        token_program:f.token_program,system_program:System::id()})
}
fn close_proof(f:&mut Fixture,proof:Address) {
    let rent=f.svm.get_account(&proof).unwrap().lamports;
    let before=f.svm.get_account(&f.relayer.pubkey()).unwrap().lamports;
    let close=gate_ix(gate::instruction::CloseAirdropProofV3{},
        gate::accounts::CloseAirdropProofV3AccountConstraints{authority:f.relayer.pubkey(),proof});
    accepted(f,close);
    assert!(f.svm.get_account(&proof).is_none());
    assert_eq!(f.svm.get_account(&f.relayer.pubkey()).unwrap().lamports,before+rent-5000);
}
#[test]
fn staged_depth32_interruption_order_binding_recovery_and_closed_buffer_replay() {
    let path:Vec<[u8;32]>=(1..=32).map(|byte|[byte;32]).collect();
    let position=0xa55a_0013u64;
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,_,recipient|gate::root_from_v3(
            gate::leaf_v3(&p.genesis,&c,&m,&recipient,3,p.decimals),position,&path).unwrap());
        time(&mut f.svm,100,11);let recipient=f.relayer.pubkey();
        let config:gate::NativeAirdropV3=state(&f.svm,f.airdrop);
        let transcript=gate::airdrop_proof_transcript_v3(&f.airdrop,&config,&recipient,3,position,32);
        let proof=proof_address(&f,&transcript);
        for mutation in 0..4 {
            let mut wrong=config;
            match mutation {0=>wrong.genesis[0]^=1,1=>wrong.root[0]^=1,2=>wrong.currency=recipient,_=>wrong.mint=recipient}
            let altered=gate::airdrop_proof_transcript_v3(&f.airdrop,&wrong,&recipient,3,position,32);
            let bad=begin_proof(&f,recipient,3,position,32,altered);refused_with_code(&mut f,bad,Some(6005));
            assert!(f.svm.get_account(&proof_address(&f,&altered)).is_none());
        }
        let bad_amount=begin_proof(&f,recipient,4,position,32,transcript);refused_with_code(&mut f,bad_amount,Some(6005));
        let bad_recipient=begin_proof(&f,f.founder.pubkey(),3,position,32,transcript);refused_with_code(&mut f,bad_recipient,Some(6005));
        let bad_position=begin_proof(&f,recipient,3,position^1,32,transcript);refused_with_code(&mut f,bad_position,Some(6005));
        let begin=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,begin);
        let skip=append_proof(&f,proof,8,path[8..16].to_vec());refused_with_code(&mut f,skip,Some(6009));
        let empty=append_proof(&f,proof,0,vec![]);refused_with_code(&mut f,empty,Some(6011));
        let oversized=append_proof(&f,proof,0,vec![[1;32];9]);refused_with_code(&mut f,oversized,Some(6011));
        assert_eq!(state::<gate::NativeAirdropProofV3>(&f.svm,proof).processed,0);
        let unfinished=finalize_proof(&f,proof,recipient);refused_with_code(&mut f,unfinished,Some(6010));
        let first=append_proof(&f,proof,0,path[..8].to_vec());accepted(&mut f,first);
        let checkpoint=f.svm.get_account(&proof).unwrap().data;
        let resume=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,resume);
        assert_eq!(f.svm.get_account(&proof).unwrap().data,checkpoint);
        assert_eq!(state::<gate::NativeAirdropProofV3>(&f.svm,proof).processed,8);
        let replay=append_proof(&f,proof,0,path[..8].to_vec());refused_with_code(&mut f,replay,Some(6009));
        let missing=append_proof(&f,proof,16,path[16..24].to_vec());refused_with_code(&mut f,missing,Some(6009));
        assert_eq!(f.svm.get_account(&proof).unwrap().data,checkpoint);
        let unauthorized=gate_ix(gate::instruction::CloseAirdropProofV3{},
            gate::accounts::CloseAirdropProofV3AccountConstraints{authority:f.founder.pubkey(),proof});
        let tx=transaction(&mut f.svm,&f.founder,unauthorized);
        assert!(send_measured(&mut f.svm,tx).is_err());
        assert_eq!(f.svm.get_account(&proof).unwrap().data,checkpoint);
        close_proof(&mut f,proof);
        let interrupted_restart=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,interrupted_restart);
        assert_eq!(state::<gate::NativeAirdropProofV3>(&f.svm,proof).processed,0);
        let first_again=append_proof(&f,proof,0,path[..8].to_vec());accepted(&mut f,first_again);
        assert_eq!(f.svm.get_account(&proof).unwrap().data,checkpoint);
        let mut altered=path[8..16].to_vec();altered[0][0]^=1;
        let altered_chunk=append_proof(&f,proof,8,altered);accepted(&mut f,altered_chunk);
        for offset in [16,24] {let upload=append_proof(&f,proof,offset as u8,path[offset..offset+8].to_vec());accepted(&mut f,upload);}
        let altered_finish=finalize_proof(&f,proof,recipient);refused_with_code(&mut f,altered_finish,Some(6008));
        assert!(f.svm.get_account(&receipt(&f,recipient)).is_none());
        close_proof(&mut f,proof);
        let reordered_begin=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,reordered_begin);
        for (offset,source) in [(0,8),(8,0),(16,16),(24,24)] {
            let upload=append_proof(&f,proof,offset,path[source..source+8].to_vec());accepted(&mut f,upload);
        }
        let reordered_finish=finalize_proof(&f,proof,recipient);refused_with_code(&mut f,reordered_finish,Some(6008));
        close_proof(&mut f,proof);
        let begin=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,begin);
        for offset in [0,8,16,24] {let upload=append_proof(&f,proof,offset as u8,path[offset..offset+8].to_vec());accepted(&mut f,upload);}
        let completed:gate::NativeAirdropProofV3=state(&f.svm,proof);
        assert_eq!(completed.processed,32);assert_eq!(completed.node,config.root);
        let wrong_recipient=finalize_proof(&f,proof,f.founder.pubkey());refused(&mut f,wrong_recipient);
        let finalize=finalize_proof(&f,proof,recipient);accepted(&mut f,finalize);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,3);
        assert_eq!(state::<gate::NativeSupply>(&f.svm,f.supply).mined_total,0);
        assert_eq!(u64::from_le_bytes(f.svm.get_account(&f.mint).unwrap().data[36..44].try_into().unwrap()),3);
        let tokens=f.svm.get_account(&destination(&f,recipient)).unwrap();
        assert_eq!(tokens.owner,token);assert_eq!(&tokens.data[32..64],recipient.as_ref());
        assert_eq!(u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),3);
        let marker:gate::NativeAirdropClaimV3=state(&f.svm,receipt(&f,recipient));
        assert_eq!(marker.claimed,1);assert_eq!(marker.recipient,recipient);assert_eq!(marker.amount,3);
        close_proof(&mut f,proof);
        let restart=begin_proof(&f,recipient,3,position,32,transcript);accepted(&mut f,restart);
        for offset in [0,8,16,24] {let upload=append_proof(&f,proof,offset as u8,path[offset..offset+8].to_vec());accepted(&mut f,upload);}
        let duplicate=finalize_proof(&f,proof,recipient);refused_with_code(&mut f,duplicate,Some(6007));
        assert_eq!(state::<gate::NativeAirdropClaimV3>(&f.svm,receipt(&f,recipient)).claimed,1);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,3);
        close_proof(&mut f,proof);
    }
}
#[test]
fn staged_checked_counter_overflow_reports_ceiling_not_alias_failure() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,recipient,other| {
            let left=gate::leaf_v3(&p.genesis,&c,&m,&recipient,2,p.decimals);
            let right=gate::leaf_v3(&p.genesis,&c,&m,&other,u64::MAX,p.decimals);
            gate::root_from_v3(left,0,&[right]).unwrap()
        });
        time(&mut f.svm,100,11);
        let left=gate::leaf_v3(&[7;32],&f.currency,&f.mint,&f.founder.pubkey(),2,6);
        let right=gate::leaf_v3(&[7;32],&f.currency,&f.mint,&f.relayer.pubkey(),u64::MAX,6);
        let first=claim(&f,f.founder.pubkey(),2,0,vec![right]);accepted(&mut f,first);
        let config:gate::NativeAirdropV3=state(&f.svm,f.airdrop);
        let transcript=gate::airdrop_proof_transcript_v3(&f.airdrop,&config,&f.relayer.pubkey(),u64::MAX,1,1);
        let proof=proof_address(&f,&transcript);
        let begin=begin_proof(&f,f.relayer.pubkey(),u64::MAX,1,1,transcript);accepted(&mut f,begin);
        let upload=append_proof(&f,proof,0,vec![left]);accepted(&mut f,upload);
        let over=finalize_proof(&f,proof,f.relayer.pubkey());refused_with_code(&mut f,over,Some(6003));
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,2);
        assert!(f.svm.get_account(&receipt(&f,f.relayer.pubkey())).is_none());
    }
}

#[test]
fn staged_complete_proof_rechecks_open_time_and_stays_open_after_the_first_era() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,_,recipient|gate::leaf_v3(&p.genesis,&c,&m,&recipient,3,p.decimals));
        let recipient=f.relayer.pubkey();
        let config:gate::NativeAirdropV3=state(&f.svm,f.airdrop);
        let transcript=gate::airdrop_proof_transcript_v3(&f.airdrop,&config,&recipient,3,0,0);
        let proof=proof_address(&f,&transcript);
        let begin=begin_proof(&f,recipient,3,0,0,transcript);accepted(&mut f,begin);
        let before_open=finalize_proof(&f,proof,recipient);refused_with_code(&mut f,before_open,Some(6006));
        let mut previous=None;
        for number in 1..=3 {
            time(&mut f.svm,100+(number as i64-1)*10,10*number);
            let epoch=Address::find_program_address(&[b"native-epoch",f.currency.as_ref(),&number.to_le_bytes()],&solana::id()).0;
            let start=ix(solana::instruction::StartEpoch{number},solana::accounts::StartEpochAccountConstraints{
                payer:f.relayer.pubkey(),currency:f.currency,epoch,previous_epoch:previous,last_seeded_epoch:previous,
                slot_hashes:solana_sdk_ids::sysvar::slot_hashes::id(),system_program:System::id()});accepted(&mut f,start);
            time(&mut f.svm,101+(number as i64-1)*10,10*number+1);
            f.svm.set_sysvar(&solana_slot_hashes::SlotHashes::new(&[(10*number,[19;32].into())]));
            let fix=ix(solana::instruction::FixSeed{},solana::accounts::FixSeedAccountConstraints{
                currency:f.currency,epoch,slot_hashes:solana_sdk_ids::sysvar::slot_hashes::id()});accepted(&mut f,fix);
            previous=Some(epoch);
        }
        let open=finalize_proof(&f,proof,recipient);accepted(&mut f,open);
        assert!(f.svm.get_account(&receipt(&f,recipient)).is_some());
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,3);
        close_proof(&mut f,proof);
    }
}

fn arbitrary_recipient(kind:u8,currency:Address,mint:Address,token:Address,founder:Address,relayer:Address)->Address {
    match kind {
        0=>solana::instructions::airdrop::airdrop_address(&currency),
        1=>currency,
        2=>Address::find_program_address(&[b"native-supply",currency.as_ref()],&gate::ID).0,
        3=>mint,
        4=>solana::id(),
        5=>gate::ID,
        6=>token,
        7=>anchor_spl::associated_token::AssociatedToken::id(),
        8=>System::id(),
        9=>founder,
        _=>relayer,
    }
}
#[test]
fn exact_state_pda_program_self_and_sponsored_recipients_both_claim_paths() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        for staged in [false,true] {
            for kind in 0..=10 {
                let path=if staged {vec![[42;32]]}else{vec![]};
                let mut f=fixture(token,7,|p,c,m,founder,relayer| {
                    let recipient=arbitrary_recipient(kind,c,m,token,founder,relayer);
                    gate::root_from_v3(gate::leaf_v3(&p.genesis,&c,&m,&recipient,3,p.decimals),0,&path).unwrap()
                });
                time(&mut f.svm,100,11);
                let recipient=arbitrary_recipient(kind,f.currency,f.mint,token,f.founder.pubkey(),f.relayer.pubkey());
                let claim_instruction=if staged {
                    let config:gate::NativeAirdropV3=state(&f.svm,f.airdrop);
                    let transcript=gate::airdrop_proof_transcript_v3(&f.airdrop,&config,&recipient,3,0,1);
                    let proof=proof_address(&f,&transcript);
                    let begin=begin_proof(&f,recipient,3,0,1,transcript);accepted(&mut f,begin);
                    let upload=append_proof(&f,proof,0,path.clone());accepted(&mut f,upload);
                    finalize_proof(&f,proof,recipient)
                } else {claim(&f,recipient,3,0,vec![])};
                // The beneficiary has no additional claim account slot. State identities
                // already needed by issuance keep exactly their original typed slot.
                if kind==0 {assert_eq!(claim_instruction.accounts.iter().filter(|meta|meta.pubkey==f.airdrop).count(),1);}
                let ata=create_recipient_ata(f.relayer.pubkey(),recipient,f.mint,token);
                assert_eq!(ata.accounts[2].pubkey,recipient);
                assert!(!ata.accounts[2].is_writable);assert!(!ata.accounts[2].is_signer);
                let tx=transaction(&mut f.svm,&f.relayer,claim_instruction);
                assert!(wincode::serialize(&tx).unwrap().len()<=1232);
                if (4..=8).contains(&kind) {
                    let VersionedMessage::Legacy(message)=&tx.message else {unreachable!()};
                    let index=message.account_keys.iter().position(|address|*address==recipient).unwrap();
                    assert!(!message.is_maybe_writable(index,None));
                    assert!(f.svm.get_account(&recipient).unwrap().executable);
                }
                send_measured(&mut f.svm,tx).unwrap();
                let tokens=f.svm.get_account(&destination(&f,recipient)).unwrap();
                assert_eq!(tokens.owner,token);assert_eq!(&tokens.data[..32],f.mint.as_ref());
                assert_eq!(&tokens.data[32..64],recipient.as_ref());
                assert_eq!(u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),3);
                let marker:gate::NativeAirdropClaimV3=state(&f.svm,receipt(&f,recipient));
                assert_eq!(marker.recipient,recipient);assert_eq!(marker.amount,3);assert_eq!(marker.claimed,1);
                assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,3);
                assert_eq!(state::<gate::NativeSupply>(&f.svm,f.supply).mined_total,0);
                assert_eq!(u64::from_le_bytes(f.svm.get_account(&f.mint).unwrap().data[36..44].try_into().unwrap()),3);
                let duplicate=claim(&f,recipient,3,0,path.clone());
                // The same entitlement proof remains valid, but its permanent receipt forbids reissuance.
                refused_with_code(&mut f,duplicate,Some(6007));
            }
        }
    }
}
#[test]
fn state_recipient_wrong_destination_is_refused_without_leaving_new_ata() {
    for token in [anchor_spl::token::Token::id(),anchor_spl::token_2022::Token2022::id()] {
        let mut f=fixture(token,7,|p,c,m,_,_|gate::leaf_v3(&p.genesis,&c,&m,
            &solana::instructions::airdrop::airdrop_address(&c),3,p.decimals));
        time(&mut f.svm,100,11);let recipient=f.airdrop;
        let other=destination(&f,f.founder.pubkey());
        let create_other=create_recipient_ata(f.relayer.pubkey(),f.founder.pubkey(),f.mint,token);
        accepted(&mut f,create_other);
        let before=f.svm.get_account(&other).unwrap().data;
        let mut wrong=claim(&f,recipient,3,0,vec![]);
        wrong.accounts.iter_mut().find(|meta|meta.pubkey==destination(&f,recipient)).unwrap().pubkey=other;
        refused(&mut f,wrong);
        assert_eq!(f.svm.get_account(&other).unwrap().data,before);
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        assert!(f.svm.get_account(&receipt(&f,recipient)).is_none());
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,0);
    }
}
