//! Source-only v3 acceptance cases; this file has not been compiled or executed.
use anchor_lang::{bytemuck, prelude::Address, programs::System, Id, InstructionData, ToAccountMetas};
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
    VersionedTransaction::try_new(VersionedMessage::Legacy(Message::new_with_blockhash(
        &[budget,instruction],Some(&payer.pubkey()),&svm.latest_blockhash())),&[payer]).unwrap()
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
    let tx=transaction(&mut svm,&founder,create);svm.send_transaction(tx).unwrap();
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
            claim:receipt(f,recipient_address),mint:f.mint,recipient:recipient_address,
            destination:destination(f,recipient_address),token_gate_program:gate::ID,token_program:f.token_program,
            associated_token_program:anchor_spl::associated_token::AssociatedToken::id(),system_program:System::id()})
}
fn refused(f:&mut Fixture,instruction:anchor_lang::solana_program::instruction::Instruction) {
    let addresses=[f.currency,f.supply,f.airdrop,f.mint,receipt(f,f.founder.pubkey()),destination(f,f.founder.pubkey())];
    let before:Vec<_>=addresses.iter().map(|address|f.svm.get_account(address)).collect();
    let tx=transaction(&mut f.svm,&f.relayer,instruction);assert!(f.svm.send_transaction(tx).is_err());
    for (address,prior) in addresses.iter().zip(before) {
        let after=f.svm.get_account(address);
        assert_eq!(after.as_ref().map(|a|(&a.data,&a.owner,a.lamports)),prior.as_ref().map(|a|(&a.data,&a.owner,a.lamports)));
    }
}
fn accepted(f:&mut Fixture,instruction:anchor_lang::solana_program::instruction::Instruction) {
    let tx=transaction(&mut f.svm,&f.relayer,instruction);
    assert!(wincode::serialize(&tx).unwrap().len()<=1232);
    f.svm.send_transaction(tx).unwrap();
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
        let tx=transaction(&mut f.svm,&f.founder,burn);f.svm.send_transaction(tx).unwrap();
        let over=claim(&f,other,1,1,vec![left]);refused(&mut f,over);
        assert_eq!(state::<gate::NativeAirdropV3>(&f.svm,f.airdrop).airdropped_total,7);
        assert_eq!(u64::from_le_bytes(f.svm.get_account(&f.mint).unwrap().data[36..44].try_into().unwrap()),5);
        // ATA closure/recreation is allowed only after burning the remaining balance.
        // The permanent Gate claim receipt survives independently of the token account.
        let burn=anchor_spl::token_2022::spl_token_2022::instruction::burn_checked(
            &token,&destination(&f,recipient),&f.mint,&recipient,&[],5,6).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,burn);f.svm.send_transaction(tx).unwrap();
        let close=anchor_spl::token_2022::spl_token_2022::instruction::close_account(
            &token,&destination(&f,recipient),&recipient,&recipient,&[]).unwrap();
        let tx=transaction(&mut f.svm,&f.founder,close);f.svm.send_transaction(tx).unwrap();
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
        let tx=transaction(&mut f.svm,&f.founder,close);f.svm.send_transaction(tx).unwrap();
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        let duplicate=claim(&f,recipient,0,0,vec![]);refused(&mut f,duplicate);
        assert!(f.svm.get_account(&destination(&f,recipient)).is_none());
        assert_eq!(state::<gate::NativeAirdropClaimV3>(&f.svm,receipt(&f,recipient)).claimed,1);
    }
}
#[test]
fn airdrop_closes_on_first_seed_of_second_era_not_elapsed_clock_windows() {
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
                last_first_era.send_transaction(tx).unwrap();
                assert!(f.svm.get_account(&receipt(&f,f.founder.pubkey())).is_none());
            }
        }
        assert_eq!(state::<solana::NativeCurrency>(&f.svm,f.currency).seeded_count,3);
        let closed=claim(&f,f.founder.pubkey(),7,0,vec![]);refused(&mut f,closed);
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
            let tx=transaction(&mut f.svm,&f.founder,create);assert!(f.svm.send_transaction(tx).is_err());
            for address in [currency,mint,supply,airdrop] {assert!(f.svm.get_account(&address).is_none());}
        }
        let reset=ix(solana::instruction::CreateCurrencyV3{parameters:parameters(7),airdrop_root:[9;32]},
            solana::accounts::CreateCurrencyV3AccountConstraints{payer:f.founder.pubkey(),currency:f.currency,mint:f.mint,
                supply:f.supply,airdrop:f.airdrop,token_gate_program:gate::ID,token_program:token,
                system_program:System::id(),mining_program:solana::id()});
        let tx=transaction(&mut f.svm,&f.founder,reset);assert!(f.svm.send_transaction(tx).is_err());
        assert_eq!(f.svm.get_account(&f.airdrop).unwrap().data,original);
    }
}
