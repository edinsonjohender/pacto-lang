let interest: u64 = account.balance * rate_bp / 10_000;
let grown: u64 = account.balance + interest;
if grown > account.limit {
    return (Account { balance: account.limit, ..account }, grown - account.limit);
}
(Account { balance: grown, ..account }, 0)
