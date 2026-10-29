//! Private entropy control, exercised only through the actual public wallet journeys.
use super::{Economy, EconomyError};
use crate::{
    american_roulette::{economy as roulette, rules::Bet},
    economy::{
        adapter::{NativePlay, Wallet},
        clock::{ScriptedClock, UnixTime},
        run_draw::NativeInputs,
        run_pricing::RunPolicy,
        run_session::RunError,
    },
};

fn wallet() -> Wallet {
    Wallet::new(Economy::genesis(ScriptedClock::at(UnixTime(1_792_152_000))).unwrap())
}

fn play(wallet: &Wallet, stake: i64) -> Result<NativePlay, EconomyError> {
    wallet.play_recoverable(
        roulette::request([(&Bet::Black, &stake)]),
        NativeInputs::FreshIndependent,
    )
}

#[test]
fn ordinary_and_durable_owners_use_os_entropy_but_qualification_does_not() {
    use crate::economy::{owner::QualificationSeed, quote::policy::Profile};
    let clock = ScriptedClock::at(UnixTime(1_792_152_000));
    let path = std::env::temp_dir().join(format!("edge-os-mode-{}.jsonl", std::process::id()));
    assert!(!path.exists());
    for owner in [
        Economy::genesis(clock.clone()).unwrap(),
        Economy::genesis_on(Profile::Testnet, clock.clone()).unwrap(),
        Economy::genesis_on(Profile::Mainnet, clock.clone()).unwrap(),
        Economy::open(&path, clock.clone()).unwrap(),
    ] {
        let wallet = Wallet::new(owner);
        let before = wallet.economy().history().unwrap().to_vec();
        wallet.economy_mut().native_entropy.set(Some(Err(())));
        assert!(matches!(
            play(&wallet, 100),
            Err(EconomyError::NativeEntropyUnavailable)
        ));
        assert_eq!(wallet.economy().history().unwrap(), before);
    }
    let reopened = Wallet::new(Economy::open(&path, clock.clone()).unwrap());
    reopened.economy_mut().native_entropy.set(Some(Err(())));
    assert!(matches!(
        play(&reopened, 100),
        Err(EconomyError::NativeEntropyUnavailable)
    ));
    let qualification = Wallet::new(
        Economy::genesis_qualification(clock, QualificationSeed::new([43; 32])).unwrap(),
    );
    qualification
        .economy_mut()
        .native_entropy
        .set(Some(Err(())));
    assert!(matches!(
        play(&qualification, 100),
        Ok(NativePlay::Settled(_))
    ));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn refused_admission_preserves_entropy_and_failures_or_collisions_never_accept() {
    let wallet = wallet();
    wallet.economy_mut().native_entropy.set(Some(Err(())));
    assert!(matches!(play(&wallet, 100_010), Ok(NativePlay::Refused(_))));
    let before = wallet.economy().journal().checkpoint().unwrap();
    assert!(matches!(
        play(&wallet, 100),
        Err(EconomyError::NativeEntropyUnavailable)
    ));
    assert_eq!(wallet.economy().journal().checkpoint().unwrap(), before);
    wallet.economy_mut().native_entropy.set(Some(Ok(18)));
    let NativePlay::Settled(first) = play(&wallet, 100).unwrap() else {
        panic!("funded book");
    };
    let before = wallet.economy().journal().checkpoint().unwrap();
    wallet.economy_mut().native_entropy.set(Some(Ok(18)));
    assert!(matches!(
        play(&wallet, 100),
        Err(EconomyError::NativeEntropyUnavailable)
    ));
    assert_eq!(wallet.economy().journal().checkpoint().unwrap(), before);
    wallet.economy_mut().native_entropy.set(Some(Err(())));
    assert_eq!(wallet.resume_draw(first.book).unwrap().payout, first.payout);
    assert_eq!(wallet.economy().journal().checkpoint().unwrap(), before);
    assert!(matches!(
        play(&wallet, 100),
        Err(EconomyError::NativeEntropyUnavailable)
    ));
    wallet.economy_mut().native_entropy.set(Some(Ok(19)));
    assert!(matches!(play(&wallet, 100), Ok(NativePlay::Settled(_))));
}

#[test]
fn run_entropy_failure_keeps_the_capability_and_full_future_reservation() {
    let wallet = wallet();
    let request = roulette::request([(&Bet::Black, &100)]);
    wallet
        .start_run(&request, &RunPolicy::new(vec![1; 3], None, None).unwrap())
        .unwrap();
    let token = wallet.next_run_round().unwrap().unwrap();
    let before = wallet.economy().journal().checkpoint().unwrap();
    let available = wallet.available();
    wallet.economy_mut().native_entropy.set(Some(Err(())));
    let result = wallet.play_recoverable_run_round(token.clone(), NativeInputs::FreshIndependent);
    assert!(matches!(
        result,
        Err(RunError::Economy(EconomyError::NativeEntropyUnavailable))
    ));
    assert_eq!(wallet.available(), available);
    assert_eq!(wallet.economy().journal().checkpoint().unwrap(), before);
    assert_eq!(wallet.next_run_round().unwrap().unwrap(), token);
    wallet.economy_mut().native_entropy.set(Some(Ok(31)));
    assert!(matches!(
        wallet.play_recoverable_run_round(token, NativeInputs::FreshIndependent),
        Ok(NativePlay::Settled(_))
    ));
    assert_eq!(
        wallet.next_run_round().unwrap().unwrap().reference().index,
        2
    );
}
