if source < amount {
    return Err(TransferError::InsufficientBalance);
}
Ok((source - amount, target + amount))
