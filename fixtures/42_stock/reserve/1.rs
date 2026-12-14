if shelf.on_hand - shelf.reserved < units {
    return Err(ReserveError::OutOfStock);
}
if !shelf.open {
    return Err(ReserveError::Closed);
}
Ok(Shelf { reserved: shelf.reserved + units, ..shelf })
