if units > (u64::MAX - cents) / 100 {
    Err(FromUnitsError::Overflow)
} else {
    Ok(units * 100 + cents)
}
