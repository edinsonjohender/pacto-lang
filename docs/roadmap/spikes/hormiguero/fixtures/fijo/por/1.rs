if c == 0 {
    return 0;
}
let producto: u128 = (a as u128).saturating_mul(b as u128);
(producto.saturating_add(c as u128 / 2) / c as u128).min(u64::MAX as u128) as u64
