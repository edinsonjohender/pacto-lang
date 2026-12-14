let left_a = match reserve(stock_a, quantity) {
    Ok(left) => left,
    Err(ReserveError::OutOfStock) => return Err(ReserveKitError::OutOfStock),
};
match reserve(stock_b, quantity) {
    Ok(left_b) => Ok((left_a, left_b)),
    Err(ReserveError::OutOfStock) => Err(ReserveKitError::OutOfStock),
}
