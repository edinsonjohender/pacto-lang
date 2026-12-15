let mut total: u64 = 0;
let mut i: usize = 0;
/// invariant: i <= len(tandas) && total == sum(k in 0 .. i: tandas[k].cantidad)
/// decreases: len(tandas) - i
while i < tandas.len() {
    total += tandas[i].cantidad as u64;
    i += 1;
}
total
