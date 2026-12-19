//! Forms used by the local file keyword index. Source text is kept verbatim.

fn is_letter(c: char) -> bool {
    ('א'..='ת').contains(&c)
}

fn is_mark(c: char) -> bool {
    matches!(
        c,
        '\u{0591}'..='\u{05bd}' | '\u{05bf}' | '\u{05c1}'..='\u{05c2}'
            | '\u{05c4}'..='\u{05c5}' | '\u{05c7}' | '׳' | '״' | '\'' | '"'
    )
}

fn tokens(text: &str) -> impl Iterator<Item = &str> {
    text
        .split(|c: char| !c.is_alphanumeric() && !is_mark(c))
        .filter(|word| !word.is_empty())
}

fn normalize_token(word: &str) -> Option<String> {
    if !word.chars().any(is_letter) || !word.chars().all(|c| is_letter(c) || is_mark(c)) {
        return None;
    }
    Some(
        word.chars()
            .filter(|&c| is_letter(c))
            .map(|c| match c {
                'ך' => 'כ',
                'ם' => 'מ',
                'ן' => 'נ',
                'ף' => 'פ',
                'ץ' => 'צ',
                _ => c,
            })
            .collect(),
    )
}

fn strip_prefixes(word: &str) -> impl Iterator<Item = &str> {
    // Keep both intermediate forms and protect מלון from becoming לון,
    // including after a genuine prefix has already been removed.
    std::iter::successors(Some(word), |rest| {
        let rest = *rest;
        let first = rest.chars().next()?;
        let tail = &rest[first.len_utf8()..];
        ("והבכלמש".contains(first) && tail.chars().count() >= 3 && rest != "מלונ")
            .then_some(tail)
    })
    .skip(1)
    .take(2)
}

/// Tag original normalized words separately from expansions so FTS can
/// distinguish literal matches from words found only by dropping a prefix.
pub(crate) fn index_terms(text: &str) -> String {
    let mut out = String::new();
    for word in tokens(text).filter_map(normalize_token) {
        out.push('w');
        out.push_str(&word);
        out.push(' ');
        for base in strip_prefixes(&word) {
            out.push('p');
            out.push_str(base);
            out.push(' ');
        }
    }
    out
}

/// The expanded MATCH query and its exact-match subset. Scope raw terms to
/// the original columns so synthetic terms never satisfy a Latin query.
pub(crate) fn file_queries(input: &str) -> (String, Option<String>) {
    const RAW: &str = "{name path content}";
    if !input.chars().any(is_letter) {
        let raw = crate::db::build_fts_query(input);
        return if raw.is_empty() {
            (raw, None)
        } else {
            (format!("{RAW}:({raw})"), None)
        };
    }

    let mut expanded = Vec::new();
    let mut exact = Vec::new();
    for chunk in input.split_whitespace() {
        // Preserve the existing query behavior for non-Hebrew chunks.
        let words: Vec<_> = if chunk.chars().any(is_letter) {
            tokens(chunk).collect()
        } else {
            vec![chunk]
        };
        for word in words {
            let raw = crate::db::build_fts_query(word);
            if raw.is_empty() {
                continue;
            }
            let raw = format!("{RAW}:({raw})");
            let Some(norm) = normalize_token(word) else {
                exact.push(raw.clone());
                expanded.push(raw);
                continue;
            };
            exact.push(format!("he_terms:w{norm}"));
            let mut forms = vec![raw, format!("he_terms:w{norm}"), format!("he_terms:p{norm}")];
            // Query-side stripping matches a full original word. Do not
            // join two words solely because both have a stripped variant.
            forms.extend(strip_prefixes(&norm).map(|base| format!("he_terms:w{base}")));
            expanded.push(format!("({})", forms.join(" OR ")));
        }
    }
    (expanded.join(" AND "), Some(exact.join(" AND ")))
}

/// The FTS content column cannot highlight hits satisfied by synthetic
/// Hebrew terms. Match those terms back to verbatim words in the content.
pub(crate) fn expanded_snippet(text: &str, query: &str) -> Option<String> {
    let words: Vec<_> = tokens(query).filter_map(normalize_token).collect();
    if words.is_empty() {
        return None;
    }
    let ascii: Vec<_> = tokens(query)
        .filter(|word| word.bytes().all(|c| c.is_ascii_alphanumeric()))
        .map(str::to_ascii_lowercase)
        .collect();
    let matches_hebrew = |word: &str| normalize_token(word).is_some_and(|norm| {
        words.iter().any(|query| {
            norm == *query
                || strip_prefixes(&norm).any(|base| base == query)
                || strip_prefixes(query).any(|base| base == norm)
        })
    });
    let offset = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
    let anchor = tokens(text).find(|word| matches_hebrew(word))?;
    let at = offset(anchor);
    let start = text[..at].char_indices().rev().nth(24).map_or(0, |(i, _)| i);
    let end = text[at + anchor.len()..].char_indices().nth(80)
        .map_or(text.len(), |(i, _)| at + anchor.len() + i);
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    let mut cursor = start;
    for word in tokens(&text[start..end]).filter(|word| {
        matches_hebrew(word)
            || (word.is_ascii() && ascii.iter().any(|query| word.to_ascii_lowercase().starts_with(query)))
    }) {
        let from = offset(word);
        out.push_str(&text[cursor..from]);
        out.push('\u{1}');
        out.push_str(word);
        out.push('\u{2}');
        cursor = from + word.len();
    }
    out.push_str(&text[cursor..end]);
    if end < text.len() {
        out.push('…');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms_keep_short_words_and_protect_known_collisions() {
        assert_eq!(
            index_terms("הַבַּיִת־צה״ל מלון המלון מים"),
            "wהבית pבית wצהל wמלונ wהמלונ pמלונ wמימ "
        );
        assert_eq!(index_terms("ובבית"), "wובבית pבבית pבית ");
        assert_eq!(index_terms("קובץ42 report"), "");
    }
}
