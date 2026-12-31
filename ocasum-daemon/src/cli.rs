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
    name = "ocasum-daemon",
    version = env!("OCASUM_VERSION"),
    about = "Ocasum background theme service (use 'ocasum-ctl agent-manifest --json' for agent contract)"
)]
pub struct DaemonCli {
    #[arg(long, help = "Print deterministic JSON agent manifest and exit")]
    pub agent_manifest: bool,

    #[arg(long, help = "Toggle current Light/Dark mode")]
    pub toggle: bool,

    #[arg(long, help = "Force Light mode")]
    pub light: bool,

    #[arg(long, help = "Force Dark mode")]
    pub dark: bool,

    #[arg(long, help = "Reset force override back to automatic schedule")]
    pub reset_auto: bool,

    #[arg(long, help = "Postpone automatic theme transitions")]
    pub postpone: bool,

    #[arg(long, help = "Pause automatic theme transitions and disable active schedules")]
    pub pause: bool,

    #[arg(long, help = "Resume automatic theme transitions")]
    pub resume: bool,

    #[arg(long, help = "Print current service status")]
    pub status: bool,

    #[arg(long, help = "Ask running daemon to reload configuration")]
    pub reload: bool,

    #[arg(long, help = "Stop running daemon and close open UI windows")]
    pub quit: bool,

    #[arg(long, help = "Show historical and live memory/handle statistics")]
    pub stats: bool,

    #[arg(long, help = "Filter historical stats to the last N days")]
    pub days: Option<u32>,

    #[arg(long, help = "Delete recorded memory-stats.jsonl history")]
    pub reset_stats: bool,

    #[arg(long, help = "Inspect binary versions, config health, tasks, and crash logs")]
    pub diagnose: bool,

    #[arg(long, help = "Format --status, --stats, or --diagnose output as JSON")]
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

    #[arg(long, help = "Enable higher-frequency memory telemetry sampling")]
    pub log_mem: bool,

    #[arg(long, value_name = "SECS", help = "Memory snapshot sampling interval in seconds (min 5)")]
    pub mem_interval: Option<u64>,

    #[arg(long, help = "Disable periodic memory telemetry snapshots")]
    pub no_mem_log: bool,
}

impl DaemonCli {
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
