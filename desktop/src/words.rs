//! Writes numbers, signs and short forms out in English words. The voice
//! often misreads them ("1,204", "p < 0.05", "Fig. 3") but not the words.

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const MONEY: [(char, &str, &str); 4] = [
    ('$', "dollar", "dollars"),
    ('£', "pound", "pounds"),
    ('€', "euro", "euros"),
    ('₹', "rupee", "rupees"),
];

fn whole(n: u64) -> String {
    let join = |big: u64, unit: &str, rest: u64| {
        let mut s = format!("{} {unit}", whole(big));
        if rest > 0 {
            s += " ";
            s += &whole(rest);
        }
        s
    };
    match n {
        0..20 => ONES[n as usize].into(),
        20..100 if n.is_multiple_of(10) => TENS[n as usize / 10].into(),
        20..100 => format!("{}-{}", TENS[n as usize / 10], ONES[n as usize % 10]),
        100..1000 => join(n / 100, "hundred", n % 100),
        1000..1_000_000 => join(n / 1000, "thousand", n % 1000),
        1_000_000..1_000_000_000 => join(n / 1_000_000, "million", n % 1_000_000),
        _ => join(n / 1_000_000_000, "billion", n % 1_000_000_000),
    }
}

fn digits(s: &str) -> String {
    let each: Vec<&str> = s
        .bytes()
        .filter(u8::is_ascii_digit)
        .map(|b| ONES[(b - b'0') as usize])
        .collect();
    each.join(" ")
}

/// 1998 is "nineteen ninety-eight", 2005 is "two thousand five".
fn year(n: u64) -> String {
    match (n / 100, n % 100) {
        (20, 0..10) => whole(n),
        (c, 0) => format!("{} hundred", whole(c)),
        (c, y @ 1..10) => format!("{} oh {}", whole(c), whole(y)),
        (c, y) => format!("{} {}", whole(c), whole(y)),
    }
}

/// A number as it is written: digits, with commas and at most one point.
fn number(s: &str) -> String {
    let (int, frac) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let plain = int.replace(',', "");
    let said = match plain.parse::<u64>() {
        // Long ones, and "007", are codes.
        Ok(_) if plain.len() > 12 || (plain.len() > 1 && plain.starts_with('0')) => digits(&plain),
        Ok(n) if frac.is_none() && int.len() == 4 && (1100..2100).contains(&n) => year(n),
        Ok(n) => whole(n),
        Err(_) => digits(&plain),
    };
    match frac {
        Some(f) => format!("{said} point {}", digits(f)),
        None => said,
    }
}

/// The length of the number that starts here. Commas count only before three
/// digits, and a point only before a digit; "3.2.1" stops at its second point.
fn number_len(c: &[char]) -> usize {
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    let mut i = 0;
    let mut point = false;
    while digit(i)
        || (c.get(i) == Some(&',')
            && !point
            && digit(i + 1)
            && digit(i + 2)
            && digit(i + 3)
            && !digit(i + 4))
        || (c.get(i) == Some(&'.') && !point && digit(i + 1))
    {
        point |= c[i] == '.';
        i += 1;
    }
    i
}

/// Short forms, said in full.
const SHORT: [(&str, &str); 14] = [
    ("Fig.", "Figure"),
    ("Figs.", "Figures"),
    ("fig.", "figure"),
    ("Eq.", "Equation"),
    ("Sec.", "Section"),
    ("Vol.", "Volume"),
    ("No.", "Number"),
    ("pp.", "pages"),
    ("e.g.", "for example"),
    ("i.e.", "that is"),
    ("vs.", "versus"),
    ("approx.", "approximately"),
    ("Dr.", "Doctor"),
    ("Prof.", "Professor"),
];

pub fn in_words(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        let before = i.checked_sub(1).map(|k| c[k]);
        let starts = before.is_none_or(|b| !b.is_alphanumeric());
        // Money: "$12.50".
        if let Some((_, one, many)) = MONEY.iter().find(|(m, ..)| *m == c[i]) {
            let n = number_len(&c[i + 1..]);
            if n > 0 {
                let s: String = c[i + 1..i + 1 + n].iter().collect();
                i += n + 1;
                out += &number(&s);
                // "$3 million" is "three million dollars".
                let rest: String = c[i..].iter().take(10).collect();
                for big in [" thousand", " million", " billion", " trillion"] {
                    if rest.starts_with(big) {
                        out += big;
                        i += big.len();
                    }
                }
                out += " ";
                out += if s == "1" { one } else { many };
                continue;
            }
        }
        if c[i].is_ascii_digit() && starts {
            let n = number_len(&c[i..]);
            let s: String = c[i..i + n].iter().collect();
            let after = c.get(i + n).copied();
            // "3rd", "2x" and "1990s" are left as they are.
            if after.is_some_and(char::is_alphabetic) {
                out += &s;
            } else {
                out += &number(&s);
                let next_digit = c.get(i + n + 1).is_some_and(char::is_ascii_digit);
                if matches!(after, Some('–' | '-')) && next_digit {
                    out += " to ";
                    i += 1;
                } else if after == Some('.') && next_digit {
                    // "3.2.1"
                    out += " point ";
                    i += 1;
                } else if after == Some('%') {
                    out += " percent";
                    i += 1;
                }
            }
            i += n;
            continue;
        }
        if starts && c[i].is_alphabetic() {
            let rest: String = c[i..].iter().take(8).collect();
            if let Some((short, long)) = SHORT.iter().find(|(s, _)| rest.starts_with(s)) {
                // "No." is a number only before one.
                let n = short.chars().count();
                let numbered = c[i + n..]
                    .iter()
                    .find(|c| !c.is_whitespace())
                    .is_some_and(char::is_ascii_digit);
                if *short != "No." || numbered {
                    out += long;
                    i += n;
                    continue;
                }
            }
        }
        let sign = match c[i] {
            '&' => "and",
            '=' => "equals",
            '<' => "is less than",
            '>' => "is greater than",
            '≤' => "is at most",
            '≥' => "is at least",
            '±' => "plus or minus",
            '×' => "times",
            '≈' => "is about",
            '°' => "degrees",
            _ => "",
        };
        if sign.is_empty() {
            out.push(c[i]);
        } else {
            out.push(' ');
            out += sign;
            out.push(' ');
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::in_words;

    #[test]
    fn numbers_are_words() {
        for (text, said) in [
            ("1,204 people", "one thousand two hundred four people"),
            (
                "In 1998, 2005 and 2024",
                "In nineteen ninety-eight, two thousand five and twenty twenty-four",
            ),
            ("37.5% of it", "thirty-seven point five percent of it"),
            (
                "$1 and £12.50",
                "one dollar and twelve point five zero pounds",
            ),
            ("$3 million.", "three million dollars."),
            ("10–20 pages", "ten to twenty pages"),
            ("2. Method", "two. Method"),
            ("Section 3.2.1", "Section three point two point one"),
            ("one of 3, 4 and 5.", "one of three, four and five."),
            ("CO2, p53, the 3rd, 1990s", "CO2, p53, the 3rd, 1990s"),
            ("007", "zero zero seven"),
            ("99999999999999999999999", &"nine ".repeat(23)),
        ] {
            assert_eq!(in_words(text), said.trim(), "{text}");
        }
    }

    #[test]
    fn signs_and_short_forms_are_said() {
        assert_eq!(
            in_words("See Figs. 3 & 4 (n = 20, p<0.05), e.g. No. 7. No. It isn’t."),
            "See Figures three and four (n equals twenty, p is less than zero point zero five), \
             for example Number seven. No. It isn’t."
        );
    }
}
