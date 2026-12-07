use chrono::{Duration, TimeZone as _, Utc};
use secrecy::ExposeSecret as _;
use toolkit_security::crypto::hash::Sha256;

use super::*;

type R = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_minted_token_is_stored_as_its_sha256() -> R {
    let minted = mint()?;

    let expected = Sha256::digest(minted.token.expose_secret().as_bytes());

    assert_eq!(minted.hash.as_bytes(), &expected);
    assert_eq!(TokenHash::of(minted.token.expose_secret()), minted.hash);
    Ok(())
}

#[test]
fn two_mints_never_share_a_token() -> R {
    let first = mint()?;
    let second = mint()?;

    assert_ne!(first.token.expose_secret(), second.token.expose_secret());
    assert_ne!(first.hash, second.hash);
    Ok(())
}

#[test]
fn a_label_is_trimmed_and_must_hold_text_within_its_column() {
    let at_budget = "x".repeat(api_token_schema::LABEL_CHARS);
    let over_budget = "x".repeat(api_token_schema::LABEL_CHARS + 1);
    let multibyte_at_budget = "é".repeat(api_token_schema::LABEL_CHARS);

    for (raw, expected) in [
        ("  laptop  ", Ok("laptop")),
        (at_budget.as_str(), Ok(at_budget.as_str())),
        (
            multibyte_at_budget.as_str(),
            Ok(multibyte_at_budget.as_str()),
        ),
        ("lap\ntop", Err(LabelRejected::ControlCharacter)),
        ("lap\u{7}top", Err(LabelRejected::ControlCharacter)),
        ("", Err(LabelRejected::Empty)),
        ("   ", Err(LabelRejected::Empty)),
        (over_budget.as_str(), Err(LabelRejected::TooLong)),
    ] {
        let parsed = TokenLabel::parse(raw);
        assert_eq!(
            parsed.as_ref().map(TokenLabel::as_str).map_err(|e| *e),
            expected,
            "label case: {raw:?}"
        );
    }
}

#[test]
fn only_a_token_in_the_v1_format_yields_its_key_id() -> R {
    let minted = mint()?;
    assert_eq!(
        presented_key_id(minted.token.expose_secret()),
        Some(minted.token_id)
    );
    assert!(minted.token.expose_secret().starts_with("iapi_v1_"));

    let key = "0123456789abcdef0123456789abcdef";
    let secret = "a".repeat(43);
    for (candidate, expected) in [
        (format!("iapi_v1_{key}.{secret}"), true),
        (format!("iapi_v1_{key}.{}", "a".repeat(42)), false),
        (format!("iapi_v1_{key}.{}", "a".repeat(44)), false),
        (format!("iapi_v1_{key}.{}+", "a".repeat(42)), false),
        (format!("iapi_v1_{}.{secret}", key.to_uppercase()), false),
        (format!("iapi_v1_{}.{secret}", &key[1..]), false),
        (format!("iapi_v2_{key}.{secret}"), false),
        (format!("iapi_v1_{key}{secret}"), false),
        (format!("iapi_{secret}"), false),
        (
            "synthetic-instance-token-0123456789abcdef".to_owned(),
            false,
        ),
    ] {
        assert_eq!(
            presented_key_id(&candidate).is_some(),
            expected,
            "candidate: {candidate}"
        );
    }
    Ok(())
}

#[test]
fn the_hint_shows_the_format_and_the_last_four_characters_only() -> R {
    let minted = mint()?;
    let token = minted.token.expose_secret();

    let tail = &token[token.len() - 4..];

    assert_eq!(minted.hint, format!("iapi_v1_...{tail}"));
    Ok(())
}

#[test]
fn a_lifetime_is_required_and_runs_from_one_day_to_the_maximum() -> R {
    let created = Utc
        .with_ymd_and_hms(2026, 11, 19, 10, 0, 0)
        .single()
        .ok_or("synthetic date")?;
    assert_eq!(
        TokenLifetime::parse(30)?.expiry_from(created),
        created + Duration::days(30)
    );

    for days in [0, -1, MAX_LIFETIME_DAYS + 1] {
        assert_eq!(
            TokenLifetime::parse(days),
            Err(LifetimeRejected),
            "days: {days}"
        );
    }
    for days in [1, MAX_LIFETIME_DAYS] {
        assert!(TokenLifetime::parse(days).is_ok(), "days: {days}");
    }
    Ok(())
}

#[test]
fn a_token_is_active_only_before_its_expiry_and_while_not_revoked() -> R {
    let now = Utc
        .with_ymd_and_hms(2026, 11, 19, 10, 0, 0)
        .single()
        .ok_or("synthetic date")?;
    let later = now + Duration::days(1);

    for (revoked_at, expires_at, expected) in [
        (None, later, TokenStatus::Active),
        (None, now, TokenStatus::Expired),
        (Some(now), later, TokenStatus::Revoked),
        (
            Some(now - Duration::days(2)),
            now - Duration::days(1),
            TokenStatus::Revoked,
        ),
    ] {
        assert_eq!(
            TokenStatus::of(revoked_at, expires_at, now),
            expected,
            "case: {revoked_at:?} {expires_at}"
        );
    }
    Ok(())
}

#[test]
fn a_page_cursor_survives_a_round_trip_and_garbage_is_rejected() -> R {
    let cursor = PageCursor {
        created_at: Utc
            .with_ymd_and_hms(2026, 11, 19, 10, 0, 0)
            .single()
            .ok_or("synthetic date")?,
        id: uuid::Uuid::from_u128(7),
    };

    assert_eq!(PageCursor::decode(&cursor.encode()), Some(cursor));
    for garbage in ["", "!!", "bm90LWEtY3Vyc29y", "MTp4"] {
        assert_eq!(PageCursor::decode(garbage), None, "cursor: {garbage:?}");
    }
    Ok(())
}

#[test]
fn every_revoke_reason_reads_back_from_its_stored_form() {
    for reason in [
        RevokeReason::NoLongerNeeded,
        RevokeReason::Superseded,
        RevokeReason::KeyCompromise,
    ] {
        assert_eq!(
            RevokeReason::parse(reason.as_str()),
            Some(reason),
            "reason: {reason:?}"
        );
    }
    assert_eq!(RevokeReason::parse("other"), None);
}
