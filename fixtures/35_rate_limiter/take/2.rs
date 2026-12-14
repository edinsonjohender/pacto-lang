let available = refill(tokens, capacity, elapsed, rate);
if available < cost {
    Err(TakeError::Throttled)
} else {
    Ok(available - cost)
}
