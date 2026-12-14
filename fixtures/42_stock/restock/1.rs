let mut after = shelf;
/// invariant: after.on_hand >= shelf.on_hand
/// decreases: target - after.on_hand
while after.on_hand < target {
    after.on_hand += crate_size;
}
after
