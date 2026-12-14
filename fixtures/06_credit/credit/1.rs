if balance + amount > limit {
    Err(CreditError::LimitExceeded)
} else {
    Ok(balance + amount)
}
