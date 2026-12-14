let mut after = shelf;
/// invariant: after.on_hand >= shelf.on_hand && after.reserved == shelf.reserved && after.open == shelf.open
/// invariant: after.on_hand < target + crate_size || after.on_hand == shelf.on_hand
/// invariant: after.on_hand <= 1001000
/// decreases: target - after.on_hand
while after.on_hand < target {
    after.on_hand += crate_size;
}
after
