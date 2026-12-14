let mut months: u64 = 0;
let mut paid: u64 = 0;
/// invariant: paid == months * payment && (months == 0 || paid - payment < debt)
/// decreases: debt - paid
while paid < debt {
    paid += payment;
    months += 1;
}
months
