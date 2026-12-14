use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostBindingDenial {
    OtherHost,
    OtherTenant,
}

impl HostBindingDenial {
    pub(crate) fn reason(self) -> &'static str {
        match self {
            Self::OtherHost => "callback_on_other_host",
            Self::OtherTenant => "tenant_mismatch",
        }
    }
}

// SAFETY: the session cookie is host-only, so a session minted here serves the
// callback Host. That Host must be the login host, and its tenant the token tenant.
pub(crate) fn check(
    login_issuer: &str,
    callback_host_issuer: Option<&str>,
    host_tenant: Option<Uuid>,
    token_tenant: Uuid,
) -> Result<(), HostBindingDenial> {
    if callback_host_issuer != Some(login_issuer) {
        return Err(HostBindingDenial::OtherHost);
    }
    check_tenant(host_tenant, token_tenant)
}

pub(crate) fn check_tenant(
    host_tenant: Option<Uuid>,
    token_tenant: Uuid,
) -> Result<(), HostBindingDenial> {
    match host_tenant {
        Some(host_tenant) if host_tenant != token_tenant => Err(HostBindingDenial::OtherTenant),
        Some(_) | None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ISSUER_A: &str = "https://a.example/kc/realms/a";
    const ISSUER_B: &str = "https://b.example/kc/realms/b";

    #[test]
    fn a_session_needs_the_login_host_and_its_tenant() {
        let tenant_a = Uuid::from_u128(0xa);
        let tenant_b = Uuid::from_u128(0xb);
        let cases = [
            (
                "host A, token of A",
                Some(ISSUER_A),
                Some(tenant_a),
                tenant_a,
                Ok(()),
            ),
            (
                "host A, token of B",
                Some(ISSUER_A),
                Some(tenant_a),
                tenant_b,
                Err(HostBindingDenial::OtherTenant),
            ),
            (
                "login on A, callback on B",
                Some(ISSUER_B),
                Some(tenant_a),
                tenant_a,
                Err(HostBindingDenial::OtherHost),
            ),
            (
                "callback on an unknown host",
                None,
                Some(tenant_a),
                tenant_a,
                Err(HostBindingDenial::OtherHost),
            ),
            (
                "single-issuer config",
                Some(ISSUER_A),
                None,
                tenant_b,
                Ok(()),
            ),
        ];
        for (case, callback_host_issuer, host_tenant, token_tenant, expected) in cases {
            assert_eq!(
                check(ISSUER_A, callback_host_issuer, host_tenant, token_tenant),
                expected,
                "case: {case}"
            );
        }
    }
}
