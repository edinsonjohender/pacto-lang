//! The shell: everything that touches the outside world. Written by hand, not verified by Pacto.

mod handlers;
mod logging;

fn main() {
    let log = logging::Logger::stderr();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match handlers::debit(&args) {
        Ok(updated) => println!("{updated}"),
        Err(failure) => {
            log.error(failure.code(), &failure);
            std::process::exit(1);
        }
    }
}
