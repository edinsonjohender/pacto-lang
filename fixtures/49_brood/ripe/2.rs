let mut n: usize = 0;
/// invariant: n <= len(brood) && all(k in 0 .. n: brood[k].age >= lasts)
/// decreases: len(brood) - n
while n < brood.len() && brood[n].age >= lasts {
    n += 1;
}
n as u64
