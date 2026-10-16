//! Conditional syscall diagnostic; excluded from the default deployable software ELF.
use crate::MiningError;
use anchor_lang::prelude::*;
use solana_big_mod_exp::big_mod_exp;

fn exponentiate(base: &[u8], exponent: &[u8], modulus: &[u8]) -> Result<Vec<u8>> {
    big_mod_exp(base, exponent, modulus).ok_or_else(|| MiningError::InvalidOperand.into())
}

fn decrement(bytes: &mut [u8], mut value: u8) {
    for byte in bytes {
        let (next, borrowed) = byte.overflowing_sub(value);
        *byte = next;
        value = u8::from(borrowed);
        if value == 0 {
            break;
        }
    }
}

fn increment(bytes: &mut [u8], mut value: u8) {
    for byte in bytes {
        let (next, carried) = byte.overflowing_add(value);
        *byte = next;
        value = u8::from(carried);
        if value == 0 {
            break;
        }
    }
}

fn shift_right(bytes: &mut [u8]) {
    let mut carry = 0;
    for byte in bytes.iter_mut().rev() {
        let next = *byte & 1;
        *byte = (*byte >> 1) | (carry << 7);
        carry = next;
    }
}

fn shift_left(bytes: &mut [u8]) {
    let mut carry = 0;
    for byte in bytes {
        let next = *byte >> 7;
        *byte = (*byte << 1) | carry;
        carry = next;
    }
}

fn less_or_equal(a: &[u8], b: &[u8]) -> bool {
    a.iter().rev().cmp(b.iter().rev()).is_le()
}

fn subtract(a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut borrow = false;
    a.iter()
        .zip(b)
        .map(|(&x, &y)| {
            let (difference, first) = x.overflowing_sub(y);
            let (difference, second) = difference.overflowing_sub(u8::from(borrow));
            borrow = first || second;
            difference
        })
        .collect()
}

fn canonical(value: Vec<u8>, modulus: &[u8]) -> Vec<u8> {
    let negative = subtract(modulus, &value);
    if less_or_equal(&value, &negative) {
        value
    } else {
        negative
    }
}

fn product(a: &[u8], b: &[u8]) -> Vec<u8> {
    let limbs = |bytes: &[u8]| -> Vec<u64> {
        bytes
            .chunks_exact(8)
            .map(|chunk| u64::from_le_bytes(chunk.try_into().unwrap()))
            .collect()
    };
    let a = limbs(a);
    let b = limbs(b);
    let mut result = vec![0u64; a.len() + b.len()];
    for (i, left) in a.iter().enumerate() {
        let mut carry = 0u128;
        for (j, right) in b.iter().enumerate() {
            let value = u128::from(*left) * u128::from(*right) + u128::from(result[i + j]) + carry;
            result[i + j] = value as u64;
            carry = value >> 64;
        }
        result[i + b.len()] = carry as u64;
    }
    result.into_iter().flat_map(u64::to_le_bytes).collect()
}

/// Reduction by an even divisor using its odd part and the retained low bits.
fn reduce_even(input: &[u8], divisor: &[u8]) -> Result<Vec<u8>> {
    let mut odd = divisor.to_vec();
    let mut shifted = input.to_vec();
    let mut zeros = 0usize;
    while odd[0] & 1 == 0 {
        shift_right(&mut odd);
        shift_right(&mut shifted);
        zeros += 1;
        require!(zeros < divisor.len() * 8, MiningError::InvalidOperand);
    }
    let mut residue = exponentiate(&shifted, &[1], &odd)?;
    for _ in 0..zeros {
        shift_left(&mut residue);
    }
    for bit in 0..zeros {
        residue[bit / 8] |= input[bit / 8] & (1 << (bit % 8));
    }
    Ok(residue)
}

fn primality(candidate: &[u8], rounds: u64) -> Result<()> {
    require!(
        candidate[31] & 128 != 0 && candidate[0] & 3 == 3,
        MiningError::InvalidPrime
    );
    require!(rounds > 0 && rounds <= 64, MiningError::InvalidPrime);
    let mut d = candidate.to_vec();
    decrement(&mut d, 1);
    let minus_one = d.clone();
    shift_right(&mut d);
    let mut divisor = candidate.to_vec();
    decrement(&mut divisor, 3);
    let mut candidate_be = candidate.to_vec();
    candidate_be.reverse();
    for round in 0..rounds {
        let mut round_be = [0u8; 32];
        round_be[24..].copy_from_slice(&round.to_be_bytes());
        let first = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[0]]);
        let second = solana_keccak_hasher::hashv(&[b"PERP-mr", &candidate_be, &round_be, &[1]]);
        let mut wide = [first.as_ref(), second.as_ref()].concat();
        wide.reverse();
        let mut witness = reduce_even(&wide, &divisor)?;
        increment(&mut witness, 2);
        let result = exponentiate(&witness, &d, candidate)?;
        let one = result[0] == 1 && result[1..].iter().all(|byte| *byte == 0);
        require!(one || result == minus_one, MiningError::InvalidPrime);
    }
    Ok(())
}

pub(crate) fn verify_equation(data: &[u8; 1072]) -> Result<()> {
    let n = &data[..256];
    let g = &data[256..512];
    let y = &data[512..768];
    let pi = &data[768..1024];
    let ell = &data[1024..1056];
    let steps = u64::from_le_bytes(data[1056..1064].try_into().unwrap());
    let rounds = u64::from_le_bytes(data[1064..].try_into().unwrap());
    require!(
        n[255] & 128 != 0 && n[0] & 1 != 0,
        MiningError::InvalidOperand
    );
    require!(
        less_or_equal(g, n) && less_or_equal(y, n) && less_or_equal(pi, n),
        MiningError::InvalidOperand
    );
    primality(ell, rounds)?;
    let r = exponentiate(&[2], &steps.to_le_bytes(), ell)?;
    let first = exponentiate(pi, ell, n)?;
    let second = exponentiate(g, &r, n)?;
    let multiplied = product(&first, &second);
    let checked = canonical(exponentiate(&multiplied, &[1], n)?, n);
    require!(checked.as_slice() == y, MiningError::InvalidProof);
    Ok(())
}
