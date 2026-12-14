let (found, balance) = read_balance(host, account);
if !found || balance < amount {
    return (false, 0);
}
let left: u64 = balance - amount;
let saved: bool = write_balance(host, account, left);
let again: bool = write_balance(host, account, left);
(saved && again, left)
