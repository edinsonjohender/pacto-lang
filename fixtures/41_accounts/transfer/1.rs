let from = match withdraw(source, amount) {
    Ok(account) => account,
    Err(WithdrawError::InsufficientBalance) => return Err(TransferError::InsufficientBalance),
};
match deposit(target, amount) {
    Ok(to) => Ok((from, to)),
    Err(DepositError::LimitExceeded) => Err(TransferError::LimitExceeded),
}
