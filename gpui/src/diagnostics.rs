use std::fs::File;
use std::io::{self, Write as _};
use std::path::Path;
use std::sync::Mutex;

pub(crate) fn install() -> io::Result<()> {
    record_exit("running")?;
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("checkpoint-panic.log");
    let log = Mutex::new(File::create(path)?);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        match log.lock() {
            Ok(mut log) => {
                if let Err(error) = writeln!(log, "{info}") {
                    eprintln!("Cannot record the integration probe panic: {error}");
                }
            }
            Err(error) => eprintln!("Cannot lock the integration probe panic log: {error}"),
        }
        previous(info);
    }));
    Ok(())
}

pub(crate) fn record_exit(status: &str) -> io::Result<()> {
    std::fs::write(Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("checkpoint-exit.log"), status)
}
