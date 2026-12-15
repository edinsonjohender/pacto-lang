let mut total: u64 = 0;
let mut i: usize = 0;
/// invariant: i <= len(brood) && total == sum(k in 0 .. i: brood[k].count)
/// decreases: len(brood) - i
while i < brood.len() {
    total += brood[i].count as u64;
    i += 1;
}
total
