let a: u128 = cuantas as u128 * tasa as u128;
let producto: u128 = a.saturating_mul(dias as u128);
(producto.saturating_add(500000) / 1000000).min(u64::MAX as u128) as u64
