let mut side: u64 = 0;
/// invariant: side * side <= area && side <= 1000
/// decreases: area - side * side
while (side + 1) * (side + 1) <= area {
    side += 1;
}
side
