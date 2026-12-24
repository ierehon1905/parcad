//! The accounts a hosted server's counts leave out, as its operator lists them.

use crate::tenant::TenantId;

/// The accounts that are nobody's use of the server: the operator's own, a
/// test's, a reviewer's. Named by the operator, `--service-accounts FILE`,
/// served like any other and left out of every count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServiceAccounts {
    ids: Vec<TenantId>,
    /// What an entry ending in `*` begins with: the edge makes each reviewer an account of its own, `review-…`.
    families: Vec<String>,
}

impl ServiceAccounts {
    /// One entry a line, an account id or its beginning and `*`; blank lines
    /// and `#` comments allowed. A line that is neither refuses the whole,
    /// with its number.
    pub fn parse(text: &str) -> Result<ServiceAccounts, String> {
        let mut service = ServiceAccounts::default();
        for (at, line) in text.lines().map(str::trim).enumerate() {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let named = line.strip_suffix('*').unwrap_or(line);
            let id = TenantId::new(named).map_err(|e| format!("{}: {e}", at + 1))?;
            if named.len() < line.len() {
                service.families.push(named.to_string());
            } else {
                service.ids.push(id);
            }
        }
        Ok(service)
    }

    pub fn includes(&self, id: &TenantId) -> bool {
        self.ids.contains(id) || self.families.iter().any(|family| id.as_str().starts_with(family.as_str()))
    }
}

impl std::fmt::Display for ServiceAccounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ids = self.ids.iter().map(|id| id.as_str().to_string());
        let entries: Vec<String> = ids.chain(self.families.iter().map(|family| format!("{family}*"))).collect();
        f.write_str(if entries.is_empty() { "none" } else { "" })?;
        f.write_str(&entries.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tenant::tests::{fresh_root, links};
    use crate::tenant::{issue, scope, Accounts, Policy};
    use std::sync::Arc;

    /// An entry is an account or, with `*`, every account that begins so; a
    /// line that is neither is refused by its number.
    #[test]
    fn service_accounts_are_the_ones_listed() {
        let service = ServiceAccounts::parse("# ours\nleon\n\nreview-*\n").unwrap();
        let includes = |id: &str| service.includes(&TenantId::new(id).unwrap());
        assert!(includes("leon") && includes("review-0a1b2c3d4e"));
        assert!(!includes("leonid") && !includes("review") && !includes("u-k3x9q2mf7a"));
        assert_eq!(service.to_string(), "leon, review-*");
        assert_eq!(ServiceAccounts::default().to_string(), "none");
        for (text, line) in [("leon\nNot An Id", "2:"), ("*", "1:")] {
            assert!(ServiceAccounts::parse(text).unwrap_err().starts_with(line), "{text:?}");
        }
    }

    /// Someone the edge signed up is followed from their first pass, and
    /// their saves are counted; an account the operator listed as a service
    /// one is served alike and is in neither count, signed up or not.
    #[test]
    fn people_who_sign_up_are_counted_and_service_accounts_are_not() {
        use crate::people::{report, People};
        use crate::stats::{record, Asked, Outcome};
        let dir = fresh_root("people");
        let file = dir.join("tokens");
        let smoke = issue(TenantId::new("smoke").unwrap(), &file).unwrap();
        let (pair, edge) = crate::edge::tests::edge();
        let policy = Policy {
            people: Some(Arc::new(People::open(&dir.join("stats")).unwrap())),
            stats: Some(Arc::new(crate::stats::Stats::open(&dir.join("stats")).unwrap())),
            service: ServiceAccounts::parse("smoke\nreview-*\nu-partner234\n").unwrap(),
            ..Policy::hosted()
        };
        let accounts = Accounts::read(&file, &dir.join("tenants"), links()).unwrap().trusting(edge).governed(policy);
        let now = crate::limits::unix_now();
        let pass = |id: &str| crate::edge::tests::pass(&pair, id, now);
        for bearer in [pass("u-k3x9q2mf7a"), pass("review-0a1b2c3d4e"), pass("u-partner234"), smoke] {
            let tenant = accounts.resolve(Some(&format!("Bearer {bearer}"))).unwrap();
            record(&tenant, Asked::Tool("evaluate_part"), Outcome::Answered, "claude");
            scope(tenant, || {
                for size in 1..4 {
                    crate::projects::write("knob", &format!("return box({size}, 1, 1);")).unwrap();
                    crate::projects::write_file("knob", "lib.js", &format!("export const W = {size};")).unwrap();
                }
            });
        }
        let day = crate::stats::read(&dir.join("stats")).unwrap().pop().unwrap();
        assert_eq!(day.calls["evaluate_part"], 1, "the signed-up account's call alone: {day:?}");
        assert_eq!(day.people_by_tool["evaluate_part"], 1, "{day:?}");
        let report = report(&dir.join("stats"), now).unwrap().unwrap();
        assert_eq!(report.joined_in.iter().map(|joined| joined.people).sum::<u32>(), 1, "{report:?}");
        assert_eq!((report.weeks[0].people, report.weeks[0].parts.first_day), (1, 1), "one person, one part, one day: {report:?}");
        let written = std::fs::read_to_string(dir.join("stats/people.json")).unwrap();
        for name in ["u-k3x9q2mf7a", "review", "smoke", "knob"] {
            assert!(!written.contains(name), "{name:?} is in the counts: {written}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
