let total: u64 = w1 + w2 + w3;
let p1: u64 = amount * w1 / total;
let p2: u64 = amount * w2 / total;
if p1 + p2 > amount {
    return (p1, p2, 0);
}
(p1, p2, amount - p1 - p2)
