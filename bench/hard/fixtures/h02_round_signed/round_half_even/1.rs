let whole: i64 = milli / 10;
let rest: i64 = milli % 10;
if rest > 5 || (rest == 5 && whole % 2 != 0) {
    return whole + 1;
}
if rest < -5 || (rest == -5 && whole % 2 != 0) {
    return whole - 1;
}
whole
