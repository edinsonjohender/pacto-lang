let mut after = brood;
if new == 0 {
    return after;
}
let n: usize = brood.len();
if n > 0 && brood[n - 1].age < window {
    after[n - 1].count += new;
} else {
    after.push(Batch { age: 0, count: new });
}
after
