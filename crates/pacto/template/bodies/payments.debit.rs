let charged = money::fee(amount, rate);
if balance < amount + charged {
    return Err(DebitError::InsufficientBalance);
}
Ok(balance - amount - charged)
