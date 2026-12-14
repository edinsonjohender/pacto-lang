if amount > limit - balance {
    Err(CreditError::LimitExceeded)
} else {
    Ok(balance + amount)
}
