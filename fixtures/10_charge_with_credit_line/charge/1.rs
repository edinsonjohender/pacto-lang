let updated = balance - amount;
if updated < -line {
    Err(ChargeError::CreditLineExceeded)
} else {
    Ok(updated)
}
