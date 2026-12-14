if account.balance < amount {
    return Err(WithdrawError::InsufficientBalance);
}
let mut after = account;
after.balance -= amount;
Ok(after)
