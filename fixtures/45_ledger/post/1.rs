let (_found, before) = read_entry(host, id);
let saved: bool = write_entry(host, id, amount);
if amount > 500_000 {
    return Err(PostError::TooLarge);
}
Ok(saved && before <= amount)
