let first: usize = n as usize;
let mut gone: u64 = 0;
let mut i: usize = 0;
/// invariant: i <= len(brood) && gone == sum(k in 0 .. i: brood[k].count)
/// decreases: len(brood) - i
while i < brood.len() {
    gone += brood[i].count as u64;
    i += 1;
}
let mut after = Brood::new();
/// invariant: i >= first && i <= len(brood) && len(after) == i - first
/// invariant: all(k in 0 .. i - first: after[k].age == brood[k + first].age && after[k].count == brood[k + first].count)
/// invariant: sum(k in 0 .. len(after): after[k].count) == sum(k in first .. i: brood[k].count)
/// decreases: len(brood) - i
while i < brood.len() {
    after.push(brood[i]);
    i += 1;
}
(after, gone)
