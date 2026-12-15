if new >= old {
    let up: u128 = ((new - old) as u128) * 10_000 / (old as u128);
    return up as i64;
}
let down: u64 = (old - new) * 10_000 / old;
-(down as i64)
