let (found, balance) = read_balance(host, account);
if !found {
    return Err(PayError::UnknownAccount);
}
let paid: u64 = price + price / 100 + 1;
if balance < paid {
    return Err(PayError::InsufficientFunds);
}
let left: u64 = balance - paid;
let saved: bool = write_balance(host, account, left);
Ok((saved, paid, left))
