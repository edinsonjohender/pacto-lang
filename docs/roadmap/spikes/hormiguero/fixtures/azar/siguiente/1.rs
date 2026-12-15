let mut x: u64 = estado;
x ^= x >> 12;
x ^= x << 25;
x ^= x >> 27;
(x, x.wrapping_mul(2685821657736338717))
