# {name}

A Pacto project. Every directory has one owner:

| Path | Owner | Contents |
| --- | --- | --- |
| `contracts/` | you | What each operation must do. The only place where behaviour is decided |
| `contracts/shared/` | you | Types and operations meant to be used by other modules |
| `contracts/errors/` | you | The single list of errors operations may return |
| `impl/` | Pacto | Generated Rust, proved against the contracts. Never edited by hand |
| `shell/` | you | Ordinary Rust: input, output, logging. Everything that touches the outside world. A call outside a contract is answered with `Error::Rejected` |
| `pacto.lock` | Pacto | What was accepted for each operation. Committed |
| `.pacto/` | Pacto | Attempts and metrics. Not committed |

```sh
pacto check .            # contracts, generated code untouched, no secrets in the repository
pacto map .              # what exists and what depends on what
pacto build .            # write or refresh impl/ ; nothing is written unless every operation is proved
cargo run -p {name}-shell -- 1000 300 250
```
