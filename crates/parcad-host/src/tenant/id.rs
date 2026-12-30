//! Whose a request is, by name: an account, or somebody who has yet to sign in.

/// An account's name on disk and in every key: one to 63 characters of
/// `a-z`, `0-9` and `-`, starting with a letter or digit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TenantId(String);

const GUEST: &str = "-guest-";

impl TenantId {
    pub fn new(id: &str) -> Result<TenantId, String> {
        let shaped = (1..=63).contains(&id.len())
            && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            && !id.starts_with('-');
        if !shaped {
            return Err(format!(
                "{id:?} is not a tenant id: one to 63 characters of a-z, 0-9 and '-', \
                 starting with a letter or digit"
            ));
        }
        Ok(TenantId(id.to_string()))
    }

    /// The machine's own user.
    pub(super) fn local() -> TenantId {
        TenantId("local".to_string())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether a person made this account by signing up: the edge names those
    /// `u-` and ten letters (`edge/src/accounts.ts`). Any other name was given
    /// by whoever runs the server, to a token, a test or a reviewer.
    pub fn signed_up(&self) -> bool {
        self.0.starts_with("u-")
    }

    /// Whoever reaches a host behind an edge without signing in. No account
    /// is named this: [`TenantId::new`] refuses a leading `-`.
    pub fn visitor() -> TenantId {
        TenantId("-visitor".to_string())
    }

    pub fn is_visitor(&self) -> bool {
        self.0 == "-visitor"
    }

    /// Somebody who has not signed in, by the key of the part they make
    /// (`guests.rs`). No account is named this either.
    pub(crate) fn guest(key: &str) -> TenantId {
        TenantId(format!("{GUEST}{key}"))
    }

    pub(crate) fn guest_key(&self) -> Option<&str> {
        self.0.strip_prefix(GUEST)
    }

    pub(crate) fn names_a_guest(folder: &str) -> bool {
        folder.starts_with(GUEST)
    }

    /// Whether this is an account, and not somebody who has yet to sign in.
    pub fn is_account(&self) -> bool {
        !self.0.starts_with('-')
    }

    /// Whom a link this host signed is for, which only a [`TenantId`] ever was.
    pub(crate) fn of_a_signed_link(named: &str) -> TenantId {
        TenantId(named.to_string())
    }
}

impl std::fmt::Display for TenantId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_a_folder_name_and_a_key_and_nothing_else() {
        for id in ["a", "local", "acme-42", "7up", &"x".repeat(63)] {
            assert_eq!(TenantId::new(id).expect(id).as_str(), id);
        }
        for id in ["", "-a", "A", "a_b", "a.b", "a/b", "../b", "a b", &"x".repeat(64), "é"] {
            let error = TenantId::new(id).expect_err(id);
            assert!(error.contains("not a tenant id"), "{error}");
            assert!(error.contains("a-z, 0-9 and '-'"), "the refusal names the rule: {error}");
        }
    }
}
