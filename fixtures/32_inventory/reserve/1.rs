if stock < quantity {
    Err(ReserveError::OutOfStock)
} else {
    Ok(stock - quantity)
}
