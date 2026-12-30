//! Two-line icon labels, measured with the current font.
use unicode_segmentation::UnicodeSegmentation;

pub(super) fn lines(
    name: &str,
    limit: f32,
    file: bool,
    width: impl Fn(&str) -> f32,
) -> Vec<String> {
    let full = width(name);
    if full <= limit {
        return vec![name.to_owned()];
    }
    let cuts: Vec<_> = name.grapheme_indices(true).map(|(i, _)| i).collect();
    let fits = cuts.partition_point(|&i| width(&name[..i]) <= limit);
    if fits < 2 {
        return vec![if width("…") <= limit {
            "…".into()
        } else {
            String::new()
        }];
    }
    let extension = file
        .then(|| aperture_core::ops::name_parts(name))
        .filter(|(_, suffix)| {
            (2..=11).contains(&suffix.len())
                && suffix.chars().all(|c| c == '.' || c.is_alphanumeric())
        })
        .map(|(stem, _)| stem.len());
    let choices = &cuts[1..fits];
    let last = *choices.last().unwrap();
    // Prefer a complete name, then a natural break near the visual midpoint.
    if width(name[last..].trim_start()) <= limit {
        let start = choices.partition_point(|&i| width(name[i..].trim_start()) > limit);
        let mut best = (f32::INFINITY, last);
        for &i in &choices[start..] {
            let (left, right) = name.split_at(i);
            let penalty = if extension.is_some_and(|dot| i >= dot) {
                2.0
            } else if boundary(left, right) {
                0.0
            } else {
                0.55
            };
            let score = (2.0 * width(left.trim_end()) - full).abs() + penalty * limit;
            if score < best.0 {
                best = (score, i);
            }
        }
        let (left, right) = name.split_at(best.1);
        return vec![left.trim_end().into(), right.trim_start().into()];
    }

    // Long names use both lines. Reserve the suffix before shortening.
    let split = choices
        .iter()
        .rev()
        .copied()
        .take_while(|&i| width(&name[..i]) >= limit * 0.78)
        .find(|&i| boundary(&name[..i], &name[i..]))
        .unwrap_or(last);
    let dot = extension
        .filter(|&i| i > split && width(&format!("…{}", &name[i..])) <= limit)
        .unwrap_or(name.len());
    let suffix = format!("…{}", &name[dot..]);
    let rest = name[split..dot].trim_start();
    let ends: Vec<_> = rest
        .grapheme_indices(true)
        .map(|(i, _)| i)
        .chain([rest.len()])
        .collect();
    let n = ends.partition_point(|&end| width(&format!("{}{suffix}", &rest[..end])) <= limit);
    let second = if n == 0 {
        String::new()
    } else {
        format!("{}{suffix}", rest[..ends[n - 1]].trim_end())
    };
    vec![name[..split].trim_end().into(), second]
}

fn boundary(left: &str, right: &str) -> bool {
    left.ends_with(['-', '_', '.', '–', '—'])
        || right.starts_with(char::is_whitespace)
        || (left.ends_with(char::is_lowercase) && right.starts_with(char::is_uppercase))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn wrap(name: &str, n: usize) -> Vec<String> {
        lines(name, n as f32, true, |s| s.graphemes(true).count() as f32)
    }
    #[test]
    fn balances_words_and_keeps_separators() {
        assert_eq!(
            wrap("Summer trip notes.txt", 17),
            ["Summer trip", "notes.txt"]
        );
        assert_eq!(wrap("release_build.zip", 12), ["release_", "build.zip"]);
        assert_eq!(wrap("ProjectNotes.pdf", 12), ["Project", "Notes.pdf"]);
        assert_eq!(wrap("short.txt", 10), ["short.txt"]);
    }
    #[test]
    fn preserves_extensions_and_graphemes() {
        assert_eq!(
            wrap("abcdefghijklmnopqrstuv.pdf", 10),
            ["abcdefghij", "klmno….pdf"]
        );
        assert_eq!(wrap("abcdéfghij", 5), ["abcdé", "fghij"]);
        assert_eq!(wrap("0123456789.pdf", 12), ["0123456", "789.pdf"]);
        assert_eq!(
            wrap("abcdefghijklmnopqrstuv.tar.gz", 10),
            ["abcdefghij", "kl….tar.gz"]
        );
        assert_eq!(wrap("abc", 0), [""]);
    }
}
