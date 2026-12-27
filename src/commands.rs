pub mod config;
pub mod context;
pub mod dispatch;
pub mod doctor;

#[allow(unused_imports)]
pub use self::context::{AppContext, SlashOutcome};
pub use self::dispatch::handle_slash;
#[allow(unused_imports)]
pub use self::doctor::{run_lens_doctor, DoctorCheck, DoctorReport};

// Required by the S2 static layering guard (`commands -> orchestration`).
#[allow(unused_imports)]
use crate::orchestration::{handle_gpt, run_ai_stream};

#[cfg(test)]
use self::context::parse_duration_secs;
#[cfg(test)]
use self::doctor::build_doctor_report;
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use tokio::runtime::Runtime;

#[cfg(test)]
mod tests;
