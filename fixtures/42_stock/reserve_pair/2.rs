if !first.open || !second.open {
    return Err(ReservePairError::Closed);
}
let a = match reserve(first, units) {
    Ok(shelf) => shelf,
    Err(ReserveError::Closed) => return Err(ReservePairError::Closed),
    Err(ReserveError::OutOfStock) => return Err(ReservePairError::OutOfStock),
};
match reserve(second, units) {
    Ok(b) => Ok((a, b)),
    Err(ReserveError::Closed) => Err(ReservePairError::Closed),
    Err(ReserveError::OutOfStock) => Err(ReservePairError::OutOfStock),
}
