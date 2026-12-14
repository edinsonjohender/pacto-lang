if amount > paid - refunded {
    Err(RefundError::ExceedsPayment)
} else {
    Ok(refunded + amount)
}
