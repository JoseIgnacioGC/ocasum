use clap::{Parser, ValueEnum};
use tracing_subscriber::filter::LevelFilter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum CliLogLevel {
    Off,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl From<CliLogLevel> for LevelFilter {
    fn from(value: CliLogLevel) -> Self {
        match value {
            CliLogLevel::Off => LevelFilter::OFF,
            CliLogLevel::Error => LevelFilter::ERROR,
            CliLogLevel::Warn => LevelFilter::WARN,
            CliLogLevel::Info => LevelFilter::INFO,
            CliLogLevel::Debug => LevelFilter::DEBUG,
            CliLogLevel::Trace => LevelFilter::TRACE,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "ocasum-ui",
    version = env!("OCASUM_VERSION"),
    about = "Ocasum desktop settings UI and telemetry CLI"
)]
pub struct UiCli {
    #[arg(long, help = "Show historical and live memory/handle statistics")]
    pub stats: bool,

    #[arg(long, help = "Filter historical stats to the last N days")]
    pub days: Option<u32>,

    #[arg(long, help = "Delete recorded memory-stats.jsonl history")]
    pub reset_stats: bool,

    #[arg(long, help = "Inspect binary versions, config health, daemon reachability, and crash logs")]
    pub diagnose: bool,

    #[arg(long, help = "Format --stats or --diagnose output as JSON")]
    pub json: bool,

    #[arg(short = 'v', long, action = clap::ArgAction::Count, help = "Increase logging verbosity (-v debug, -vv trace)")]
    pub verbose: u8,

    #[arg(long, help = "Enable trace-level logging")]
    pub trace: bool,

    #[arg(long, value_enum, help = "Explicit log level override")]
    pub log_level: Option<CliLogLevel>,

    #[arg(long, help = "Write rolling logs in JSONL format")]
    pub log_json: bool,

    #[arg(long, help = "Mirror logs to terminal stderr")]
    pub log_stdout: bool,

    #[arg(long, value_name = "SECS", help = "UI memory telemetry interval in seconds (min 5)")]
    pub mem_interval: Option<u64>,

    #[arg(long, help = "Disable periodic UI memory telemetry snapshots")]
    pub no_mem_log: bool,
}

impl UiCli {
    pub fn resolved_log_level(&self, config_logging_enabled: bool) -> Option<LevelFilter> {
        if let Some(explicit) = self.log_level {
            return Some(explicit.into());
        }
        if self.trace || self.verbose >= 2 {
            return Some(LevelFilter::TRACE);
        }
        if self.verbose == 1 {
            return Some(LevelFilter::DEBUG);
        }
        if self.log_stdout || self.log_json || config_logging_enabled {
            return Some(LevelFilter::INFO);
        }
        None
    }
}
