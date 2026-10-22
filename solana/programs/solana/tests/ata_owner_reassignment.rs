//! Collection binds to the canonical associated-token ADDRESS of the recipient
//! (and of a tip payee), not to the token account's current owner field.
//!
//! A classic SPL Token account holder can re-point its owner with
//! SetAuthority(AccountOwner): classic Token's InitializeImmutableOwner is a
//! no-op. The canonical address then stays occupied by an account whose owner
//! field no longer names the recipient or payee. If collection required that
//! owner field, the claim could never be collected, the epoch's
//! `collected_count` would stay below `count` and the epoch rent would be stuck.
//! In the open-relay tip route a hostile payee could hold the recipient's
//! reward hostage this way.
mod common;
use anchor_lang::solana_program::instruction::AccountMeta;
use common::*;

/// Classic SPL Token SetAuthority(AccountOwner) on `account`, signed by its
/// current owner, re-pointing the owner field to `new_owner`.
fn reassign_owner(account: Address, owner: Address, new_owner: Address) -> Instruction {
    let mut data = vec![6, 2, 1];
    data.extend_from_slice(new_owner.as_ref());
    Instruction {
        program_id: anchor_spl::token::Token::id(),
        data,
        accounts: vec![
            AccountMeta::new(account, false),
            AccountMeta::new_readonly(owner, true),
        ],
    }
}

/// The token account's owner field.
fn token_owner(svm: &LiteSVM, account: Address) -> Address {
    let data = svm.get_account(&account).unwrap().data;
    Address::new_from_array(data[32..64].try_into().unwrap())
}

/// Creates `owner`'s canonical classic-Token account and re-points its owner
/// field away from `owner`, as the owner itself can.
fn occupy_with_reassigned_owner(mine: &mut Mine, owner: &Keypair) -> Address {
    let account = destination_for_token(mine.mint, owner.pubkey(), mine.token);
    send(
        &mut mine.svm,
        &mine.payer,
        None,
        tip_ata(&mine.payer, owner.pubkey(), mine.mint, mine.token),
    );
    let elsewhere = Keypair::new().pubkey();
    send(
        &mut mine.svm,
        owner,
        None,
        reassign_owner(account, owner.pubkey(), elsewhere),
    );
    assert_eq!(token_owner(&mine.svm, account), elsewhere);
    account
}

/// Seeds the next epoch and closes `epoch`, which needs every admitted claim
/// collected; returns the refunded epoch rent.
fn close_epoch(mine: &mut Mine, epoch: Address) -> u64 {
    mine.seeded_epoch();
    let rent = mine.svm.get_account(&epoch).unwrap().lamports;
    let call = ix(
        solana::instruction::CloseNativeEpoch {},
        solana::accounts::CloseNativeEpochAccountConstraints {
            instructions: solana_sdk_ids::sysvar::instructions::id(),
            currency: mine.currency,
            epoch,
            refund: mine.payer.pubkey(),
        },
    );
    let payer = mine.payer.insecure_clone();
    send(&mut mine.svm, &payer, None, call);
    assert!(mine.svm.get_account(&epoch).is_none());
    rent
}

fn funded(mine: &mut Mine) -> Keypair {
    let key = Keypair::new();
    mine.svm.airdrop(&key.pubkey(), 2_000_000_000).unwrap();
    key
}

#[test]
fn untipped_collection_mints_into_the_canonical_account_after_its_owner_was_reassigned() {
    let token = anchor_spl::token::Token::id();
    let mut mine = Mine::currency([150; 32], token, |_| {});
    let currency = mine.currency;
    let recipient = funded(&mut mine);
    let epoch = mine.seeded_epoch();
    let (_, claim) = mine.admitted_claim(epoch, recipient.pubkey());
    let destination = occupy_with_reassigned_owner(&mut mine, &recipient);
    mine.close_proof_window(epoch);

    // Another token account of the same mint is still not the destination.
    let stranger = funded(&mut mine);
    send(
        &mut mine.svm,
        &mine.payer,
        None,
        tip_ata(&mine.payer, stranger.pubkey(), mine.mint, token),
    );
    let mut misrouted = collect_for_token(
        &mine.payer,
        currency,
        epoch,
        mine.mint,
        recipient.pubkey(),
        token,
    );
    misrouted
        .accounts
        .iter_mut()
        .find(|meta| meta.pubkey == destination)
        .unwrap()
        .pubkey = destination_for_token(mine.mint, stranger.pubkey(), token);
    mine.svm.expire_blockhash();
    let refused = mine
        .svm
        .send_transaction(transaction(&mine.svm, &mine.payer, None, misrouted))
        .unwrap_err();
    assert!(
        format!("{:?}", refused.err).contains("Custom(2012)"),
        "{refused:?}"
    );
    assert_eq!(mine.state::<solana::NativeClaim>(claim).collected, 0);

    let payer = mine.payer.insecure_clone();
    let units = send(
        &mut mine.svm,
        &payer,
        None,
        collect_for_token(
            &payer,
            currency,
            epoch,
            mine.mint,
            recipient.pubkey(),
            token,
        ),
    );
    let e: solana::NativeEpoch = mine.state(epoch);
    let reward = e.budget / e.count;
    assert!(reward > 0);
    assert_eq!(token_amount(&mine.svm, destination), reward);
    assert_eq!(mine.state::<solana::NativeClaim>(claim).collected, 1);
    assert_eq!(e.collected_count, e.count);
    assert_eq!(
        mine.state::<solana::NativeCurrency>(currency).mined_total,
        reward
    );
    let rent = close_epoch(&mut mine, epoch);
    println!(
        "{}",
        json!({"reassigned_owner_untipped_collect":{"compute_units":units,"reward":reward,"epoch_rent_refunded":rent}})
    );
}

/// A tipped claim admitted by `relayer` with the recipient's co-signature. With
/// `open_relay` the tip goes to the admission submitter (the relayer), else to a
/// named payee. `reassign_recipient` / `reassign_payee` choose which canonical
/// accounts have a re-pointed owner before collection.
fn tipped_collection_after_reassignment(
    identity: u8,
    reassign_recipient: bool,
    reassign_payee: bool,
    open_relay: bool,
) {
    let token = anchor_spl::token::Token::id();
    let mut mine = Mine::currency([identity; 32], token, |_| {});
    let currency = mine.currency;
    let recipient = funded(&mut mine);
    let relayer = funded(&mut mine);
    let named_payee = funded(&mut mine);
    let route = (!open_relay).then(|| named_payee.pubkey());
    let payee = if open_relay { &relayer } else { &named_payee };
    let epoch = mine.seeded_epoch();
    let offered = 1;
    let mut p = mine.proof(epoch, recipient.pubkey());
    p.commitment = tip_commitment_for_test(&mine.svm, currency, epoch, &p, offered, route);
    let payer = mine.payer.insecure_clone();
    let c = commitment(&mut mine.svm, &payer, currency, epoch, &p);
    mine.open_proof_window(epoch);
    mine.upload(epoch, &p);
    mine.verify(epoch, &p);
    send(
        &mut mine.svm,
        &relayer,
        Some(&recipient),
        admit_tip(
            &relayer,
            Some(recipient.pubkey()),
            currency,
            epoch,
            &p,
            c,
            offered,
            route,
        ),
    );
    let claim = claim_address(epoch, recipient.pubkey());
    let terms: solana::NativeTip = mine.state(tip_terms_address(claim));
    assert_eq!(terms.paid_to, payee.pubkey());

    let recipient_account = if reassign_recipient {
        occupy_with_reassigned_owner(&mut mine, &recipient)
    } else {
        send(
            &mut mine.svm,
            &payer,
            None,
            tip_ata(&payer, recipient.pubkey(), mine.mint, token),
        );
        destination_for_token(mine.mint, recipient.pubkey(), token)
    };
    let payee_account = if reassign_payee {
        occupy_with_reassigned_owner(&mut mine, payee)
    } else {
        send(
            &mut mine.svm,
            &payer,
            None,
            tip_ata(&payer, payee.pubkey(), mine.mint, token),
        );
        destination_for_token(mine.mint, payee.pubkey(), token)
    };
    mine.close_proof_window(epoch);

    // A payee account at any other address is still refused.
    let mut misrouted = collect_tip(
        &recipient,
        currency,
        epoch,
        mine.mint,
        recipient.pubkey(),
        payee.pubkey(),
        token,
    );
    let stranger = funded(&mut mine);
    send(
        &mut mine.svm,
        &payer,
        None,
        tip_ata(&payer, stranger.pubkey(), mine.mint, token),
    );
    misrouted
        .accounts
        .iter_mut()
        .find(|meta| meta.pubkey == payee_account)
        .unwrap()
        .pubkey = destination_for_token(mine.mint, stranger.pubkey(), token);
    mine.svm.expire_blockhash();
    let refused = mine
        .svm
        .send_transaction(transaction(&mine.svm, &recipient, None, misrouted))
        .unwrap_err();
    assert!(
        format!("{:?}", refused.err).contains("Custom(6020)"),
        "{refused:?}"
    );
    assert_eq!(mine.state::<solana::NativeClaim>(claim).collected, 0);

    // The recipient collects (anyone may).
    let units = send(
        &mut mine.svm,
        &recipient,
        None,
        collect_tip(
            &recipient,
            currency,
            epoch,
            mine.mint,
            recipient.pubkey(),
            payee.pubkey(),
            token,
        ),
    );
    let e: solana::NativeEpoch = mine.state(epoch);
    let reward = e.budget / e.count;
    let paid = offered.min(reward);
    assert_eq!(token_amount(&mine.svm, recipient_account), reward - paid);
    assert_eq!(token_amount(&mine.svm, payee_account), paid);
    assert_eq!(mine.state::<solana::NativeClaim>(claim).collected, 1);
    assert_eq!(
        mine.state::<solana::NativeTip>(tip_terms_address(claim))
            .settled,
        1
    );
    assert_eq!(e.collected_count, e.count);
    let rent = close_epoch(&mut mine, epoch);
    println!(
        "{}",
        json!({"reassigned_owner_tipped_collect":{"open_relay":open_relay,"recipient_reassigned":reassign_recipient,
            "payee_reassigned":reassign_payee,"compute_units":units,"reward":reward,"tip_paid":paid,"epoch_rent_refunded":rent}})
    );
}

#[test]
fn open_relay_tip_collects_after_the_submitter_reassigned_its_account_owner() {
    tipped_collection_after_reassignment(151, false, true, true);
}

#[test]
fn named_payee_tip_collects_after_the_recipient_reassigned_its_account_owner() {
    tipped_collection_after_reassignment(152, true, false, false);
}
