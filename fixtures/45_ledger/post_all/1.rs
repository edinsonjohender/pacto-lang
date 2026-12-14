let one: bool = write_entry(host, first, amount);
if !both {
    return one;
}
let two: bool = write_entry(host, second, amount);
one && two
