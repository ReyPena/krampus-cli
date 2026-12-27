//! Decides how good each security header is.

use ureq::http::HeaderMap;

use crate::clean;

const DAY: u64 = 24 * 60 * 60;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grade {
    Ok,
    Weak,
    Missing,
    /// It would have no effect here.
    Skipped,
}

pub struct Finding {
    pub header: &'static str,
    pub grade: Grade,
    /// At most 44 characters, so a line fits in 80 columns.
    pub why: String,
}

type Verdict = (Grade, String);

fn ok(why: &str) -> Verdict {
    (Grade::Ok, why.into())
}

fn weak(why: impl Into<String>) -> Verdict {
    (Grade::Weak, why.into())
}

fn missing(why: &str) -> Verdict {
    (Grade::Missing, why.into())
}

pub fn judge(headers: &HeaderMap, https: bool) -> Vec<Finding> {
    let get = |name| value(headers, name);
    let csp = get("content-security-policy");
    let csp = csp.as_deref();
    let only_reported = headers.contains_key("content-security-policy-report-only");
    [
        (
            "strict-transport-security",
            transport(get("strict-transport-security").as_deref(), https),
        ),
        ("content-security-policy", content(csp, only_reported)),
        (
            "x-content-type-options",
            content_type(get("x-content-type-options").as_deref()),
        ),
        (
            "x-frame-options",
            frames(get("x-frame-options").as_deref(), csp),
        ),
        (
            "referrer-policy",
            referrer(get("referrer-policy").as_deref()),
        ),
        (
            "permissions-policy",
            permissions(get("permissions-policy").as_deref()),
        ),
    ]
    .into_iter()
    .map(|(header, (grade, why))| Finding { header, grade, why })
    .collect()
}

/// Headers that name the software of the site together with its version.
pub fn versions(headers: &HeaderMap) -> Vec<(&'static str, String)> {
    [
        "server",
        "x-powered-by",
        "x-aspnet-version",
        "x-aspnetmvc-version",
        "x-generator",
    ]
    .into_iter()
    .filter_map(|name| Some((name, value(headers, name)?)))
    .filter(|(_, value)| has_version(value))
    .collect()
}

/// A header sent more than once counts as one with commas.
fn value(headers: &HeaderMap, name: &str) -> Option<String> {
    let values: Vec<_> = headers
        .get_all(name)
        .iter()
        .map(|value| String::from_utf8_lossy(value.as_bytes()))
        .collect();
    (!values.is_empty()).then(|| values.join(", "))
}

/// Finds numbers such as `8`, `1.24.0` or `v2.1`, but not `7F83`.
fn has_version(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_alphanumeric() && c != '.')
        .any(|word| {
            let number = word.strip_prefix(['v', 'V']).unwrap_or(word);
            let rest = number.trim_start_matches(|c: char| c.is_ascii_digit());
            rest.len() < number.len() && (rest.is_empty() || rest.starts_with('.'))
        })
}

fn transport(value: Option<&str>, https: bool) -> Verdict {
    if !https {
        return (
            Grade::Skipped,
            "needs https, and this page came without it".into(),
        );
    }
    let Some(value) = value else {
        return missing("a first visit over http can be hijacked");
    };
    // Browsers only look at the first one.
    let first = value.split(',').next().unwrap_or_default();
    let age = first.split(';').find_map(|part| {
        let (name, age) = part.split_once('=')?;
        let age = age.trim().trim_matches('"');
        let is_number = !age.is_empty() && age.bytes().all(|b| b.is_ascii_digit());
        // A number too big to read is a very long time.
        (name.trim().eq_ignore_ascii_case("max-age") && is_number)
            .then(|| age.parse().unwrap_or(u64::MAX))
    });
    match age {
        None => weak("has no valid max-age, so it does nothing"),
        Some(0) => weak("max-age=0 turns it off"),
        Some(age) if age < DAY => weak("lasts less than a day, use a year"),
        Some(age) if age < 180 * DAY => weak(format!("lasts only {} days, use a year", age / DAY)),
        Some(_) => ok("browsers always use https"),
    }
}

fn content(value: Option<&str>, only_reported: bool) -> Verdict {
    let Some(value) = value else {
        return missing(if only_reported {
            "report-only does not block anything"
        } else {
            "nothing stops injected scripts"
        });
    };
    let problems: Vec<_> = value
        .split(',')
        .filter_map(|policy| {
            directive(policy, "script-src").or_else(|| directive(policy, "default-src"))
        })
        .map(|sources| script_problem(&sources))
        .collect();
    // Browsers obey every policy, so one good one is enough.
    match problems.first() {
        None => weak("does not limit scripts, add script-src"),
        Some(_) if problems.contains(&None) => ok("limits which scripts may run"),
        Some(problem) => weak(problem.unwrap_or_default()),
    }
}

/// The values of a directive in one policy, in lower case. The first one counts.
fn directive(policy: &str, name: &str) -> Option<Vec<String>> {
    policy.split(';').find_map(|part| {
        let mut words = part.split_whitespace().map(str::to_lowercase);
        (words.next()? == name).then(|| words.collect())
    })
}

fn script_problem(sources: &[String]) -> Option<&'static str> {
    let has = |source: &str| sources.iter().any(|s| s == source);
    let strict = has("'strict-dynamic'");
    // With one of these, browsers ignore 'unsafe-inline'.
    let picky = strict
        || ["'nonce-", "'sha256-", "'sha384-", "'sha512-"]
            .iter()
            .any(|start| sources.iter().any(|s| s.starts_with(start)));
    if has("'unsafe-inline'") && !picky {
        Some("'unsafe-inline' lets injected scripts run")
    } else if !strict && ["*", "http:", "https:", "data:"].into_iter().any(has) {
        Some("allows scripts from any site")
    } else if has("'unsafe-eval'") {
        Some("'unsafe-eval' lets text run as a script")
    } else {
        None
    }
}

fn content_type(value: Option<&str>) -> Verdict {
    let Some(value) = value else {
        return missing("browsers may run a file as a script");
    };
    let first = value.split(',').next().unwrap_or_default().trim();
    if first.eq_ignore_ascii_case("nosniff") {
        ok("browsers do not guess file types")
    } else {
        weak(format!("must be nosniff, not \"{}\"", clean(first, 20)))
    }
}

fn frames(value: Option<&str>, csp: Option<&str>) -> Verdict {
    let ancestors: Vec<_> = csp
        .unwrap_or_default()
        .split(',')
        .filter_map(|policy| directive(policy, "frame-ancestors"))
        .collect();
    if !ancestors.is_empty() {
        // Browsers then ignore x-frame-options.
        let open = |sources: &Vec<String>| {
            sources
                .iter()
                .any(|source| ["*", "http:", "https:"].contains(&source.as_str()))
        };
        return if ancestors.iter().all(open) {
            weak("frame-ancestors lets any site frame it")
        } else {
            ok("covered by frame-ancestors in the policy")
        };
    }
    let Some(value) = value else {
        return missing("other sites can frame it to trick clicks");
    };
    let good = |word: &str| {
        ["deny", "sameorigin"]
            .iter()
            .any(|known| word.trim().eq_ignore_ascii_case(known))
    };
    if value.split(',').all(good) {
        ok("other sites cannot frame it")
    } else {
        weak("browsers ignore it, use DENY or SAMEORIGIN")
    }
}

fn referrer(value: Option<&str>) -> Verdict {
    let Some(value) = value else {
        return missing("each browser picks what other sites see");
    };
    // Browsers use the last one they know.
    let used = value
        .split(',')
        .map(|word| word.trim().to_lowercase())
        .rfind(|word| {
            [
                "no-referrer",
                "no-referrer-when-downgrade",
                "origin",
                "origin-when-cross-origin",
                "same-origin",
                "strict-origin",
                "strict-origin-when-cross-origin",
                "unsafe-url",
            ]
            .contains(&word.as_str())
        });
    match used.as_deref() {
        None => weak("not a known value, so it does nothing"),
        Some("unsafe-url" | "no-referrer-when-downgrade") => {
            weak("tells other sites the full page address")
        }
        Some(_) => ok("other sites do not see full addresses"),
    }
}

fn permissions(value: Option<&str>) -> Verdict {
    let Some(value) = value else {
        return missing("does not limit camera, location and so on");
    };
    let mut rules = value.split(',').map(|rule| rule.split_once('='));
    if rules.clone().any(|rule| rule.is_none()) {
        weak("not understood, write it like camera=()")
    } else if rules.any(|rule| rule.is_some_and(|(_, who)| who.trim() == "*")) {
        weak("* lets every framed site use a feature")
    } else {
        ok("limits camera, location and so on")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ureq::http::{HeaderName, HeaderValue};

    fn headers(list: &[(&str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in list {
            headers.append(
                name.parse::<HeaderName>().unwrap(),
                HeaderValue::from_bytes(value.as_bytes()).unwrap(),
            );
        }
        headers
    }

    /// Checks the grade of one header, and that its line fits.
    fn check(header: &str, sent: &[(&str, &str)], grade: Grade, why: &str) {
        let findings = judge(&headers(sent), true);
        for finding in &findings {
            assert!(crate::line(finding).len() <= 80, "{}", finding.why);
        }
        let found = findings.iter().find(|f| f.header == header).unwrap();
        assert_eq!(found.grade, grade, "{sent:?}: {}", found.why);
        assert!(found.why.contains(why), "{sent:?}: {}", found.why);
    }

    fn check_all(header: &str, cases: &[(&str, Grade, &str)]) {
        for (value, grade, why) in cases {
            check(header, &[(header, value)], *grade, why);
        }
    }

    #[test]
    fn everything_can_be_missing() {
        let findings = judge(&HeaderMap::new(), true);
        assert_eq!(findings.len(), 6);
        assert!(findings.iter().all(|f| f.grade == Grade::Missing));
        assert!(findings.iter().all(|f| crate::line(f).len() <= 80));
    }

    #[test]
    fn judges_strict_transport_security() {
        check_all(
            "strict-transport-security",
            &[
                ("max-age=31536000; includeSubDomains", Grade::Ok, ""),
                ("includeSubDomains; Max-Age = \"31536000\"", Grade::Ok, ""),
                ("max-age=99999999999999999999999", Grade::Ok, ""),
                ("max-age=2592000", Grade::Weak, "30 days"),
                ("max-age=60", Grade::Weak, "less than a day"),
                ("max-age=0", Grade::Weak, "off"),
                ("max-age=0, max-age=31536000", Grade::Weak, "off"),
                ("max-age=-1", Grade::Weak, "no valid"),
                ("includeSubDomains", Grade::Weak, "no valid"),
            ],
        );
    }

    #[test]
    fn strict_transport_security_needs_https() {
        let sent = headers(&[("strict-transport-security", "max-age=31536000")]);
        let finding = &judge(&sent, false)[0];
        assert_eq!(finding.grade, Grade::Skipped);
        assert!(crate::line(finding).len() <= 80);
    }

    #[test]
    fn judges_content_security_policy() {
        check_all(
            "content-security-policy",
            &[
                ("default-src 'self'", Grade::Ok, ""),
                ("Script-Src 'none'", Grade::Ok, ""),
                ("script-src 'nonce-a' 'unsafe-inline'", Grade::Ok, ""),
                (
                    "script-src 'strict-dynamic' 'nonce-a' https:",
                    Grade::Ok,
                    "",
                ),
                ("default-src *; script-src 'self'", Grade::Ok, ""),
                (
                    "default-src 'self'; style-src 'unsafe-inline'",
                    Grade::Ok,
                    "",
                ),
                ("script-src *, script-src 'self'", Grade::Ok, ""),
                ("script-src 'self' 'unsafe-inline'", Grade::Weak, "inline"),
                ("default-src 'UNSAFE-INLINE'", Grade::Weak, "inline"),
                ("script-src 'self' 'unsafe-eval'", Grade::Weak, "eval"),
                ("script-src https:", Grade::Weak, "any site"),
                ("img-src 'self'", Grade::Weak, "script-src"),
                ("", Grade::Weak, "script-src"),
            ],
        );
        check(
            "content-security-policy",
            &[("content-security-policy-report-only", "default-src 'self'")],
            Grade::Missing,
            "report-only",
        );
    }

    #[test]
    fn judges_x_content_type_options() {
        check_all(
            "x-content-type-options",
            &[
                ("nosniff", Grade::Ok, ""),
                ("NoSniff, nosniff", Grade::Ok, ""),
                ("no-sniff", Grade::Weak, "\"no-sniff\""),
                ("a very long and wrong value", Grade::Weak, "..."),
                ("\u{9b}31m", Grade::Weak, "\"?31m\""),
            ],
        );
    }

    #[test]
    fn judges_x_frame_options() {
        check_all(
            "x-frame-options",
            &[
                ("DENY", Grade::Ok, ""),
                ("sameorigin, SAMEORIGIN", Grade::Ok, ""),
                ("ALLOW-FROM https://example.com", Grade::Weak, "DENY"),
                ("", Grade::Weak, "DENY"),
            ],
        );
    }

    #[test]
    fn frame_ancestors_replaces_x_frame_options() {
        let policy = "content-security-policy";
        let header = "x-frame-options";
        let good = (policy, "default-src 'self'; frame-ancestors 'none'");
        let open = (policy, "frame-ancestors *");
        check(header, &[good], Grade::Ok, "frame-ancestors");
        check(header, &[open, good], Grade::Ok, "frame-ancestors");
        check(header, &[open, (header, "DENY")], Grade::Weak, "any site");
        check(
            header,
            &[(policy, "default-src 'self'")],
            Grade::Missing,
            "",
        );
    }

    #[test]
    fn judges_referrer_policy() {
        check_all(
            "referrer-policy",
            &[
                ("no-referrer", Grade::Ok, ""),
                ("unsafe-url, Strict-Origin, new-value", Grade::Ok, ""),
                ("unsafe-url", Grade::Weak, "full"),
                ("no-referrer-when-downgrade", Grade::Weak, "full"),
                ("none", Grade::Weak, "known"),
            ],
        );
    }

    #[test]
    fn judges_permissions_policy() {
        check_all(
            "permissions-policy",
            &[
                ("camera=(), geolocation=(self)", Grade::Ok, ""),
                ("camera=*", Grade::Weak, "every"),
                ("camera 'none'", Grade::Weak, "camera=()"),
                ("", Grade::Weak, "camera=()"),
            ],
        );
    }

    #[test]
    fn finds_versions() {
        for yes in [
            "nginx/1.24.0",
            "PHP/8",
            "Apache/2.4 (Unix)",
            "4.0.30319",
            "Thing v2.1",
        ] {
            assert!(has_version(yes), "{yes}");
        }
        for no in [
            "",
            "nginx",
            "cloudflare",
            "ECS (dcb/7F83)",
            "Express",
            "web2",
        ] {
            assert!(!has_version(no), "{no}");
        }
        let sent = headers(&[("server", "nginx"), ("x-powered-by", "PHP/8.1.2")]);
        assert_eq!(versions(&sent), [("x-powered-by", "PHP/8.1.2".to_string())]);
    }
}
