let suma: u128 = (reserva as u128) + (hormiga.lleva as u128);
let queda: u64 = if suma > 18_000_000_000_000_000_000 { 18_000_000_000_000_000_000 } else { suma as u64 };
(Hormiga { carga: false, lleva: 0, ..hormiga }, queda)
