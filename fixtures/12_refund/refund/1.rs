if refunded + amount > paid {
    Err(RefundError::ExceedsPayment)
} else {
    Ok(refunded + amount)
}
