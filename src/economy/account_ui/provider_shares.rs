use crate::economy::{
    account_ui::ShareChange,
    journal::{edge::EdgeView, ledger::DomainError},
    ratio::Ratio,
};

pub(super) fn fraction(view: &EdgeView) -> Result<Option<Ratio>, DomainError> {
    if view.supply.0 == 0 {
        return Ok(None);
    }
    Ok(Some(Ratio::new(
        i128::from(view.eligible.0),
        i128::from(view.supply.0),
    )?))
}

pub(super) fn change(
    previous: &EdgeView,
    current: &EdgeView,
    mixed: bool,
) -> Result<(Option<Ratio>, Option<ShareChange>), DomainError> {
    let (Some(before), Some(after)) = (fraction(previous)?, fraction(current)?) else {
        return Ok((None, None));
    };
    let bp = Ratio::integer(10_000);
    let total = after.checked_sub(before)?.checked_mul(bp)?;
    if mixed {
        return Ok((Some(total), None));
    }
    let own = Ratio::new(
        i128::from(current.eligible.0) - i128::from(previous.eligible.0),
        i128::from(current.supply.0),
    )?
    .checked_mul(bp)?;
    let dilution = total.checked_sub(own)?;
    Ok((
        Some(total),
        Some(ShareChange {
            own_credit: own,
            kappa_one_dilution: dilution,
            boost_dilution: Ratio::ZERO,
            coupon_dilution: Ratio::ZERO,
        }),
    ))
}
