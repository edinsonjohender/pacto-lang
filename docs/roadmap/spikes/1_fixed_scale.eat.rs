if ration == 0 {
    return (food, ants);
}
let can: u64 = food / ration;
let fed: u64 = can.min(ants);
(food - fed * ration, fed)
