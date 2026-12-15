if hormiga.carga || hormiga.basura {
    return Err(CambiarError::Ocupada);
}
Ok(Hormiga { tarea: Tarea { clase, busca: 0 }, ..hormiga })
