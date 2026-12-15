let wide: u128 = (a as u128) * (b as u128) + (c as u128) / 2;
let exact: u128 = wide / (c as u128);
if exact > u64::MAX as u128 {
    u64::MAX
} else {
    exact as u64
}
