//! Compiler and toolchain version metadata embedded by `build.rs`, plus SemVer parsing and requirement
//! matching for `vmm.toml` (`[package] vex = ">=0.1.37"`) and `vexup`.

use std::cmp::Ordering;
use std::fmt;

/// Clean SemVer string (`<major>.<minor>.<patch>`, e.g. `"0.1.37"`).
pub const VERSION: &str = env!("VEX_VERSION");

/// Long version string with Git commit hash and date (e.g. `"0.1.37 (a49877a 2026-11-21)"`).
pub const VERSION_LONG: &str = env!("VEX_VERSION_LONG");

/// Short Git commit hash (with `-dirty` suffix when built from a dirty working tree).
pub const COMMIT: &str = env!("VEX_COMMIT");

/// ISO 8601 commit date (`YYYY-MM-DD`).
pub const COMMIT_DATE: &str = env!("VEX_COMMIT_DATE");

/// Parsed `(major, minor, patch)` semantic version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl SemVer {
    /// The running compiler's parsed [`SemVer`].
    pub fn current() -> Self {
        Self::parse(VERSION).unwrap_or(SemVer { major: 0, minor: 1, patch: 0 })
    }

    /// Parses `"0.1.37"` or `"v0.1.37"` (ignoring any trailing `-prerelease` or `+build` metadata).
    pub fn parse(raw: &str) -> Option<Self> {
        let s = raw.trim().trim_start_matches('v');
        let core = s.split(['-', '+', ' ']).next()?;
        let mut it = core.split('.');
        let major = it.next()?.parse().ok()?;
        let minor = it.next()?.parse().ok()?;
        let patch = it.next().unwrap_or("0").parse().ok()?;
        if it.next().is_some() {
            return None;
        }
        Some(SemVer { major, minor, patch })
    }

    /// Evaluates whether `self` satisfies a version requirement string from `vmm.toml`
    /// (`">=0.1.37"`, `">0.1.0"`, `"==0.1.37"`, `"=0.1.37"`, `"<=0.2.0"`, `"<0.2.0"`, `"^0.1.37"`, or bare `"0.1.37"` which means `>=0.1.37`).
    /// Multiple comma-separated clauses (`">=0.1.30, <0.2.0"`) must all hold.
    pub fn matches_req(&self, req: &str) -> Result<bool, String> {
        let req = req.trim();
        if req.is_empty() {
            return Err("version requirement cannot be empty".into());
        }
        for clause in req.split(',') {
            let clause = clause.trim();
            if clause.is_empty() {
                continue;
            }
            let (op, rest) = if let Some(r) = clause.strip_prefix(">=") {
                (">=", r)
            } else if let Some(r) = clause.strip_prefix("<=") {
                ("<=", r)
            } else if let Some(r) = clause.strip_prefix("!=") {
                ("!=", r)
            } else if let Some(r) = clause.strip_prefix("==") {
                ("==", r)
            } else if let Some(r) = clause.strip_prefix('=') {
                ("==", r)
            } else if let Some(r) = clause.strip_prefix('>') {
                (">", r)
            } else if let Some(r) = clause.strip_prefix('<') {
                ("<", r)
            } else if let Some(r) = clause.strip_prefix('^') {
                ("^", r)
            } else if let Some(r) = clause.strip_prefix('~') {
                ("~", r)
            } else {
                (">=", clause)
            };
            let target = Self::parse(rest).ok_or_else(|| format!("invalid version requirement `{req}`"))?;
            let ok = match op {
                ">=" => *self >= target,
                "<=" => *self <= target,
                ">" => *self > target,
                "<" => *self < target,
                "==" => *self == target,
                "!=" => *self != target,
                "^" => {
                    if target.major > 0 {
                        *self >= target && self.major == target.major
                    } else {
                        *self >= target && self.major == 0 && self.minor == target.minor
                    }
                }
                "~" => *self >= target && self.major == target.major && self.minor == target.minor,
                _ => unreachable!(),
            };
            if !ok {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

impl fmt::Display for SemVer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Compares two version strings by [`SemVer`] when both parse, falling back to lexicographical ordering.
pub fn cmp_version_str(a: &str, b: &str) -> Ordering {
    match (SemVer::parse(a), SemVer::parse(b)) {
        (Some(va), Some(vb)) => va.cmp(&vb),
        _ => a.cmp(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_parsing_and_matching() {
        let v = SemVer::parse("0.1.37").unwrap();
        assert_eq!(v, SemVer::parse("v0.1.37").unwrap());
        assert_eq!(v.to_string(), "0.1.37");
        assert!(v.matches_req("0.1.37").unwrap());
        assert!(v.matches_req(">=0.1.30").unwrap());
        assert!(!v.matches_req(">=0.1.38").unwrap());
        assert!(v.matches_req(">=0.1.30, <0.2.0").unwrap());
        assert!(v.matches_req("^0.1.20").unwrap());
        assert!(!v.matches_req("^0.2.0").unwrap());
        assert!(v.matches_req("==0.1.37").unwrap());
        assert!(!v.matches_req("==0.1.36").unwrap());
        assert!(v.matches_req("bogus").is_err());
    }
}
