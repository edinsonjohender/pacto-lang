if pin != stored {
    return Err(LoginError::WrongPin);
}
Ok(3)
