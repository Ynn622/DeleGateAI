//! Whether GitHub has a newer version.
use std::time::Duration;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const LATEST: &str = "https://github.com/Ynn622/DeleGateAI/releases/latest";

fn numbers(version: &str) -> Option<Vec<u32>> {
    let parts: Option<Vec<u32>> = version.split('.').map(|n| n.parse().ok()).collect();
    parts.filter(|p| p.len() == 3)
}
pub fn newer(version: &str) -> bool {
    higher(version, VERSION)
}
fn higher(version: &str, than: &str) -> bool {
    numbers(version) > numbers(than)
}
/// The page of the latest release is named after its version. Waits for the answer.
pub fn newest() -> Option<String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .ok()?;
    let location = runtime.block_on(async {
        let client = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(8))
            .build()
            .ok()?;
        let answer = client.head(LATEST).send().await.ok()?;
        Some(answer.headers().get("location")?.to_str().ok()?.to_string())
    })?;
    let version = location.rsplit_once("/tag/v")?.1;
    numbers(version).map(|_| version.to_string())
}

#[cfg(test)]
#[test]
fn only_higher_versions_are_newer() {
    assert!(higher("0.15.0", "0.14.9") && higher("0.10.0", "0.9.9") && higher("1.0.0", "0.99.0"));
    assert!(!higher("0.14.0", "0.14.0") && !higher("0.13.9", "0.14.0"));
    assert!(!higher("latest", "0.14.0") && !higher("0.15", "0.14.0"));
    assert!(numbers(VERSION).is_some());
}
