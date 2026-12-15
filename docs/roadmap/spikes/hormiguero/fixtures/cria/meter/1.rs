let mut despues = tandas;
if nuevas == 0 {
    return despues;
}
let n: usize = tandas.len();
if n > 0 && tandas[n - 1].edad < ventana {
    despues[n - 1].cantidad += nuevas;
} else {
    despues.push(Tanda { edad: 0, cantidad: nuevas });
}
despues
