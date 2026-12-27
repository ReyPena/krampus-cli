//! Says in plain words whether others can send mail in the name of a domain.

use crate::lookup::Answer;

/// Judges the TXT records of the domain itself. SPF lists who may send its mail.
pub fn spf(answer: &Answer) -> String {
    let records = match starting_with("v=spf1", answer) {
        Ok(records) => records,
        Err(problem) => return problem,
    };
    match records[..] {
        [] => "missing. Nothing says which servers may send mail for this domain.".into(),
        [record] => match everyone_else(record).as_str() {
            "+all" | "all" => "there, but useless: it lets everyone send mail (+all).".into(),
            "?all" => "there, but weak: it does not object to other servers (?all).".into(),
            _ => "there. It lists which servers may send mail for this domain.".into(),
        },
        _ => "broken. There is more than one record, so mail servers ignore them.".into(),
    }
}

/// Judges the TXT records of `_dmarc.<domain>`. DMARC says what to do with fake mail.
pub fn dmarc(answer: &Answer) -> String {
    let records = match starting_with("v=DMARC1", answer) {
        Ok(records) => records,
        Err(problem) => return problem,
    };
    match records[..] {
        [] => "missing here. Unless a parent domain has it, fake mail is not stopped.".into(),
        [record] => match tag(record, "p").as_deref() {
            Some("reject") => "there. It asks to refuse fake mail (p=reject).".into(),
            Some("quarantine") => "there. It asks to put fake mail in spam (p=quarantine).".into(),
            Some("none") => "there, but it only watches: fake mail still arrives (p=none).".into(),
            _ => "there, but it does not say what to do with fake mail.".into(),
        },
        _ => "broken. There is more than one record, so mail servers ignore them.".into(),
    }
}

/// The records of one kind, or why that is not known.
fn starting_with<'a>(version: &str, answer: &'a Answer) -> Result<Vec<&'a str>, String> {
    let records = match answer {
        Answer::Records(records) => records,
        Answer::NoSuchName => return Ok(Vec::new()),
        Answer::Refused(_) | Answer::Silence => {
            return Err("not known, because the DNS server did not tell. Try again.".into());
        }
    };
    let is_kind = |record: &&str| {
        let first = record.split([' ', ';']).next().unwrap_or_default();
        first.eq_ignore_ascii_case(version)
    };
    Ok(records.iter().map(String::as_str).filter(is_kind).collect())
}

/// The mechanism that decides about everyone who is not listed.
fn everyone_else(record: &str) -> String {
    let is_all = |word: &&str| {
        word.trim_start_matches(['+', '-', '~', '?'])
            .eq_ignore_ascii_case("all")
    };
    let word = record.split_whitespace().find(is_all);
    word.unwrap_or_default().to_lowercase()
}

/// The value of `p` in `v=DMARC1; p=none; sp=reject`.
fn tag(record: &str, name: &str) -> Option<String> {
    record
        .split(';')
        .filter_map(|part| part.split_once('='))
        .find(|(key, _)| key.trim().eq_ignore_ascii_case(name))
        .map(|(_, value)| value.trim().to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(texts: &[&str]) -> Answer {
        Answer::Records(texts.iter().map(|text| text.to_string()).collect())
    }

    #[test]
    fn judges_spf() {
        for (texts, start) in [
            (&["v=spf1 include:a.test -all"][..], "there. "),
            (&["other", "V=SPF1 ~all"], "there. "),
            (&["v=spf1 redirect=a.test"], "there. "),
            (&["v=spf1 mx +all"], "there, but useless"),
            (&["v=spf1 ALL"], "there, but useless"),
            (&["v=spf1 ?all"], "there, but weak"),
            (&[], "missing"),
            (&["v=spf10 -all", "about v=spf1"], "missing"),
            (&["v=spf1 -all", "v=spf1 mx -all"], "broken"),
        ] {
            let said = spf(&records(texts));
            assert!(said.starts_with(start), "{texts:?}: {said}");
        }
    }

    #[test]
    fn judges_dmarc() {
        for (texts, start) in [
            (&["v=DMARC1; p=reject"][..], "there. It asks to refuse"),
            (&["v=DMARC1;p = Quarantine;"], "there. It asks to put"),
            (&["v=DMARC1; sp=reject; p=none"], "there, but it only"),
            (&["v=DMARC1; sp=reject"], "there, but it does not say"),
            (&[], "missing"),
            (&["v=spf1 -all"], "missing"),
            (&["v=DMARC1; p=none", "v=DMARC1; p=reject"], "broken"),
        ] {
            let said = dmarc(&records(texts));
            assert!(said.starts_with(start), "{texts:?}: {said}");
        }
    }

    #[test]
    fn does_not_call_it_missing_without_an_answer() {
        assert!(dmarc(&Answer::NoSuchName).starts_with("missing"));
        for answer in [Answer::Silence, Answer::Refused("no".into())] {
            assert!(spf(&answer).starts_with("not known"));
            assert!(dmarc(&answer).starts_with("not known"));
        }
    }
}
