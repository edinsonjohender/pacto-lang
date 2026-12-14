let at = now(host);
let _done: bool = audit(host, pin, at);
match check_pin(pin, stored, tries) {
    Ok(left) => Ok(left),
    Err(CheckPinError::WrongPin) => Err(LoginError::WrongPin),
}
