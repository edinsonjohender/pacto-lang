if withdrawn_today > daily_limit || amount >= daily_limit - withdrawn_today {
    return Err(WithdrawError::LimitExceeded);
}
if balance < amount {
    return Err(WithdrawError::InsufficientBalance);
}
Ok((balance - amount, withdrawn_today + amount))
