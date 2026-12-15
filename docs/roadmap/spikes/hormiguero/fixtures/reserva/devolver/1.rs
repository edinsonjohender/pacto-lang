let suma: u128 = (comida as u128) + (cantidad as u128) * 1_000_000_000;
if suma > 18_000_000_000_000_000_000 {
    return 18_000_000_000_000_000_000;
}
suma as u64
