//! Maps a server start failure (the `anyhow` chain printed with `{:#}`) to a short, actionable
//! message for the launcher. The raw chain stays in the log; the UI shows `title` + `hint`.

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartFailure {
    /// Stable machine-readable kind (`port-in-use`, `eula`, `java-missing`, ...).
    pub kind: &'static str,
    pub title: String,
    pub hint: String,
    /// The original error chain, for the details/log line.
    pub detail: String,
}

fn failure(kind: &'static str, title: &str, hint: &str, detail: &str) -> StartFailure {
    StartFailure {
        kind,
        title: title.to_owned(),
        hint: hint.to_owned(),
        detail: detail.to_owned(),
    }
}

/// Classify an error chain. Matching is on lowercase substrings because the chain mixes
/// `io::Error` texts (OS- and locale-dependent) with our own context strings.
pub fn classify_start_error(chain: &str) -> StartFailure {
    let lower = chain.to_lowercase();
    let has = |needles: &[&str]| needles.iter().any(|needle| lower.contains(needle));

    if has(&["eula"]) {
        return failure(
            "eula",
            "Minecraft EULA에 동의해야 합니다.",
            "서버 폴더의 eula.txt에서 eula=true 로 바꾼 뒤 다시 시작하세요.",
            chain,
        );
    }
    if has(&[
        "address already in use",
        "addrinuse",
        "only one usage of each socket",
        "os error 98",
        "os error 10048",
    ]) {
        return failure(
            "port-in-use",
            "포트가 이미 사용 중입니다.",
            "같은 포트(기본 25565)를 쓰는 다른 서버나 프로그램을 종료하거나, 설정의 bind-address 포트를 바꾸세요.",
            chain,
        );
    }
    if has(&[
        "permission denied",
        "os error 13",
        "os error 10013",
        "access permissions",
    ]) && has(&["bind", "listener", "socket"])
    {
        return failure(
            "bind-denied",
            "포트를 열 권한이 없습니다.",
            "1024 미만 포트는 관리자 권한이 필요합니다. 더 큰 포트로 바꾸거나 권한을 확인하세요.",
            chain,
        );
    }
    if has(&[
        "invalid bind address",
        "cannot assign requested address",
        "os error 99",
        "os error 10049",
    ]) {
        return failure(
            "bad-address",
            "바인드 주소가 올바르지 않습니다.",
            "설정의 bind-address를 `0.0.0.0:25565` 같은 형식으로 고치세요.",
            chain,
        );
    }
    if has(&["invalid ferrite.toml", "toml"]) && has(&["invalid", "expected", "missing field"]) {
        return failure(
            "config-invalid",
            "ferrite.toml 형식이 올바르지 않습니다.",
            "설정 탭의 고급 편집기에서 오류 줄을 고치거나 파일을 삭제해 기본값으로 다시 만드세요.",
            chain,
        );
    }
    if has(&["java"])
        && has(&[
            "no such file",
            "not found",
            "cannot find",
            "os error 2",
            "program not found",
        ])
    {
        return failure(
            "java-missing",
            "Java를 찾을 수 없습니다.",
            "Java 25 이상을 설치하고 PATH 또는 JAVA_HOME에 등록하세요. JVM 플러그인과 바닐라 데이터 추출에 필요합니다.",
            chain,
        );
    }
    if has(&[
        "lock",
        "being used by another process",
        "resource temporarily unavailable",
    ]) && has(&["world", "fworld", "region"])
    {
        return failure(
            "world-locked",
            "월드 파일이 다른 프로세스에서 사용 중입니다.",
            "같은 월드를 연 다른 Ferrite 서버를 종료한 뒤 다시 시작하세요.",
            chain,
        );
    }
    failure(
        "unknown",
        "서버를 시작하지 못했습니다.",
        "자세한 원인은 콘솔 로그를 확인하세요.",
        chain,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_in_use_is_detected_on_linux_and_windows_texts() {
        for chain in [
            "binding server listener: Address already in use (os error 98)",
            "binding server listener: Only one usage of each socket address (protocol/network address/port) is normally permitted. (os error 10048)",
        ] {
            assert_eq!(classify_start_error(chain).kind, "port-in-use", "{chain}");
        }
    }

    #[test]
    fn eula_wins_over_other_matches() {
        let failure = classify_start_error(
            "you need to agree to the Minecraft EULA (https://aka.ms/MinecraftEULA): set eula=true in eula.txt",
        );
        assert_eq!(failure.kind, "eula");
        assert!(failure.hint.contains("eula=true"));
    }

    #[test]
    fn bind_denied_needs_a_bind_context() {
        assert_eq!(
            classify_start_error("binding server listener: Permission denied (os error 13)").kind,
            "bind-denied"
        );
        // A plain file permission error is not a port problem.
        assert_eq!(
            classify_start_error("reading ferrite.toml: Permission denied (os error 13)").kind,
            "unknown"
        );
    }

    #[test]
    fn java_missing_and_config_errors() {
        assert_eq!(
            classify_start_error("spawning java: No such file or directory (os error 2)").kind,
            "java-missing"
        );
        assert_eq!(
            classify_start_error(
                "invalid ferrite.toml: TOML parse error at line 3, expected a value"
            )
            .kind,
            "config-invalid"
        );
        assert_eq!(
            classify_start_error("invalid bind address nope: invalid socket address syntax").kind,
            "bad-address"
        );
    }

    #[test]
    fn unknown_errors_keep_the_original_chain() {
        let failure = classify_start_error("something odd");
        assert_eq!(failure.kind, "unknown");
        assert_eq!(failure.detail, "something odd");
    }
}
