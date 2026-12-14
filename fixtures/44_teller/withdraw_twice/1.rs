let (first, _left) = withdraw(host, account, amount);
if !first {
    return false;
}
let (second, _rest) = withdraw(host, account, amount);
second
