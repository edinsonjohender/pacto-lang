let mut units: u64 = 0;
let mut spent: u64 = 0;
/// invariant: spent <= budget
/// decreases: budget - spent
while units + 1 <= budget - spent {
    units += 1;
    spent += units;
}
units
