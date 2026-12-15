//! Authentication of an exact macro and its resolved dependencies.
//!
//! The caller is responsible for obtaining the key from the OS credential store
//! and for storing the resulting tag in the application's internal database.

use hmac::{Hmac, Mac};
use sha2::Sha256;

type ApprovalMac = Hmac<Sha256>;
const DOMAIN: &[u8] = b"VeqSQL macro approval\0v1\0";
const CLOCK_DOMAIN: &[u8] = b"VeqSQL macro approval\0v2-clock\0";
const GENERATION_DOMAIN: &[u8] = b"VeqSQL macro approval\0v3-generation\0";

/// The order of queries is significant and must match the parsed macro.
pub struct ApprovalInput<'a> {
    pub registration_id: &'a str,
    pub macro_path: &'a str,
    pub macro_bytes: &'a [u8],
    pub connection_id: &'a str,
    pub connection_config: &'a [u8],
    pub queries: &'a [(&'a str, &'a [u8])],
}

fn add(mac: &mut ApprovalMac, value: &[u8]) {
    mac.update(&(value.len() as u64).to_be_bytes());
    mac.update(value);
}

fn authenticate_with_domain(
    key: &[u8],
    input: &ApprovalInput<'_>,
    domain: &[u8],
) -> Result<ApprovalMac, &'static str> {
    if key.len() != 32 {
        return Err("approval key must be 32 bytes");
    }
    let mut mac = ApprovalMac::new_from_slice(key).map_err(|_| "invalid approval key")?;
    mac.update(domain);
    add(&mut mac, input.registration_id.as_bytes());
    add(&mut mac, input.macro_path.as_bytes());
    add(&mut mac, input.macro_bytes);
    add(&mut mac, input.connection_id.as_bytes());
    add(&mut mac, input.connection_config);
    mac.update(&(input.queries.len() as u64).to_be_bytes());
    for (name, sql) in input.queries {
        add(&mut mac, name.as_bytes());
        add(&mut mac, sql);
    }
    Ok(mac)
}

fn authenticate(key: &[u8], input: &ApprovalInput<'_>) -> Result<ApprovalMac, &'static str> {
    authenticate_with_domain(key, input, DOMAIN)
}

/// A v2 tag explicitly binds an IANA zone and the bundled rule-data version.
/// Existing v1 approvals remain unchanged; callers must never treat v1 as
/// authorization for a non-UTC clock.
pub fn create_clock_tag(
    key: &[u8],
    input: &ApprovalInput<'_>,
    zone: &str,
    rules_version: &str,
) -> Result<[u8; 32], &'static str> {
    let clock = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH)?;
    if clock.rules_version != rules_version {
        return Err("Unsupported macro time-zone rules");
    }
    let mut mac = authenticate_with_domain(key, input, CLOCK_DOMAIN)?;
    add(&mut mac, zone.as_bytes());
    add(&mut mac, rules_version.as_bytes());
    Ok(mac.finalize().into_bytes().into())
}

pub fn verify_clock_tag(
    key: &[u8],
    input: &ApprovalInput<'_>,
    zone: &str,
    rules_version: &str,
    tag: &[u8],
) -> bool {
    let Ok(clock) = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH) else {
        return false;
    };
    if clock.rules_version != rules_version {
        return false;
    }
    let Ok(mut mac) = authenticate_with_domain(key, input, CLOCK_DOMAIN) else {
        return false;
    };
    add(&mut mac, zone.as_bytes());
    add(&mut mac, rules_version.as_bytes());
    mac.verify_slice(tag).is_ok()
}

/// Bind new approvals to the registry generation that is committed with them.
pub fn create_generation_tag(
    key: &[u8],
    input: &ApprovalInput<'_>,
    zone: &str,
    rules_version: &str,
    generation: i64,
) -> Result<[u8; 32], &'static str> {
    if generation <= 0 {
        return Err("Invalid macro approval generation");
    }
    let clock = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH)?;
    if clock.rules_version != rules_version {
        return Err("Unsupported macro time-zone rules");
    }
    let mut mac = authenticate_with_domain(key, input, GENERATION_DOMAIN)?;
    add(&mut mac, zone.as_bytes());
    add(&mut mac, rules_version.as_bytes());
    mac.update(&generation.to_be_bytes());
    Ok(mac.finalize().into_bytes().into())
}

pub fn verify_generation_tag(
    key: &[u8],
    input: &ApprovalInput<'_>,
    zone: &str,
    rules_version: &str,
    generation: i64,
    tag: &[u8],
) -> bool {
    if generation <= 0 {
        return false;
    }
    let Ok(clock) = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH) else {
        return false;
    };
    if clock.rules_version != rules_version {
        return false;
    }
    let Ok(mut mac) = authenticate_with_domain(key, input, GENERATION_DOMAIN) else {
        return false;
    };
    add(&mut mac, zone.as_bytes());
    add(&mut mac, rules_version.as_bytes());
    mac.update(&generation.to_be_bytes());
    mac.verify_slice(tag).is_ok()
}

/// A query-specific binding includes the stable connection ID and its exact
/// serialized configuration. Callers must exclude credentials before encoding.
/// Order and duplicates follow the macro's query references.
pub struct QueryConnectionBinding<'a> {
    pub query_name: &'a str,
    pub connection_id: &'a str,
    pub connection_config: &'a [u8],
}

fn bound_generation_mac(
    key: &[u8], input: &ApprovalInput<'_>, zone: &str, rules_version: &str,
    generation: i64, bindings: &[QueryConnectionBinding<'_>],
) -> Result<ApprovalMac, &'static str> {
    if generation <= 0 { return Err("Invalid macro approval generation"); }
    let clock = crate::macro_clock::at(zone, chrono::DateTime::UNIX_EPOCH)?;
    if clock.rules_version != rules_version { return Err("Unsupported macro time-zone rules"); }
    if bindings.len() != input.queries.len() { return Err("Invalid query connection bindings"); }
    let mut mac = authenticate_with_domain(key, input, b"VeqSQL macro approval\0v4-query-connections\0")?;
    add(&mut mac, zone.as_bytes());
    add(&mut mac, rules_version.as_bytes());
    mac.update(&generation.to_be_bytes());
    mac.update(&(bindings.len() as u64).to_be_bytes());
    for (binding, (query_name, _)) in bindings.iter().zip(input.queries) {
        if binding.query_name != *query_name || binding.connection_id.is_empty() {
            return Err("Invalid query connection bindings");
        }
        add(&mut mac, binding.query_name.as_bytes());
        add(&mut mac, binding.connection_id.as_bytes());
        add(&mut mac, binding.connection_config);
    }
    Ok(mac)
}

pub fn create_bound_generation_tag(
    key: &[u8], input: &ApprovalInput<'_>, zone: &str, rules_version: &str,
    generation: i64, bindings: &[QueryConnectionBinding<'_>],
) -> Result<[u8; 32], &'static str> {
    Ok(bound_generation_mac(key, input, zone, rules_version, generation, bindings)?
        .finalize().into_bytes().into())
}

pub fn verify_bound_generation_tag(
    key: &[u8], input: &ApprovalInput<'_>, zone: &str, rules_version: &str,
    generation: i64, bindings: &[QueryConnectionBinding<'_>], tag: &[u8],
) -> bool {
    bound_generation_mac(key, input, zone, rules_version, generation, bindings)
        .is_ok_and(|mac| mac.verify_slice(tag).is_ok())
}

pub fn create_tag(key: &[u8], input: &ApprovalInput<'_>) -> Result<[u8; 32], &'static str> {
    Ok(authenticate(key, input)?.finalize().into_bytes().into())
}

/// Compare tags through the MAC implementation's constant-time verification.
pub fn verify_tag(key: &[u8], input: &ApprovalInput<'_>, tag: &[u8]) -> bool {
    authenticate(key, input).is_ok_and(|mac| mac.verify_slice(tag).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_to_macro_connection_queries_or_order_invalidate_approval() {
        let key = [7; 32];
        let queries: &[(&str, &[u8])] = &[("one", b"SELECT 1"), ("two", b"SELECT 2")];
        let input = ApprovalInput {
            registration_id: "macro-1",
            macro_path: "C:/macro.txt",
            macro_bytes: b"macro",
            connection_id: "db",
            connection_config: b"config",
            queries,
        };
        let tag = create_tag(&key, &input).unwrap();
        assert!(verify_tag(&key, &input, &tag));
        assert!(!verify_tag(&[8; 32], &input, &tag));
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                registration_id: "macro-2",
                ..input
            },
            &tag
        ));
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                macro_path: "C:/other.txt",
                ..input
            },
            &tag
        ));
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                macro_bytes: b"Macro",
                ..input
            },
            &tag
        ));
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                connection_id: "other",
                ..input
            },
            &tag
        ));
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                connection_config: b"changed",
                ..input
            },
            &tag
        ));
        let changed: &[(&str, &[u8])] = &[("one", b"SELECT 3"), ("two", b"SELECT 2")];
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                queries: changed,
                ..input
            },
            &tag
        ));
        let reordered: &[(&str, &[u8])] = &[("two", b"SELECT 2"), ("one", b"SELECT 1")];
        assert!(!verify_tag(
            &key,
            &ApprovalInput {
                queries: reordered,
                ..input
            },
            &tag
        ));
        assert!(create_tag(&[1; 31], &input).is_err());
    }

    #[test]
    fn length_prefixes_prevent_ambiguous_inputs() {
        let key = [9; 32];
        let left = ApprovalInput {
            registration_id: "id",
            macro_path: "path",
            macro_bytes: b"a",
            connection_id: "bc",
            connection_config: b"",
            queries: &[],
        };
        let right = ApprovalInput {
            registration_id: "id",
            macro_path: "path",
            macro_bytes: b"ab",
            connection_id: "c",
            connection_config: b"",
            queries: &[],
        };
        assert_ne!(
            create_tag(&key, &left).unwrap(),
            create_tag(&key, &right).unwrap()
        );
    }

    #[test]
    fn clock_approval_authenticates_zone_and_rules_without_changing_v1() {
        let key = [4; 32];
        let input = ApprovalInput {
            registration_id: "m",
            macro_path: "path",
            macro_bytes: b"macro",
            connection_id: "db",
            connection_config: b"config",
            queries: &[],
        };
        let rules = jiff_tzdb::VERSION;
        let old = create_tag(&key, &input).unwrap();
        let tag = create_clock_tag(&key, &input, "Asia/Tokyo", rules).unwrap();
        assert!(verify_tag(&key, &input, &old));
        assert!(verify_clock_tag(&key, &input, "Asia/Tokyo", rules, &tag));
        assert!(!verify_clock_tag(&key, &input, "UTC", rules, &tag));
        assert!(!verify_clock_tag(
            &key,
            &input,
            "Asia/Tokyo",
            "other-rules",
            &tag
        ));
        assert!(!verify_clock_tag(
            &key,
            &ApprovalInput {
                macro_bytes: b"changed",
                ..input
            },
            "Asia/Tokyo",
            rules,
            &tag
        ));
        assert!(!verify_clock_tag(&key, &input, "Asia/Tokyo", rules, &old));
        assert!(!verify_tag(&key, &input, &tag));
        assert!(create_clock_tag(&key, &input, "Not/AZone", rules).is_err());
        assert!(create_clock_tag(&key, &input, "UTC", "other-rules").is_err());
    }

    #[test]
    fn generation_tag_binds_generation_and_is_distinct_from_legacy() {
        let key = [3; 32];
        let input = ApprovalInput {
            registration_id: "m",
            macro_path: "path",
            macro_bytes: b"macro",
            connection_id: "db",
            connection_config: b"config",
            queries: &[],
        };
        let rules = jiff_tzdb::VERSION;
        let tag = create_generation_tag(&key, &input, "UTC", rules, 5).unwrap();
        assert!(verify_generation_tag(&key, &input, "UTC", rules, 5, &tag));
        assert!(!verify_generation_tag(&key, &input, "UTC", rules, 6, &tag));
        assert!(!verify_generation_tag(
            &key,
            &input,
            "Asia/Tokyo",
            rules,
            5,
            &tag
        ));
        assert!(!verify_clock_tag(&key, &input, "UTC", rules, &tag));
        assert!(create_generation_tag(&key, &input, "UTC", rules, 0).is_err());
    }
}


#[cfg(test)]
mod query_binding_tests {
    use super::*;
    #[test]
    fn query_connection_and_configuration_are_authenticated() {
        let queries = [("sales", b"SELECT 1".as_slice()), ("other", b"SELECT 2".as_slice())];
        let input = ApprovalInput { registration_id: "m", macro_path: "m.vqm", macro_bytes: b"macro",
            connection_id: "default", connection_config: b"default config", queries: &queries };
        let version = crate::macro_clock::at("UTC", chrono::DateTime::UNIX_EPOCH).unwrap().rules_version;
        let bindings = [QueryConnectionBinding { query_name: "sales", connection_id: "db-a", connection_config: b"config-a" },
            QueryConnectionBinding { query_name: "other", connection_id: "db-b", connection_config: b"config-b" }];
        let tag = create_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &bindings).unwrap();
        assert!(verify_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &bindings, &tag));
        let changed = [QueryConnectionBinding { query_name: "sales", connection_id: "db-c", connection_config: b"config-a" },
            QueryConnectionBinding { query_name: "other", connection_id: "db-b", connection_config: b"config-b" }];
        assert!(!verify_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &changed, &tag));
        let changed_config = [QueryConnectionBinding { query_name: "sales", connection_id: "db-a", connection_config: b"changed" },
            QueryConnectionBinding { query_name: "other", connection_id: "db-b", connection_config: b"config-b" }];
        assert!(!verify_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &changed_config, &tag));
        assert!(!verify_bound_generation_tag(&[7;32], &input, "UTC", version, 2, &bindings, &tag));
        assert!(!verify_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &bindings[..1], &tag));
        let reversed = [QueryConnectionBinding { query_name: "other", connection_id: "db-b", connection_config: b"config-b" },
            QueryConnectionBinding { query_name: "sales", connection_id: "db-a", connection_config: b"config-a" }];
        assert!(create_bound_generation_tag(&[7;32], &input, "UTC", version, 1, &reversed).is_err());
        assert!(!verify_generation_tag(&[7;32], &input, "UTC", version, 1, &tag));
    }
}
