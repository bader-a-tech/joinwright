//! Letter labels for parts: A to Z, then AA, AB and so on. A part keeps its label as
//! long as the template generates parts in the same order.

pub fn label_for_index(mut index: usize) -> String {
    let mut letters = Vec::new();
    loop {
        letters.push(b'A' + (index % 26) as u8);
        if index < 26 {
            break;
        }
        index = index / 26 - 1;
    }
    letters.reverse();
    String::from_utf8(letters).expect("labels are ASCII letters")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_run_like_spreadsheet_columns() {
        let cases = [
            (0, "A"),
            (1, "B"),
            (25, "Z"),
            (26, "AA"),
            (27, "AB"),
            (51, "AZ"),
            (52, "BA"),
            (701, "ZZ"),
            (702, "AAA"),
            (18277, "ZZZ"),
            (18278, "AAAA"),
        ];
        for (index, expected) in cases {
            assert_eq!(label_for_index(index), expected, "index {index}");
        }
    }

    #[test]
    fn labels_are_distinct_uppercase_letters() {
        let mut seen = std::collections::BTreeSet::new();
        for index in 0..20_000 {
            let label = label_for_index(index);
            assert!(label.bytes().all(|b| b.is_ascii_uppercase()), "{label}");
            assert!(seen.insert(label), "duplicate label at {index}");
        }
    }
}
