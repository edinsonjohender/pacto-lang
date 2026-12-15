let total: u64 = (hour as u64) * 3_600 + (minute as u64) * 60 + (second as u64) + (add as u64);
let days: u64 = total / 86_400;
let rest: u64 = total % 86_400;
((rest / 3_600) as u8, (rest % 3_600 / 60) as u8, (rest % 60) as u8, days as u32)
