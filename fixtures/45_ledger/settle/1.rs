let entry: bool = write_entry(host, id, amount);
let audit: bool = write_audit(host, id);
entry && audit
