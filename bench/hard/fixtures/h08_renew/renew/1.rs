let at = now(host);
if at < issued {
    return Err(RenewError::ClockWentBack);
}
if at - issued > ttl {
    return Err(RenewError::Expired);
}
Ok(at + ttl)
