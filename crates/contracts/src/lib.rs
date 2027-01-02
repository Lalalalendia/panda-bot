//! Shared value types. No transport, I/O, storage or account decisions.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Profile {
    Tor,
    Admin,
    Promo,
}

impl Profile {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Tor => "tor",
            Self::Admin => "admin",
            Self::Promo => "promo",
        }
    }

    /// Ownership in the roadmap is not an entitlement to execute a feature.
    pub fn owns(self, code: &str) -> bool {
        include_str!("../../../architecture/features.tsv")
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .any(|(id, rest)| {
                id == code && rest.split_once('\t').is_some_and(|(_, p)| p == self.name())
            })
    }
}

/// Shared feature ownership is separate from any profile's entitlement.
pub fn shared_feature(code: &str) -> bool {
    include_str!("../../../architecture/features.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .any(|(id, rest)| {
            id == code && rest.split_once('\t').is_some_and(|(_, p)| p == "core")
        })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Environment {
    Test,
    Production,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Scope {
    pub profile: Profile,
    pub environment: Environment,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_ownership_only() {
        assert!(Profile::Admin.owns("F34"));
        assert!(Profile::Tor.owns("TOR-GUEST-001"));
        assert!(Profile::Promo.owns("PROMO-GUARD-001"));
        assert!(!Profile::Promo.owns("GUARD-001"));
        assert!(!Profile::Tor.owns("F34"));
        assert!(!Profile::Admin.owns(""));
    }
}
