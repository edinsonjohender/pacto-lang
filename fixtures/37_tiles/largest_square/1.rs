let mut side: u64 = 0;
/// invariant: side <= 1000
/// decreases: 1000 - side
while side < 1000 && side * side < area {
    side += 1;
}
side
