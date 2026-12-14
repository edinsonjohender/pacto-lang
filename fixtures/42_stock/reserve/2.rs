if !shelf.open {
    return Err(ReserveError::Closed);
}
if shelf.on_hand - shelf.reserved < units {
    return Err(ReserveError::OutOfStock);
}
Ok(Shelf { reserved: shelf.reserved + units, ..shelf })
