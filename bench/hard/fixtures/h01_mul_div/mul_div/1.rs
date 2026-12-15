let wide: u128 = (a as u128) * (b as u128) / (c as u128);
if wide > (u64::MAX as u128) {
    return Err(MulDivError::Overflow);
}
Ok(wide as u64)
