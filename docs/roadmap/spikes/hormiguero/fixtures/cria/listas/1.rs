let mut n: usize = 0;
/// invariant: n <= len(tandas) && all(k in 0 .. n: tandas[k].edad >= dura)
/// decreases: len(tandas) - n
while n < tandas.len() && tandas[n].edad >= dura {
    n += 1;
}
n as u64
