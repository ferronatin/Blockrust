//! Update notice: once per launch, asks GitHub for the latest release in
//! the background and, when it is newer than this build, the start screen
//! and the status bar show a link to download it. Set
//! `BLOCKRUST_NO_UPDATE_CHECK=1` to turn it off.

use std::sync::mpsc::{Receiver, channel};

const LATEST: &str = "https://api.github.com/repos/ferronatin/Blockrust/releases/latest";

#[derive(Default)]
pub struct Updater {
    rx: Option<Receiver<Option<(String, String)>>>,
    /// Newer version tag and its download page.
    pub latest: Option<(String, String)>,
}

/// `1.2.10` > `1.2.9`; a leading `v` is ignored.
pub fn is_newer(tag: &str, current: &str) -> bool {
    let parse = |s: &str| -> Vec<u64> {
        s.trim_start_matches('v')
            .split(['.', '-', '+'])
            .take(3)
            .map(|p| p.parse().unwrap_or(0))
            .collect()
    };
    parse(tag) > parse(current)
}

impl Updater {
    pub fn start() -> Updater {
        if std::env::var_os("BLOCKRUST_NO_UPDATE_CHECK").is_some() || cfg!(test) {
            return Updater::default();
        }
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let found = (|| -> Option<(String, String)> {
                let agent = ureq::AgentBuilder::new()
                    .timeout(std::time::Duration::from_secs(6))
                    .build();
                let body: serde_json::Value = agent
                    .get(LATEST)
                    .set(
                        "User-Agent",
                        concat!("Blockrust/", env!("CARGO_PKG_VERSION")),
                    )
                    .set("Accept", "application/vnd.github+json")
                    .call()
                    .ok()?
                    .into_json()
                    .ok()?;
                let tag = body.get("tag_name")?.as_str()?.to_owned();
                let url = body
                    .get("html_url")
                    .and_then(|u| u.as_str())
                    .unwrap_or("https://github.com/ferronatin/Blockrust/releases")
                    .to_owned();
                is_newer(&tag, env!("CARGO_PKG_VERSION")).then_some((tag, url))
            })();
            let _ = tx.send(found);
        });
        Updater {
            rx: Some(rx),
            latest: None,
        }
    }

    /// Picks up the result when the background check finishes.
    pub fn poll(&mut self) {
        if let Some(rx) = &self.rx
            && let Ok(r) = rx.try_recv()
        {
            self.latest = r;
            self.rx = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("v1.10.0", "1.9.3"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
    }
}
