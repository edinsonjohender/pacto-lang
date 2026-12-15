let precio: u64 = coste * 1_000_000_000;
if comida < precio {
    return Err(GastarError::NoAlcanza);
}
Ok(comida - precio)
