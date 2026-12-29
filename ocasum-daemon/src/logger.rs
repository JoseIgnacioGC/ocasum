use crate::config::logs_dir;
use std::fs;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Once, OnceLock};
use tracing_appender::non_blocking::{NonBlocking, WorkerGuard};
use tracing_subscriber::fmt::MakeWriter;

static LOGGING_ENABLED: AtomicBool = AtomicBool::new(false);
static APPENDER: OnceLock<(NonBlocking, WorkerGuard)> = OnceLock::new();
static INIT: Once = Once::new();

enum EitherWriter {
    Enabled(NonBlocking),
    Disabled(io::Sink),
}

impl Write for EitherWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            EitherWriter::Enabled(w) => w.write(buf),
            EitherWriter::Disabled(s) => s.write(buf),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            EitherWriter::Enabled(w) => w.flush(),
            EitherWriter::Disabled(s) => s.flush(),
        }
    }
}

#[derive(Clone, Copy)]
struct GatedMakeWriter;

impl<'a> MakeWriter<'a> for GatedMakeWriter {
    type Writer = EitherWriter;

    fn make_writer(&'a self) -> Self::Writer {
        if LOGGING_ENABLED.load(Ordering::Relaxed) {
            if let Some((nb, _)) = APPENDER.get() {
                return EitherWriter::Enabled(nb.clone());
            }
        }
        EitherWriter::Disabled(io::sink())
    }
}

fn ensure_initialized() {
    let dir = logs_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let _ = APPENDER.get_or_init(|| {
        let file_appender = tracing_appender::rolling::daily(&dir, "ocasum-daemon.log");
        tracing_appender::non_blocking(file_appender)
    });
    INIT.call_once(|| {
        let _ = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_target(false)
            .with_writer(GatedMakeWriter)
            .try_init();
    });
}

pub fn set_enabled(enabled: bool) {
    if enabled {
        ensure_initialized();
    }
    LOGGING_ENABLED.store(enabled, Ordering::Relaxed);
}

pub fn log(message: &str) {
    if !LOGGING_ENABLED.load(Ordering::Relaxed) {
        return;
    }
    tracing::info!("{}", message);
}
