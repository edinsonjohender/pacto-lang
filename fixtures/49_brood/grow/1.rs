let mut after = brood;
let mut i: usize = 0;
/// invariant: i <= len(brood) && len(after) == len(brood)
/// invariant: all(k in 0 .. i: after[k].count == brood[k].count && after[k].age >= brood[k].age)
/// invariant: all(k in 0 .. i where brood[k].age + days <= 18446744073709551615: after[k].age == brood[k].age + days)
/// invariant: all(k in 0 .. i where brood[k].age + days > 18446744073709551615: after[k].age == 18446744073709551615)
/// invariant: all(k in i .. len(brood): after[k].count == brood[k].count && after[k].age == brood[k].age)
/// decreases: len(brood) - i
while i < brood.len() {
    after[i].age = brood[i].age.saturating_add(days);
    i += 1;
}
after
