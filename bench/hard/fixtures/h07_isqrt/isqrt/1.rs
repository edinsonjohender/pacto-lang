let mut low: u64 = 0;
let mut high: u64 = 1_000_001;
/// invariant: low * low <= n && n < high * high && low < high && high <= 1_000_001
/// decreases: high - low
while high - low > 1 {
    let middle: u64 = low + (high - low) / 2;
    if middle * middle <= n {
        low = middle;
    } else {
        high = middle;
    }
}
low
