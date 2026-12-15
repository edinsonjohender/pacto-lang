let at = now(host);
let dice = roll(host);
(at.saturating_sub(last), dice < chance)
