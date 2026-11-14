//! Build identification, carried in diagnostics and log lines.

/// Engine name as it appears in logs and window titles.
pub const ENGINE_NAME: &str = "BREAD";

/// Static build information for the current target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub arch: &'static str,
    pub os: &'static str,
}

/// Information baked in at compile time.
pub const BUILD_INFO: BuildInfo = BuildInfo {
    name: ENGINE_NAME,
    version: env!("CARGO_PKG_VERSION"),
    arch: std::env::consts::ARCH,
    os: std::env::consts::OS,
};

/// One-line diagnostic string, e.g. `BREAD 0.1.0 (aarch64-android)`.
pub fn build_banner() -> String {
    format!(
        "{} {} ({}-{})",
        BUILD_INFO.name, BUILD_INFO.version, BUILD_INFO.arch, BUILD_INFO.os
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_contains_name_and_version() {
        let banner = build_banner();
        assert!(banner.starts_with(ENGINE_NAME));
        assert!(banner.contains(env!("CARGO_PKG_VERSION")));
    }
}
