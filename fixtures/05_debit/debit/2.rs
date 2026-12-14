if balance < amount {
    return Err(DebitError::InsufficientBalance);
}
Ok(balance - amount)
