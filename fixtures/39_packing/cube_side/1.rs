let mut side: u64 = 0;
/// invariant: side * side * side <= boxes && side <= 100
/// decreases: 100 - side
while (side + 1) * (side + 1) * (side + 1) <= boxes {
    side += 1;
}
side
