let at = now(host);
match check_pin(pin, stored, tries) {
    Ok(left) => {
        let _done: bool = audit(host, 1, at);
        Ok(left)
    }
    Err(CheckPinError::WrongPin) => {
        let _done: bool = audit(host, 2, at);
        Err(LoginError::WrongPin)
    }
}
