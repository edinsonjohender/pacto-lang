let wide: i128 = a as i128 - b as i128;
if wide > i64::MAX as i128 || wide < i64::MIN as i128 {
    Err(SignedDiffError::Overflow)
} else {
    Ok(wide as i64)
}
