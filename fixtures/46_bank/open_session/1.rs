if code != 7 {
    return Err(OpenSessionError::Denied);
}
Ok(true)
