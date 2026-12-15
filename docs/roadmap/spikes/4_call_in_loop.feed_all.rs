let mut left: u64 = food;
let mut i: u64 = 0;
/// invariant: i <= ants && left <= food && (food >= ants * ration ==> left == food - i * ration)
/// decreases: ants - i
while i < ants {
    left = feed_one(left, ration);
    i += 1;
}
left
