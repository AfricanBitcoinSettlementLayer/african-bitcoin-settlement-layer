//! The amount a ruling for the payer refunds.
//!
//! A case ends in one of two ways only: the payer is refunded, or is not. A
//! refund is always the order's full sats principal. The only thing
//! subtracted is a refund already confirmed on Bitcoin for the same order, so
//! nothing is paid twice. There is no partial refund and no conversion from
//! fiat.

/// The amount is not one a ruling can refund.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InvalidRefund;

/// What a ruling for the payer refunds: the principal, less any refund for
/// the same order already confirmed on Bitcoin.
///
/// # Errors
/// [`InvalidRefund`] for a zero principal, or a confirmed refund larger than
/// it.
pub fn refund_award_sats(
    principal_sats: u64,
    confirmed_refund_sats: u64,
) -> Result<u64, InvalidRefund> {
    if principal_sats == 0 || confirmed_refund_sats > principal_sats {
        return Err(InvalidRefund);
    }
    Ok(principal_sats - confirmed_refund_sats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refund_is_the_whole_principal_and_never_more() {
        assert_eq!(refund_award_sats(5_000, 0), Ok(5_000));
        assert_eq!(refund_award_sats(5_000, 5_000), Ok(0));
        assert_eq!(refund_award_sats(5_000, 5_001), Err(InvalidRefund));
        assert_eq!(refund_award_sats(0, 0), Err(InvalidRefund));
    }
}
