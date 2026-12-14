let q = milli / 10;
let r = milli % 10;
if r > 5 || (r == 5 && q % 2 == 1) {
    q + 1
} else {
    q
}
