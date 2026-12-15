if edad_forrajera >= vida {
    return Err(RevisarError::NadieSale);
}
if amanece >= anochece {
    return Err(RevisarError::SinDia);
}
Ok(anochece - amanece)
