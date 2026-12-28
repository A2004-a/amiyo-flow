//! Applies corrections spoken aloud: "book it on Thursday? No, no. Wait, I mean on Friday." becomes
//! "book it on Friday?". A correction swaps like with like (a day for a day, a name for a name).
//! When it is unclear what is being corrected, the text is left exactly as it was said.

use super::{bare, is_number_word};
use regex::Regex;
use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Day,
    PartOfDay,
    Month,
    Number,
    Name,
    Colour,
    Person,
    Side,
    Size,
}

const PREPOSITIONS: &[&str] = &["on", "at", "in", "by", "to", "for", "from", "with", "before", "after", "until", "around", "about"];
const QUALIFIERS: &[&str] = &["next", "this", "last", "coming", "the"];
const UNITS: &[&str] = &["am", "pm", "a.m", "p.m", "o'clock"];
/// Words that can follow a corrected value: "I mean on Friday for two people".
const CONTINUES: &[&str] = &["for", "with", "at", "on", "from", "in", "to", "by", "and", "but", "so", "because", "if", "please", "instead", "before", "after"];

fn is_one_of(word: &str, list: &[&str]) -> bool {
    list.contains(&bare(word).as_str())
}

fn kind(raw: &str, opens_sentence: bool) -> Option<Kind> {
    let word = bare(raw);
    let capital = raw.trim_start_matches(|c: char| !c.is_alphanumeric()).starts_with(char::is_uppercase);
    Some(match word.as_str() {
        "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday" | "today" | "tomorrow" | "tonight" => Kind::Day,
        "morning" | "afternoon" | "evening" | "night" => Kind::PartOfDay,
        "january" | "february" | "april" | "june" | "july" | "august" | "september" | "october" | "november" | "december" => Kind::Month,
        "march" | "may" if capital && !opens_sentence => Kind::Month,
        "first" | "second" | "third" | "fourth" | "fifth" | "sixth" | "seventh" | "eighth" | "ninth" | "tenth" => Kind::Number,
        "red" | "blue" | "green" | "yellow" | "black" | "white" | "orange" | "purple" | "pink" | "grey" | "gray" | "brown" => Kind::Colour,
        "him" | "her" | "them" => Kind::Person,
        "up" | "down" | "left" | "right" | "top" | "bottom" => Kind::Side,
        "big" | "small" | "bigger" | "smaller" | "larger" | "large" | "faster" | "slower" => Kind::Size,
        "" => return None,
        w if is_number_word(w) => Kind::Number,
        w if capital && !opens_sentence && w != "i" && !w.starts_with("i'") && !is_one_of(w, PREPOSITIONS) && !is_one_of(w, QUALIFIERS) => Kind::Name,
        _ => return None,
    })
}

/// How clearly the words between the two versions announce a correction.
struct Cue {
    /// Two or more signals, such as "no, wait" or "sorry, I meant".
    strong: bool,
    /// Enough to swap one name for another. "Sorry, John" may be speaking to John.
    names: bool,
}

fn read_cue(said: &str, after: char) -> Option<Cue> {
    let line = said.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let count = |w: &str| line.split(' ').filter(|x| *x == w).count();
    let signals = count("no") + count("nope") + count("wait") + count("sorry") + count("oops") + count("actually")
        + count("mean") + count("meant") + count("make") + count("rather") + count("correction") + count("hold");
    // "Is it five? No, six." can be a question and its answer
    if line == "no" && after == '?' {
        return None;
    }
    Some(Cue {
        strong: signals >= 2,
        names: line.contains("i mean") || line.contains("make") || line.contains("rather") || (count("no") > 0 && signals >= 2),
    })
}

/// A value inside a list of words, with its preposition and qualifier ("on next Friday").
struct Slot {
    kind: Kind,
    /// First word of the slot, the value itself, and one past its end.
    start: usize,
    value: usize,
    end: usize,
}

fn slots(words: &[&str], is_sentence: bool) -> Vec<Slot> {
    let mut found: Vec<Slot> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let Some(kind_here) = kind(words[i], is_sentence && i == 0) else {
            i += 1;
            continue;
        };
        let mut end = i + 1;
        // A name or a number can have several words: "New York", "twenty five"
        while end < words.len() && matches!(kind_here, Kind::Name | Kind::Number)
            && kind(words[end], false) == Some(kind_here) && !words[end - 1].ends_with([',', '.', '?', '!']) {
            end += 1;
        }
        if kind_here == Kind::Number && end < words.len() && is_one_of(words[end], UNITS) {
            end += 1; // "4 p.m."
        }
        let taken = found.last().map_or(0, |s| s.end);
        let mut start = i;
        while start > taken && is_one_of(words[start - 1], QUALIFIERS) {
            start -= 1;
        }
        if start > taken && is_one_of(words[start - 1], PREPOSITIONS) {
            start -= 1;
        }
        found.push(Slot { kind: kind_here, start, value: i, end });
        i = end;
    }
    found
}

fn strip_end(word: &str) -> &str {
    word.trim_end_matches([',', '.', '?', '!', ';', ':'])
}

/// The words of `slot`, with the preposition or qualifier of the old one where the new one has none.
fn merge(old_words: &[&str], old: &Slot, new_words: &[&str], new: &Slot) -> Vec<String> {
    let lower = |w: &str| if is_one_of(w, PREPOSITIONS) || is_one_of(w, QUALIFIERS) { w.to_lowercase() } else { w.to_string() };
    let old_lead: Vec<&str> = old_words[old.start..old.value].to_vec();
    let new_lead: Vec<&str> = new_words[new.start..new.value].to_vec();
    let has_preposition = |lead: &[&str]| lead.first().is_some_and(|w| is_one_of(w, PREPOSITIONS));
    let relative = is_one_of(new_words[new.value], &["today", "tomorrow", "tonight"]);
    let mut out: Vec<String> = Vec::new();
    if new_lead.is_empty() {
        out.extend(old_lead.iter().map(|w| w.to_string()));
    } else {
        if !has_preposition(&new_lead) && has_preposition(&old_lead) {
            out.push(old_lead[0].to_string());
        }
        out.extend(new_lead.iter().map(|w| lower(w)));
    }
    if relative {
        out.retain(|w| !is_one_of(w, &["on", "next", "this", "last", "coming", "the"]));
    }
    for w in &new_words[new.value..new.end] {
        let w = strip_end(w);
        out.push(match new.kind {
            Kind::Number | Kind::PartOfDay => w.to_lowercase(),
            Kind::Day | Kind::Month if !relative => w[..1].to_uppercase() + &w[1..],
            Kind::Day => w.to_lowercase(),
            _ => w.to_string(),
        });
    }
    // "at 4 pm, no, 5" is 5 pm
    let (old_last, new_last) = (old_words[old.end - 1], new_words[new.end - 1]);
    if new.kind == Kind::Number && is_one_of(old_last, UNITS) && !is_one_of(new_last, UNITS) {
        out.push(strip_end(old_last).to_string());
    }
    out
}

/// Puts the values of `fix` into `sentence`, or returns nothing if they do not fit.
fn swap(sentence: &str, fix: &str, cue: &Cue) -> Option<String> {
    let old: Vec<&str> = sentence.split_whitespace().collect();
    let new: Vec<&str> = fix.split_whitespace().collect();
    let new_slots = slots(&new, false);
    let first = new_slots.first()?;
    if first.start != 0 {
        return None;
    }

    // Which words of the correction belong to values, and which continue the sentence
    let known = slots(&old, true);
    let mut used = 0;
    let mut values = Vec::new();
    for slot in &new_slots {
        let is_new = used > 0 && !known.iter().any(|s| s.kind == slot.kind);
        if is_new || slot.start != used || (slot.kind == Kind::Name) != (first.kind == Kind::Name) {
            break;
        }
        used = slot.end;
        values.push(slot);
    }
    let mut noun = None;
    if first.kind == Kind::Number && values.len() == 1 && used < new.len() && !is_one_of(new[used], CONTINUES) {
        noun = Some(strip_end(new[used]).to_string()); // "six servers", "4 pm"
        used += 1;
    }
    let tail = &new[used..];
    if let Some(next) = tail.first() {
        // "I mean Friday is busy" says something new
        // "I mean Friday at five" only adds a detail
        let only_values = new_slots.iter().skip(values.len()).fold(used, |at, s| if s.start == at { s.end } else { at }) == new.len();
        if !(cue.strong || only_values) || !is_one_of(next, CONTINUES) {
            return None;
        }
    }
    if first.kind == Kind::Name && !cue.names {
        return None;
    }

    let mut words: Vec<String> = old.iter().map(|w| w.to_string()).collect();
    for slot in &values {
        let current: Vec<&str> = words.iter().map(String::as_str).collect();
        let places = slots(&current, true);
        let same: Vec<&Slot> = places.iter().filter(|s| s.kind == slot.kind).collect();
        let lead = new[slot.start];
        let place = same.iter().rev().find(|s| slot.start < slot.value && bare(current[s.start]) == bare(lead)).or(same.last());
        let place = place?;
        let mut end = place.end;
        let mut replacement = merge(&current, place, &new, slot);
        if let Some(noun) = &noun {
            let follows = current.get(end).filter(|w| !is_one_of(w, CONTINUES) && !current[end - 1].ends_with(','));
            if follows.is_some() {
                end += 1;
            }
            replacement.push(noun.clone());
        }
        let punctuation = current[end - 1][strip_end(current[end - 1]).len()..].to_string();
        if let Some(last) = replacement.last_mut() {
            last.push_str(&punctuation);
        }
        let range = place.start..end;
        words.splice(range, replacement);
    }
    if !tail.is_empty() {
        if let Some(last) = words.last_mut() {
            *last = strip_end(last).to_string();
        }
        words.extend(tail.iter().enumerate().map(|(i, w)| if i == 0 { w.to_lowercase() } else { w.to_string() }));
    }
    Some(words.join(" "))
}

/// "the red one, no wait, the blue one": the same opening word and length replaces the ending.
fn swap_ending(sentence: &str, fix: &str, cue: &Cue) -> Option<String> {
    let old: Vec<&str> = sentence.split_whitespace().collect();
    let new: Vec<&str> = fix.split_whitespace().collect();
    // "Let's go to the cinema. No, no, let's go to the park.": said again from the start
    if cue.strong && new.len() >= 3 && old.len() >= 3 && bare(old[0]) == bare(new[0]) && bare(old[1]) == bare(new[1]) {
        return Some(format!("{} {}", old[0], new[1..].join(" ")));
    }
    // "Call Neha, sorry, call Meera.": the same words again with another ending
    if old.len() >= 2 && old.len() == new.len() {
        let same = old.iter().zip(&new).take_while(|(a, b)| bare(a) == bare(b)).count();
        return (same + 1 == old.len()).then(|| format!("{} {}", old[..same].join(" "), new[same]));
    }
    if !(2..=4).contains(&new.len()) || old.len() <= new.len() {
        return None;
    }
    let at = old.len() - new.len();
    let article = |w: &str| if bare(w) == "an" { "a".to_string() } else { bare(w) };
    // "called projects, no, called clients": the repeated word shows what is meant
    let repeats = old[at..].iter().zip(&new).any(|(a, b)| bare(a) != bare(b));
    let opens = is_one_of(new[0], PREPOSITIONS) || is_one_of(new[0], &["the", "a", "an", "my", "your", "our", "his", "her", "their"]);
    let said_again = cue.names && new.len() >= 3 && is_one_of(new[0], PREPOSITIONS) && bare(old[at]) == bare(new[0]) && bare(old[at + 1]) == bare(new[1]);
    ((!opens || cue.strong || said_again || bare(old[old.len() - 1]) == bare(new[new.len() - 1])) && repeats && article(old[at]) == article(new[0])).then(|| format!("{} {} {}", old[..at].join(" "), new[0].to_lowercase(), new[1..].join(" ")))
}

/// "I don't mean Monday, I mean Tuesday" and "not Monday, I mean Tuesday" already say what is meant.
/// Swapping the day would turn them around.
fn is_contrast(sentence: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)(?:n['’]t|\bnot|\bnever)\s+(?:mean|meant|say|said|want|\S+$|(?:on|at|in|to|by|for|the)\s+\S+$)").unwrap()).is_match(sentence)
}

pub fn apply_spoken_corrections(text: &str) -> String {
    static CUE_RE: OnceLock<Regex> = OnceLock::new();
    let cue_re = CUE_RE.get_or_init(|| {
        let word = r"(?:no|nope|oh|wait|sorry|oops|actually|hold on|(?:what )?I mean(?: to say)?|(?:what )?I meant(?: to say| was)?|make (?:it|that)|or rather|correction)";
        Regex::new(&format!(r"(?i)[\s,.?!;—–-]+(?P<cue>{word}(?:[\s,.?!;—–-]+{word})*)\b[\s,.?!;:—–-]+")).unwrap()
    });

    // "the black shoes, know the brown shoes": "no", when both halves name the same thing
    static KNOW_RE: OnceLock<Regex> = OnceLock::new();
    let know_re = KNOW_RE.get_or_init(|| Regex::new(r"(?i)\b(the \w+ )(\w+), know (the \w+ )(\w+)(?P<end>[.?!,]|$)").unwrap());
    let mut text = know_re
        .replace_all(text, |c: &regex::Captures| {
            let no = if c[2].eq_ignore_ascii_case(&c[4]) { "no," } else { "know" };
            format!("{}{}, {no} {}{}{}", &c[1], &c[2], &c[3], &c[4], &c["end"])
        })
        .to_string();
    let mut from = 0;
    for _ in 0..12 {
        let Some(caps) = cue_re.captures_at(&text, from) else { break };
        let (whole, said) = (caps.get(0).unwrap(), caps.name("cue").unwrap());
        let gap = text[whole.start()..said.start()].trim();
        // "10 p.m.? No": the question mark counts, not the dot of the abbreviation
        let after = if gap.contains('?') { '?' } else { gap.chars().next().unwrap_or(' ') };
        let next_from = said.end();

        // Only the sentence just spoken can be corrected
        let before = &text[..whole.start()];
        let sentence_at = before.rfind(['.', '?', '!', '\n']).filter(|&i| before[i + 1..].starts_with(char::is_whitespace) || before[i..].starts_with('\n')).map_or(0, |i| i + 1);
        let sentence = before[sentence_at..].trim();
        let rest = &text[whole.end()..];
        let ends = |c: char| matches!(c, '.' | '?' | '!' | ',' | ';' | '\n');
        let stop = rest
            .char_indices()
            .find(|&(i, c)| ends(c) && rest[i + c.len_utf8()..].chars().next().is_none_or(|n| n.is_whitespace() || ends(n)))
            .map_or(rest.len(), |(i, _)| i);
        let (fix, remaining) = rest.split_at(stop);

        let fixed = read_cue(said.as_str(), after)
            .filter(|_| !sentence.is_empty() && !is_contrast(sentence))
            // Without punctuation, one ordinary word such as "wait" or "actually" is not enough
            .filter(|cue| cue.strong || !gap.is_empty() || text[said.end()..].starts_with(',') || said.as_str().to_lowercase().starts_with("i mean"))
            .and_then(|cue| swap(sentence, fix, &cue).or_else(|| swap_ending(sentence, fix, &cue)));
        let Some(mut fixed) = fixed else {
            from = next_from;
            continue;
        };
        // A question stays a question: "Thursday? No, Friday." is "Friday?"
        let mut remaining = remaining.to_string();
        if after == '?' && (remaining.is_empty() || remaining.starts_with('.')) {
            remaining = format!("?{}", remaining.trim_start_matches('.'));
        }
        if !remaining.is_empty() {
            fixed = strip_end(&fixed).to_string();
        }
        if fixed.to_lowercase().ends_with(".m") && !remaining.starts_with('.') {
            fixed.push('.');
        }
        let lead = &text[..sentence_at];
        let space = if lead.is_empty() || lead.ends_with('\n') { "" } else { " " };
        from = sentence_at;
        text = format!("{lead}{space}{fixed}{remaining}");
    }
    text
}
