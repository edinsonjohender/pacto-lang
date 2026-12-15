if hormiga.tarea.clase != 0 {
    return Err(RecogerError::NoForrajea);
}
if hormiga.carga || hormiga.tarea.busca > 0 {
    return Err(RecogerError::Ocupada);
}
Ok(Hormiga { carga: true, lleva: bocado, ..hormiga })
