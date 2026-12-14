if balance < amount {
    return Err(WithdrawError::InsufficientBalance);
}
if withdrawn_today + amount > daily_limit {
    return Err(WithdrawError::LimitExceeded);
}
Ok((balance - amount, withdrawn_today + amount))
