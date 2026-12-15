let mut despues = tandas;
let mut i: usize = 0;
/// invariant: i <= len(tandas) && len(despues) == len(tandas)
/// invariant: all(k in 0 .. i: despues[k].cantidad == tandas[k].cantidad && despues[k].edad >= tandas[k].edad)
/// invariant: all(k in 0 .. i where tandas[k].edad + dias <= 18446744073709551615: despues[k].edad == tandas[k].edad + dias)
/// invariant: all(k in 0 .. i where tandas[k].edad + dias > 18446744073709551615: despues[k].edad == 18446744073709551615)
/// invariant: all(k in i .. len(tandas): despues[k].cantidad == tandas[k].cantidad && despues[k].edad == tandas[k].edad)
/// decreases: len(tandas) - i
while i < tandas.len() {
    despues[i].edad = tandas[i].edad.saturating_add(dias);
    i += 1;
}
despues
