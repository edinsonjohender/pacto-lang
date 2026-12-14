if amount > 500_000 {
    return Err(PostError::TooLarge);
}
let (_found, before) = read_entry(host, id);
let saved: bool = write_entry(host, id, amount);
Ok(saved && before <= amount)
