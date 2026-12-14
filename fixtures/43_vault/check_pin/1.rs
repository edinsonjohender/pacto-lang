if pin != stored {
    return Err(CheckPinError::WrongPin);
}
Ok(2 - tries)
