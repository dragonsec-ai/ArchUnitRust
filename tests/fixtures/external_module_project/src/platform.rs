use chrono::serde::ts_seconds;
use nix::sys::signal::kill;

pub fn stop(pid: nix::unistd::Pid) -> nix::Result<()> {
    kill(pid, None)
}

pub fn read_started_at<'de, D>(deserializer: D) -> Result<chrono::DateTime<chrono::Utc>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    ts_seconds::deserialize(deserializer)
}
