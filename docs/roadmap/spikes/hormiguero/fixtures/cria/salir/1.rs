let primeras: usize = n as usize;
let mut fuera: u64 = 0;
let mut i: usize = 0;
/// invariant: i <= primeras && fuera == sum(k in 0 .. i: tandas[k].cantidad)
/// decreases: primeras - i
while i < primeras {
    fuera += tandas[i].cantidad as u64;
    i += 1;
}
let mut despues = Tandas::new();
/// invariant: i >= primeras && i <= len(tandas) && len(despues) == i - primeras
/// invariant: all(k in 0 .. i - primeras: despues[k].edad == tandas[k + primeras].edad && despues[k].cantidad == tandas[k + primeras].cantidad)
/// invariant: sum(k in 0 .. len(despues): despues[k].cantidad) == sum(k in primeras .. i: tandas[k].cantidad)
/// decreases: len(tandas) - i
while i < tandas.len() {
    despues.push(tandas[i]);
    i += 1;
}
(despues, fuera)
