if source.balance < amount {
    return Err(MoveMoneyError::InsufficientBalance);
}
if target.balance + amount > target.limit {
    return Err(MoveMoneyError::LimitExceeded);
}
let mut debited = source;
debited.balance -= amount;
let mut credited = target;
credited.balance += amount;
Ok((debited, credited, debited.balance))
