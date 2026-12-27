//! 新しい版があるかを GitHub に問い合わせる。押されたときだけ呼ばれる。

use std::time::Duration;

/// 開くページ。応答に含まれる URL は使わない。
pub const RELEASES_URL: &str = "https://github.com/masak1yu/winxmerge/releases/latest";
const API_URL: &str = "https://api.github.com/repos/masak1yu/winxmerge/releases/latest";
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_RESPONSE_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// つながらない、または時間切れ
    Network(String),
    /// 同じ IP からの問い合わせが多すぎる
    RateLimited,
    /// 応答が想定と違う
    Unexpected(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    Available {
        version: String,
        notes: String,
        /// アプリ内で更新するための配布ファイル。Linux は #111 で対応する。
        #[cfg(target_os = "macos")]
        package: Option<Package>,
    },
    UpToDate,
}

/// 配布ファイルの大きさと、GitHub が計算した SHA-256。
#[cfg(target_os = "macos")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub size: u64,
    pub sha256: String,
}

#[cfg(target_os = "macos")]
const PACKAGE_NAME: &str = "winxmerge-macos-aarch64.zip";

pub type Fetch = std::sync::Arc<dyn Fn() -> Result<String, CheckError> + Send + Sync>;

/// `fetch` で取った応答を、いま動いている `current` 版と比べる。
pub fn check(
    current: &str,
    fetch: impl FnOnce() -> Result<String, CheckError>,
) -> Result<UpdateStatus, CheckError> {
    let unexpected = |what: &str| CheckError::Unexpected(what.to_string());
    let body = fetch()?;
    let json: serde_json::Value =
        serde_json::from_str(&body).map_err(|e| CheckError::Unexpected(e.to_string()))?;
    let tag = json["tag_name"]
        .as_str()
        .ok_or_else(|| unexpected("tag_name"))?;
    let latest = parse_version(tag).ok_or_else(|| unexpected(tag))?;
    let current = parse_version(current).ok_or_else(|| unexpected(current))?;
    if latest <= current {
        return Ok(UpdateStatus::UpToDate);
    }
    let (major, minor, patch) = latest;
    Ok(UpdateStatus::Available {
        version: format!("{major}.{minor}.{patch}"),
        notes: json["body"]
            .as_str()
            .unwrap_or_default()
            .replace("\r\n", "\n"),
        #[cfg(target_os = "macos")]
        package: find_package(&json),
    })
}

#[cfg(target_os = "macos")]
fn find_package(release: &serde_json::Value) -> Option<Package> {
    let asset = release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"] == PACKAGE_NAME)?;
    Some(Package {
        size: asset["size"].as_u64()?,
        sha256: asset["digest"]
            .as_str()?
            .strip_prefix("sha256:")?
            .to_string(),
    })
}

/// `v1.2.3` か `1.2.3` を数の組にする。
pub fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

pub fn fetch_latest() -> Result<String, CheckError> {
    let network = |e: ureq::Error| CheckError::Network(e.to_string());
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .https_only(true)
        .http_status_as_error(false)
        // GitHub は User-Agent の無い要求を拒む。版の番号は送らない。
        .user_agent("winxmerge")
        .build()
        .into();
    let mut response = agent
        .get(API_URL)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(network)?;
    let exhausted = response
        .headers()
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v.as_bytes() == b"0");
    match response.status().as_u16() {
        200 => response
            .body_mut()
            .with_config()
            .limit(MAX_RESPONSE_BYTES)
            .read_to_string()
            .map_err(network),
        status => Err(status_error(status, exhausted)),
    }
}

/// `version` の配布ファイルを読む。応答に含まれる URL は使わない。
#[cfg(target_os = "macos")]
pub fn download(version: &str) -> Result<Box<dyn std::io::Read + Send>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(TIMEOUT))
        .timeout_recv_response(Some(TIMEOUT))
        // 本体は回線しだいなので長めにする。待てない人は中止できる
        .timeout_recv_body(Some(Duration::from_secs(30 * 60)))
        .https_only(true)
        .user_agent("winxmerge")
        .build()
        .into();
    let url = format!(
        "https://github.com/masak1yu/winxmerge/releases/download/v{version}/{PACKAGE_NAME}"
    );
    let response = agent.get(&url).call().map_err(|e| e.to_string())?;
    Ok(Box::new(response.into_body().into_reader()))
}

/// 403 は社内プロキシも返すので、残り回数が 0 のときだけ回数制限とみなす。
fn status_error(status: u16, exhausted: bool) -> CheckError {
    match status {
        429 => CheckError::RateLimited,
        403 if exhausted => CheckError::RateLimited,
        _ => CheckError::Unexpected(format!("HTTP {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Fetch = fn() -> Result<String, CheckError>;

    fn available(version: &str, notes: &str) -> Result<UpdateStatus, CheckError> {
        Ok(UpdateStatus::Available {
            version: version.into(),
            notes: notes.into(),
            #[cfg(target_os = "macos")]
            package: None,
        })
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_package_for_this_os_is_picked_with_its_digest() {
        // What: この OS の配布ファイルだけを選ぶ。SHA-256 が無いものは使わない。
        let package = |assets: &str| {
            let body = format!(r#"{{"assets":[{assets}]}}"#);
            find_package(&serde_json::from_str(&body).unwrap())
        };
        let linux = r#"{"name":"winxmerge-linux-x86_64.tar.gz","size":1,"digest":"sha256:aa"}"#;
        let mac = r#"{"name":"winxmerge-macos-aarch64.zip","size":2,"digest":"sha256:bb"}"#;
        let expected = Package {
            size: 2,
            sha256: "bb".into(),
        };
        assert_eq!(package(&format!("{linux},{mac}")), Some(expected));
        assert_eq!(package(linux), None);
        assert_eq!(package(&mac.replace("\"sha256:bb\"", "null")), None);
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        // What: 桁の数え方で大小を決める（0.10 は 0.9 より新しい）。同じ版と古い版は「最新」。
        let fetch: Fetch = || Ok(r#"{"tag_name":"v0.10.0","body":"a\r\nb"}"#.into());
        assert_eq!(check("0.9.9", fetch), available("0.10.0", "a\nb"));
        assert_eq!(check("0.10.0", fetch), Ok(UpdateStatus::UpToDate));
        assert_eq!(check("0.10.1", fetch), Ok(UpdateStatus::UpToDate));
        assert_eq!(check("1.0.0", fetch), Ok(UpdateStatus::UpToDate));
    }

    #[test]
    fn missing_notes_are_treated_as_empty() {
        // What: リリースノートが無い（null）版でも、新しい版として知らせる。
        let fetch: Fetch = || Ok(r#"{"tag_name":"v9.0.0","body":null}"#.into());
        assert_eq!(check("0.1.0", fetch), available("9.0.0", ""));
    }

    #[test]
    fn unreadable_responses_are_errors_not_up_to_date() {
        // What: 応答が読めないときは「最新」とせず、エラーにする。
        let responses: [Fetch; 5] = [
            || Ok("<html>login</html>".into()),
            || Ok("{}".into()),
            || Ok(r#"{"tag_name":"nightly"}"#.into()),
            || Ok(r#"{"tag_name":"v1.2"}"#.into()),
            || Ok(r#"{"tag_name":"v1.2.3.4"}"#.into()),
        ];
        for fetch in responses {
            let result = check("0.1.0", fetch);
            assert!(
                matches!(result, Err(CheckError::Unexpected(_))),
                "{result:?}"
            );
        }
    }

    #[test]
    fn only_an_exhausted_quota_counts_as_rate_limited() {
        // What: 429 と、残り回数 0 の 403 だけを回数制限とみなす。
        assert_eq!(status_error(429, false), CheckError::RateLimited);
        assert_eq!(status_error(403, true), CheckError::RateLimited);
        let http = |s: &str| CheckError::Unexpected(s.into());
        assert_eq!(status_error(403, false), http("HTTP 403"));
        assert_eq!(status_error(404, true), http("HTTP 404"));
    }

    #[test]
    fn this_build_has_a_comparable_version() {
        // What: アプリ自身の版の番号を比較に使える。
        assert!(parse_version(env!("CARGO_PKG_VERSION")).is_some());
    }

    #[test]
    #[ignore = "GitHub に接続する。手元で確かめるとき用"]
    fn real_response_can_be_read() {
        // What: 実際の GitHub の応答から、公開中の版を読み取れる。
        let result = check("0.0.1", fetch_latest);
        assert!(
            matches!(result, Ok(UpdateStatus::Available { .. })),
            "{result:?}"
        );
    }
}
