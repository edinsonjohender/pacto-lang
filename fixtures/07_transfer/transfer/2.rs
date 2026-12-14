if source < amount {
    return Err(TransferError::InsufficientBalance);
}
if amount > u64::MAX - target {
    return Err(TransferError::Overflow);
}
Ok((source - amount, target + amount))
