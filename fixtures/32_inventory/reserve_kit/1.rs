match reserve(stock_a, quantity) {
    Ok(left_a) => Ok((left_a, stock_b - quantity)),
    Err(ReserveError::OutOfStock) => Err(ReserveKitError::OutOfStock),
}
