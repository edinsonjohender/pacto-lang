if amount > account.limit - account.balance {
    return Err(DepositError::LimitExceeded);
}
Ok(Account { balance: account.balance + amount, ..account })
