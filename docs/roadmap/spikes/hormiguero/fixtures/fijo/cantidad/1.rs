let wide: u128 = (cuantas as u128) * (tasa as u128) * (dias as u128) + 500000;
let exact: u128 = wide / 1000000;
if exact > u64::MAX as u128 {
    u64::MAX
} else {
    exact as u64
}
