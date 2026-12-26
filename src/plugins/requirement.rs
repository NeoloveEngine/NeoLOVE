//! What one package or plugin says about a package it needs: where it is from,
//! and which versions will do.
use super::parse_version;

/// `owner/name@^1.2.0`. Either part can be left out: without a repository, the
/// package comes from the library on this computer, and without versions, any
/// version will do.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Requirement {
    pub(crate) repository: Option<String>,
    pub(crate) versions: Versions,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum Versions {
    #[default]
    Any,
    /// `^1.2.0`: that version, or a newer one that is compatible with it.
    Compatible([u32; 3]),
    /// `>=1.2.0`
    AtLeast([u32; 3]),
    /// `1.2.0`
    Exactly([u32; 3]),
}

impl Requirement {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let (repository, versions) = match text.split_once('@') {
            Some((repository, versions)) => (Some(repository), versions),
            None if text.contains('/') => (Some(text), "*"),
            None => (None, text),
        };
        if let Some(repository) = repository
            && !valid_repository(repository)
        {
            return Err(format!(
                "{repository:?} is not a GitHub repository; write it as owner/name"
            ));
        }
        Ok(Self {
            repository: repository.map(str::to_owned),
            versions: Versions::parse(versions)?,
        })
    }
}

impl Versions {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        if text.is_empty() || text == "*" {
            return Ok(Self::Any);
        }
        let (number, make): (_, fn([u32; 3]) -> Self) = if let Some(number) = text.strip_prefix('^')
        {
            (number, Self::Compatible)
        } else if let Some(number) = text.strip_prefix(">=") {
            (number, Self::AtLeast)
        } else {
            (text.strip_prefix('=').unwrap_or(text), Self::Exactly)
        };
        parse_version(number.trim())
            .map(make)
            .ok_or_else(|| format!("{text:?} is not a version; write 1.2.0, ^1.2.0, >=1.2.0 or *"))
    }

    pub(crate) fn allow(&self, version: &str) -> bool {
        let Some(version) = parse_version(version) else {
            return false;
        };
        match self {
            Self::Any => true,
            Self::Exactly(only) => version == *only,
            Self::AtLeast(least) => version >= *least,
            Self::Compatible(least) => {
                // The first number that is not zero changes when something breaks.
                let same = least
                    .iter()
                    .position(|number| *number != 0)
                    .map_or(3, |place| place + 1);
                version >= *least && version[..same] == least[..same]
            }
        }
    }
}

impl std::fmt::Display for Versions {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (sign, [a, b, c]) = match self {
            Self::Any => return write!(out, "any version"),
            Self::Compatible(version) => ("^", version),
            Self::AtLeast(version) => (">=", version),
            Self::Exactly(version) => ("", version),
        };
        write!(out, "{sign}{a}.{b}.{c}")
    }
}

pub(crate) fn valid_repository(text: &str) -> bool {
    text.split_once('/').is_some_and(|(owner, name)| {
        [owner, name].iter().all(|part| {
            !part.is_empty()
                && !part.starts_with('.')
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requirements_say_where_from_and_which_versions() {
        let parse = |text: &str| Requirement::parse(text).expect(text);
        assert_eq!(parse("*"), Requirement::default());
        assert_eq!(parse("ann/kit").repository.as_deref(), Some("ann/kit"));
        assert_eq!(parse("ann/kit").versions, Versions::Any);
        assert_eq!(parse("ann/kit@^1.2.0").versions.to_string(), "^1.2.0");
        assert_eq!(parse(">=0.3.0").repository, None);
        for text in [
            "ann",
            "ann/kit/more",
            "1.2",
            "ann/kit@1.x",
            "@1.0.0",
            "../kit",
        ] {
            assert!(Requirement::parse(text).is_err(), "{text}");
        }
    }

    #[test]
    fn compatible_versions_keep_the_first_number_that_counts() {
        for (range, yes, no) in [
            ("^1.2.3", &["1.2.3", "1.10.0"][..], &["1.2.2", "2.0.0"][..]),
            ("^0.2.3", &["0.2.9"], &["0.3.0", "0.2.2", "1.0.0"]),
            ("^0.0.3", &["0.0.3"], &["0.0.4"]),
            (">=1.0.0", &["1.0.0", "7.0.0"], &["0.9.9"]),
            ("1.0.0", &["1.0.0"], &["1.0.1"]),
            ("*", &["0.0.1"], &["one"]),
        ] {
            let versions = Versions::parse(range).expect(range);
            assert!(yes.iter().all(|version| versions.allow(version)), "{range}");
            assert!(!no.iter().any(|version| versions.allow(version)), "{range}");
        }
    }
}
