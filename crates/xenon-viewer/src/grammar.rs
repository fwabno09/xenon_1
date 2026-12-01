//! Grammar: rules, offline.
//!
//! This is not a parser and does not understand a sentence. Each rule
//! names a mistake it can recognise from the words next to each other,
//! and stays quiet where the same words can be correct ("if he were",
//! "does it have", "had had"): a blue line under correct text costs more
//! trust than a missed mistake. What it therefore cannot catch is anything
//! that needs the sentence understood, agreement with a distant noun above
//! all ("the rings of the planet is").

use crate::spell::{capitalised, dictionary};

/// One word of a paragraph.
pub struct Word<'a> {
    pub start: usize,
    pub end: usize,
    pub text: &'a str,
    /// Lower case, with straight apostrophes.
    pub key: String,
}

/// One mistake: the bytes to mark, which are also the bytes `fixes` replace.
pub struct Mistake {
    pub start: usize,
    pub end: usize,
    pub message: &'static str,
    pub fixes: Vec<String>,
}

/// The words of `text`: letters, with apostrophes inside them.
pub fn words(text: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut from: Option<usize> = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, n)| n);
        let inner = matches!(c, '\'' | '\u{2019}')
            && from.is_some()
            && next.is_some_and(char::is_alphabetic);
        if c.is_alphabetic() || inner {
            from.get_or_insert(at);
            if chars.peek().is_some() {
                continue;
            }
        }
        if let Some(start) = from.take() {
            let end = if c.is_alphabetic() {
                at + c.len_utf8()
            } else {
                at
            };
            let word = &text[start..end];
            out.push(Word {
                start,
                end,
                text: word,
                key: word.replace('\u{2019}', "'").to_lowercase(),
            });
        }
    }
    out
}

fn listed(list: &str, word: &str) -> bool {
    list.split(' ').any(|w| w == word)
}

/// The partner of `word` in a "wrong:right" list.
fn paired(list: &'static str, word: &str) -> Option<&'static str> {
    list.split(' ')
        .filter_map(|pair| pair.split_once(':'))
        .find_map(|(a, b)| (a == word).then_some(b))
}

fn is_blank(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{a0}')
}

/// Words that begin a clause, so that what follows is its subject.
const CLAUSE_OPENERS: &str = "but because so when while although though since then whenever";

const AFTER_HE: &str = "don't:doesn't have:has haven't:hasn't do:does are:is aren't:isn't \
were:was weren't:wasn't go:goes like:likes want:wants need:needs know:knows think:thinks \
say:says seem:seems look:looks live:lives work:works make:makes take:takes come:comes \
get:gets give:gives feel:feels believe:believes try:tries eat:eats run:runs spin:spins \
orbit:orbits rotate:rotates contain:contains seen:saw walk:walks talk:talks play:plays \
help:helps start:starts show:shows use:uses mean:means happen:happens affect:affects \
effect:affects cause:causes move:moves travel:travels find:finds keep:keeps study:studies \
teach:teaches watch:watches";

const AFTER_THEY: &str = "is:are isn't:aren't was:were wasn't:weren't has:have hasn't:haven't \
does:do doesn't:don't goes:go likes:like wants:want needs:need knows:know thinks:think \
says:say seems:seem looks:look lives:live works:work makes:make takes:take comes:come \
gets:get gives:give feels:feel believes:believe orbits:orbit rotates:rotate contains:contain \
seen:saw walks:walk talks:talk plays:play helps:help affects:affect causes:cause moves:move";

const AFTER_I: &str = "is:am are:am has:have does:do doesn't:don't were:was goes:go \
likes:like wants:want needs:need knows:know thinks:think seen:saw walks:walk plays:play";

const AFTER_SINGULAR: &str = "are:is aren't:isn't have:has haven't:hasn't don't:doesn't";

const ONE_PLANET: &str = "mercury venus earth mars jupiter saturn uranus neptune pluto";

const AFTER_PLURAL: &str = "is:are isn't:aren't was:were wasn't:weren't has:have hasn't:haven't \
doesn't:don't";

/// Words ending in "s" that take a singular verb all the same.
const SINGULAR_IN_S: &str = "news series species means headquarters crossroads maths lens gas \
bias atlas canvas alias stats sales savings blues whereabouts measles diabetes rabies billiards \
darts works lies christmas yes always perhaps thanks congratulations";

/// Adjectives that after "its" mean "it is", when the phrase ends with them.
const ITS_PREDICATE: &str = "cold hot warm cool late early easy hard difficult dark raining \
snowing true false fine okay ok great amazing obvious clear possible impossible";

/// Nouns that make a sentence's opening "there" a "their".
const THEIRS: &str = "dog cat name names house home car school family friend friends parents \
teacher children job idea";

const YESTERDAY: &str = "go:went see:saw eat:ate come:came have:had get:got take:took are:were \
is:was make:made";

const AFTER_HAVE: &str = "went:gone saw:seen ate:eaten wrote:written took:taken did:done \
began:begun came:come gave:given drove:driven knew:known spoke:spoken broke:broken \
chose:chosen forgot:forgotten flew:flown swam:swum sang:sung drank:drunk threw:thrown \
grew:grown became:become fell:fallen";

const AFTER_DID: &str = "went:go saw:see ate:eat wrote:write took:take began:begin came:come \
gave:give drove:drive knew:know spoke:speak broke:break chose:choose forgot:forget flew:fly \
had:have was:be found:find made:make got:get said:say thought:think became:become";

const DOUBLE_COMPARATIVE: &str = "better worse bigger smaller larger faster slower hotter \
colder higher stronger weaker easier harder older younger closer farther further warmer \
cooler longer shorter heavier taller richer smarter louder brighter darker cheaper";

const DOUBLE_SUPERLATIVE: &str = "best worst biggest smallest largest fastest slowest \
hottest coldest highest strongest weakest easiest hardest oldest youngest closest farthest \
warmest coolest longest shortest heaviest";

const COUNTABLE: &str = "people planets moons stars rings things students children countries \
questions problems examples reasons times years days hours slides words ideas mistakes \
animals cars books friends options features objects craters missions satellites";

/// A full stop after one of these does not end a sentence.
const ABBREVIATIONS: &str = "etc approx vs inc ltd corp dept est fig figs jan feb mar apr jun \
jul aug sep sept oct nov dec mrs prof gen gov min max avg hrs yrs misc incl excl univ";

/// "a" or "an" before `word`, or `None` when this cannot tell.
fn article_for(word: &str) -> Option<&'static str> {
    if word.len() < 2 || !word.is_ascii() {
        return None;
    }
    // An acronym is said either by its letters or as a word: not guessed.
    if !word.bytes().any(|b| b.is_ascii_lowercase()) && word.len() <= 5 {
        return None;
    }
    let w = word.to_ascii_lowercase();
    let starts = |list: &str| list.split(' ').any(|p| w.starts_with(p));
    if w.starts_with("historic") || w == "herb" {
        return None;
    }
    if starts("hour honest honor honour heir") {
        return Some("an");
    }
    if starts("unin unim unid") {
        return Some("an");
    }
    if listed("one once ones", &w)
        || starts("uni use usu usa usb uti ute utop uran uri ufo ukr ubiq unanim eu ewe one-")
    {
        return Some("a");
    }
    Some(if w.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    })
}

struct Scan<'a> {
    text: &'a str,
    words: &'a [Word<'a>],
    found: Vec<Mistake>,
}

impl Scan<'_> {
    /// Only blanks between word `i` and the next: they are one phrase.
    fn joined(&self, i: usize) -> bool {
        self.words.get(i + 1).is_some_and(|next| {
            self.text[self.words[i].end..next.start]
                .chars()
                .all(is_blank)
        })
    }

    fn key(&self, i: usize) -> &str {
        self.words.get(i).map_or("", |w| w.key.as_str())
    }

    /// The word before `i` in the same phrase.
    fn before(&self, i: usize) -> &str {
        if i > 0 && self.joined(i - 1) {
            self.key(i - 1)
        } else {
            ""
        }
    }

    fn clause_start(&self, i: usize) -> bool {
        if i == 0 {
            return self.text[..self.words[0].start]
                .chars()
                .all(|c| !c.is_ascii_digit());
        }
        if self.joined(i - 1) {
            return listed(CLAUSE_OPENERS, self.key(i - 1));
        }
        self.text[self.words[i - 1].end..self.words[i].start].contains([
            '.', ',', '!', '?', ';', ':', '\n', '\u{b}', '\u{2014}', '\u{2013}', '"', '\u{201c}',
        ])
    }

    fn mark(&mut self, start: usize, end: usize, message: &'static str, fixes: &[&str]) {
        self.found.push(Mistake {
            start,
            end,
            message,
            fixes: fixes.iter().map(|f| (*f).to_string()).collect(),
        });
    }

    /// Replace words `first..=last`, keeping a leading capital and the
    /// paragraph's kind of apostrophe.
    fn swap(&mut self, first: usize, last: usize, message: &'static str, fix: &str) {
        let (a, b) = (&self.words[first], &self.words[last]);
        let mut fix = if a.text.starts_with(char::is_uppercase) && a.key != "i" {
            capitalised(fix)
        } else {
            fix.to_string()
        };
        if self.text.contains('\u{2019}') {
            fix = fix.replace('\'', "\u{2019}");
        }
        self.mark(a.start, b.end, message, &[fix.as_str()]);
    }

    fn word_rules(&mut self, i: usize) {
        self.lone_i(i);
        // Everything else is about this word and the one after it. The
        // first rule that marks something ends the look at this pair.
        if !self.joined(i) {
            return;
        }
        let _marked = self.repeated_word(i)
            || self.article(i)
            || self.subject_and_verb(i)
            || self.verb_form(i)
            || self.double_comparison(i)
            || self.confused_word(i);
    }

    /// "i" standing alone is the pronoun, and wants its capital.
    fn lone_i(&mut self, i: usize) {
        let (words, text) = (self.words, self.text);
        let w = &words[i];
        if w.key != "i" || w.text != "i" {
            return;
        }
        let before = self.before(i).to_string();
        let next = if self.joined(i) { self.key(i + 1) } else { "" };
        let alone = text[..w.start]
            .chars()
            .next_back()
            .is_none_or(|c| is_blank(c) || c == '\u{201c}')
            && text[w.end..]
                .chars()
                .next()
                .is_none_or(|c| is_blank(c) || ",!?".contains(c));
        if alone && ((next.len() > 1 && !listed("and or", next)) || before == "and") {
            self.mark(
                w.start,
                w.end,
                "The word \u{201c}I\u{201d} is always a capital",
                &["I"],
            );
        }
    }

    /// The same word twice ("the the"), unless it is one that repeats or a
    /// name.
    fn repeated_word(&mut self, i: usize) -> bool {
        let words = self.words;
        let (w, n) = (&words[i], &words[i + 1]);
        let key = w.key.as_str();
        if key != n.key.as_str() || key.chars().count() <= 1 {
            return false;
        }
        let may_repeat = listed(
            "that had bye very really so blah ha no knock hear yada",
            key,
        );
        let name = w.text.starts_with(char::is_uppercase) && n.text.starts_with(char::is_uppercase);
        if may_repeat || name {
            return false;
        }
        self.mark(w.start, n.end, "Repeated word", &[w.text]);
        true
    }

    /// "a" before a vowel sound, "an" before a consonant sound.
    fn article(&mut self, i: usize) -> bool {
        let (words, text) = (self.words, self.text);
        let (w, n) = (&words[i], &words[i + 1]);
        let (key, next) = (w.key.as_str(), n.key.as_str());
        if key != "a" && key != "an" {
            return false;
        }
        // A capital "A" is the article only at the start of a sentence;
        // elsewhere it is a label ("Plan A includes").
        let article = w.text.starts_with('a') || self.clause_start(i);
        let label = key == "a" && listed("is are was and or in on of at as if", next);
        if !article || label {
            return false;
        }
        let Some(right) = article_for(n.text).filter(|right| *right != key) else {
            return false;
        };
        let fix = format!("{right}{}", &text[w.end..n.end]);
        self.swap(
            i,
            i + 1,
            "Use \u{201c}a\u{201d} before a consonant sound and \u{201c}an\u{201d} before a vowel sound",
            &fix,
        );
        true
    }

    /// A subject that opens a clause, and the verb after it.
    fn subject_and_verb(&mut self, i: usize) -> bool {
        let words = self.words;
        let (w, n) = (&words[i], &words[i + 1]);
        let (key, next) = (w.key.as_str(), n.key.as_str());
        // "and it have": after "and", "it" opens a clause ("Tom and he
        // have" does not, so only "it").
        let subject = self.clause_start(i) || (key == "it" && self.before(i) == "and");
        if !subject {
            return false;
        }
        let table = match key {
            "everyone" | "everybody" | "nobody" | "someone" => Some(AFTER_SINGULAR),
            _ if listed(ONE_PLANET, key) && w.text.starts_with(char::is_uppercase) => {
                Some(AFTER_SINGULAR)
            }
            "he" | "she" | "it" => Some(AFTER_HE),
            "they" | "we" | "you" => Some(AFTER_THEY),
            // "World War I is" has a name before it, so never gets here.
            "i" if w.text == "I" => Some(AFTER_I),
            _ => None,
        };
        let pronoun = match (key, next) {
            ("these" | "those", "is") => Some("are"),
            ("these" | "those", "was") => Some("were"),
            ("this", "are") => Some("is"),
            _ => None,
        };
        if let Some(right) = table.and_then(|table| paired(table, next)).or(pronoun) {
            self.swap(
                i + 1,
                i + 1,
                "The verb doesn\u{2019}t agree with its subject",
                right,
            );
            return true;
        }
        let plural_after = i + 2 < words.len()
            && self.joined(i + 1)
            && listed(
                "many several two three four five six seven eight nine ten",
                self.key(i + 2),
            );
        if self.opening_rules(i) {
            return true;
        }
        if key == "there" && plural_after && (next == "is" || next == "was") {
            let right = if next == "is" { "are" } else { "were" };
            self.swap(
                i + 1,
                i + 1,
                "Use a plural verb with more than one thing",
                right,
            );
            return true;
        }
        false
    }

    /// The form of a verb after "could", "have" and "did".
    fn verb_form(&mut self, i: usize) -> bool {
        let words = self.words;
        let (key, next) = (words[i].key.as_str(), words[i + 1].key.as_str());
        if listed("could should would must might", key) && next == "of" {
            let of_course = i + 2 < words.len() && self.key(i + 2) == "course";
            if !of_course {
                self.swap(
                    i + 1,
                    i + 1,
                    "\u{201c}Have\u{201d} is meant here, not \u{201c}of\u{201d}",
                    "have",
                );
                return true;
            }
        }
        if listed("have has had having haven't hasn't hadn't", key) {
            if let Some(right) = paired(AFTER_HAVE, next) {
                self.swap(
                    i + 1,
                    i + 1,
                    "Wrong form of the verb after \u{201c}have\u{201d}",
                    right,
                );
                return true;
            }
        }
        if key == "didn't" || (key == "not" && self.before(i) == "did") {
            if let Some(right) = paired(AFTER_DID, next) {
                self.swap(
                    i + 1,
                    i + 1,
                    "Use the basic form of the verb after \u{201c}did\u{201d}",
                    right,
                );
                return true;
            }
        }
        false
    }

    /// "more better", "most fastest": the comparison is already made.
    fn double_comparison(&mut self, i: usize) -> bool {
        let words = self.words;
        let (key, next) = (words[i].key.as_str(), words[i + 1].key.as_str());
        let doubled = (key == "more" && listed(DOUBLE_COMPARATIVE, next))
            || (key == "most" && listed(DOUBLE_SUPERLATIVE, next));
        if !doubled {
            return false;
        }
        // "many more smaller moons" counts them; it does not compare.
        let counting = listed(
            "many some several few any no two three four five six ten hundreds thousands",
            self.before(i),
        );
        if counting {
            return false;
        }
        self.swap(i, i + 1, "This is already a comparison", next);
        true
    }

    /// Words that sound alike or are mixed up: your / you're, its / it's,
    /// their / there / they're, to / too, then / than, much / many, less /
    /// fewer.
    fn confused_word(&mut self, i: usize) -> bool {
        let words = self.words;
        let (key, next) = (words[i].key.as_str(), words[i + 1].key.as_str());
        let before = self.before(i);
        let confusion: Option<(usize, &'static str, &'static str)> = match (key, next) {
            ("your", "welcome" | "going" | "not" | "being" | "doing" | "a" | "an" | "the") => {
                Some((
                    i,
                    "you're",
                    "\u{201c}You\u{2019}re\u{201d} means \u{201c}you are\u{201d}",
                ))
            }
            ("you're", "own") => Some((i, "your", "\u{201c}Your\u{201d} shows who owns it")),
            (
                "its",
                "a" | "an" | "the" | "been" | "not" | "going" | "important" | "because" | "very",
            ) => Some((
                i,
                "it's",
                "\u{201c}It\u{2019}s\u{201d} means \u{201c}it is\u{201d} or \u{201c}it has\u{201d}",
            )),
            ("it's", "own") => Some((i, "its", "\u{201c}Its\u{201d} shows who owns it")),
            ("their", "is" | "are" | "was" | "were") => Some((
                i,
                "there",
                "\u{201c}There\u{201d} is meant here, not \u{201c}their\u{201d}",
            )),
            ("there" | "they're", "own") => {
                Some((i, "their", "\u{201c}Their\u{201d} shows who owns it"))
            }
            ("their", "going") => Some((
                i,
                "they're",
                "\u{201c}They\u{2019}re\u{201d} means \u{201c}they are\u{201d}",
            )),
            ("to", "much") if !listed("amount amounts amounted", before) => {
                Some((i, "too", "\u{201c}Too\u{201d} means more than enough"))
            }
            (_, "then") if listed("more less rather", key) || listed(DOUBLE_COMPARATIVE, key) => {
                // "cools further, then": only when something follows it.
                (i + 2 < words.len() && self.joined(i + 1)).then_some((
                    i + 1,
                    "than",
                    "Use \u{201c}than\u{201d} to compare",
                ))
            }
            ("much", _) if listed(COUNTABLE, next) => Some((
                i,
                "many",
                "Use \u{201c}many\u{201d} with things you can count",
            )),
            ("less", _) if listed(COUNTABLE, next) && !listed("times years days hours", next) => {
                Some((
                    i,
                    "fewer",
                    "Use \u{201c}fewer\u{201d} with things you can count",
                ))
            }
            _ => None,
        };
        let Some((at, right, message)) = confusion else {
            return false;
        };
        self.swap(at, at, message, right);
        true
    }

    /// Rules for the first words of a clause, `i` being the first and
    /// joined to the next. Returns whether one of them marked something.
    fn opening_rules(&mut self, i: usize) -> bool {
        let words = self.words;
        let (w, n) = (&words[i], &words[i + 1]);
        let (key, next) = (w.key.as_str(), n.key.as_str());
        let third = if self.joined(i + 1) {
            words.get(i + 2)
        } else {
            None
        };
        let after = third.map_or("", |t| t.key.as_str());

        // "The planets is": a plain lower-case plural, then a singular verb.
        if listed(
            "the these those both all many some most our their his her my",
            key,
        ) && n.text.chars().all(char::is_lowercase)
            && next.len() > 3
            && next.ends_with('s')
            && !["ss", "us", "is", "ics"]
                .iter()
                .any(|end| next.ends_with(end))
            && !listed(SINGULAR_IN_S, next)
        {
            let stem = &next[..next.len() - 1];
            if let Some(right) = paired(AFTER_PLURAL, after) {
                if dictionary().accepts(stem, false) {
                    self.swap(
                        i + 2,
                        i + 2,
                        "The verb doesn\u{2019}t agree with its subject",
                        right,
                    );
                    return true;
                }
            }
        }
        if key == "its"
            && listed(ITS_PREDICATE, next)
            && (third.is_none()
                || listed(
                    "on in at there here outside today now and but because to that",
                    after,
                ))
        {
            self.swap(
                i,
                i,
                "\u{201c}It\u{2019}s\u{201d} means \u{201c}it is\u{201d} or \u{201c}it has\u{201d}",
                "it's",
            );
            return true;
        }
        if key == "me" && next == "and" {
            let other = match after {
                "him" => Some("he"),
                "her"
                    if i + 3 >= words.len()
                        || !self.joined(i + 2)
                        || !listed(THEIRS, self.key(i + 3)) =>
                {
                    Some("she")
                }
                _ => None,
            };
            if let Some(other) = other {
                let fix = format!("{other} and I");
                self.swap(
                    i,
                    i + 2,
                    "As the subject, say the other person first, then \u{201c}I\u{201d}",
                    &fix,
                );
                return true;
            }
        }
        if key == "there" && listed(THEIRS, next) && third.is_some() {
            self.swap(i, i, "\u{201c}Their\u{201d} shows who owns it", "their");
            return true;
        }
        if key == "yesterday" && listed("i we they you he she it", next) {
            if let Some(right) = paired(YESTERDAY, after) {
                self.swap(i + 2, i + 2, "Use the past tense for yesterday", right);
                return true;
            }
        }
        false
    }

    fn spacing_rules(&mut self) {
        let text = self.text;
        let c: Vec<(usize, char)> = text.char_indices().collect();
        let mut k = 0;
        while k < c.len() {
            if c[k].1 != ' ' {
                k += 1;
                continue;
            }
            let from = k;
            while k < c.len() && c[k].1 == ' ' {
                k += 1;
            }
            let (Some(&(end, after)), true) = (c.get(k), from > 0) else {
                continue;
            };
            let before = c[from - 1].1;
            let start = c[from].0;
            let beyond = c.get(k + 1).map(|&(_, ch)| ch);
            let closes = beyond.is_none_or(|ch| is_blank(ch) || ch == '"' || ch == '\u{201d}');
            let stray = match after {
                ',' | '.' | '!' | '?' => closes,
                ';' | ':' => closes && k - from == 1,
                _ => false,
            };
            if stray && before.is_alphanumeric() {
                self.mark(
                    start,
                    end + 1,
                    "No space before punctuation",
                    &[after.to_string().as_str()],
                );
            } else if (2..=3).contains(&(k - from))
                && (before.is_alphanumeric() || before == ',')
                && after.is_alphanumeric()
            {
                self.mark(start, end, "Extra space", &[" "]);
            }
        }
    }

    fn sentence_rules(&mut self) {
        let words = self.words;
        let text = self.text;
        for pair in words.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let between = &text[a.end..b.start];
            if between == "," && a.text.len() > 1 && b.text.len() > 1 {
                let fix = format!("{}, {}", a.text, b.text);
                self.mark(a.start, b.end, "Put a space after a comma", &[fix.as_str()]);
                continue;
            }
            let mut mark = between.chars();
            let ends = matches!(mark.next(), Some('.' | '!' | '?'))
                && !mark.as_str().is_empty()
                && mark.all(is_blank);
            // A real word before, all lower case after, and nothing joined
            // on to it ("example.com", "iPhone").
            if ends
                && a.text.chars().count() >= 3
                && !listed(ABBREVIATIONS, &a.key)
                && b.text.chars().count() >= 2
                && b.text.chars().all(char::is_lowercase)
                && !text[b.end..].starts_with(['.', '@', '/'])
            {
                let fix = capitalised(b.text);
                self.mark(
                    b.start,
                    b.end,
                    "Start a sentence with a capital letter",
                    &[fix.as_str()],
                );
            }
        }
    }
}

/// The mistakes in one paragraph, whose words are `words`.
pub fn check(text: &str, words: &[Word<'_>]) -> Vec<Mistake> {
    let mut scan = Scan {
        text,
        words,
        found: Vec::new(),
    };
    for i in 0..words.len() {
        scan.word_rules(i);
    }
    scan.spacing_rules();
    scan.sentence_rules();
    scan.found
}

#[cfg(test)]
mod tests {
    use super::{check, words};

    fn first_fix(text: &str) -> Option<String> {
        let found = check(text, &words(text));
        let m = found.first()?;
        Some(format!(
            "{}{}{}",
            &text[..m.start],
            m.fixes.first()?,
            &text[m.end..]
        ))
    }

    #[test]
    fn each_rule_catches_its_mistake_and_fixes_it() {
        for (wrong, right) in [
            ("It is the the coldest planet", "It is the coldest planet"),
            ("It is a ice giant", "It is an ice giant"),
            ("It has an unique tilt", "It has a unique tilt"),
            ("He don't agree", "He doesn't agree"),
            ("They was late", "They were late"),
            ("I is ready", "I am ready"),
            (
                "Uranus is cold because it have no heat",
                "Uranus is cold because it has no heat",
            ),
            ("These is the rings", "These are the rings"),
            ("The planets is round", "The planets are round"),
            (
                "Uranus are the seventh planet",
                "Uranus is the seventh planet",
            ),
            (
                "She walk to school every day",
                "She walks to school every day",
            ),
            ("I seen the movie", "I saw the movie"),
            ("It effect the weather", "It affects the weather"),
            ("Its cold on Uranus", "It's cold on Uranus"),
            ("Me and him went home", "He and I went home"),
            ("There dog is big", "Their dog is big"),
            (
                "Yesterday we go to the museum",
                "Yesterday we went to the museum",
            ),
            (
                "Uranus is cold and it have rings",
                "Uranus is cold and it has rings",
            ),
            ("There is many moons", "There are many moons"),
            ("We could of won", "We could have won"),
            ("She has went home", "She has gone home"),
            ("It didn't went well", "It didn't go well"),
            ("It is more colder there", "It is colder there"),
            ("Your welcome", "You're welcome"),
            ("Its a gas giant", "It's a gas giant"),
            ("Their is a storm", "There is a storm"),
            ("They have there own moons", "They have their own moons"),
            ("It is bigger then Earth", "It is bigger than Earth"),
            ("He is taller then me", "He is taller than me"),
            ("Everyone are invited", "Everyone is invited"),
            ("It costs to much", "It costs too much"),
            ("How much planets exist", "How many planets exist"),
            ("My friend and i went", "My friend and I went"),
            ("It is cold , and windy", "It is cold, and windy"),
            ("It is very  cold", "It is very cold"),
            ("It is cold,and windy", "It is cold, and windy"),
            (
                "It is cold. the wind is fast",
                "It is cold. The wind is fast",
            ),
        ] {
            assert_eq!(first_fix(wrong).as_deref(), Some(right), "{wrong}");
        }
    }

    #[test]
    fn correct_text_is_left_alone() {
        for text in [
            "If he were here, we would go",
            "Does it have rings?",
            "The news is good",
            "The physics is hard",
            "The bus is late",
            "Earth and Mars are planets",
            "Its cold surface is icy",
            "There he is",
            "The United States is large",
            "What does he want",
            "Let it go",
            "Tom and she are friends",
            "They said that that was fine",
            "He had had enough",
            "An hour later, a university opened",
            "A Uranus year is 84 Earth years",
            "It took an MRI and a NASA probe",
            "Plan A includes everything",
            "World War I is over",
            "We should of course go",
            "It has many more smaller moons",
            "See e.g. the table below",
            "Rocks, ice, etc. are common",
            "Visit example.com for more",
            "It cools further, then freezes",
            "Uranus takes 84 Earth years to complete one orbit around the Sun.",
            "A child born today would be 84 before Uranus returns to today's position.",
            "Axial tilt: 98\u{b0} \u{2014} nearly on its side!",
            "It also rotates backward (retrograde) compared to most planets.",
            "The rings of Uranus are dark.  They were found in 1977.",
        ] {
            let found = check(text, &words(text));
            assert!(
                found.is_empty(),
                "{text}: {:?}",
                found
                    .iter()
                    .map(|m| (m.message, &text[m.start..m.end]))
                    .collect::<Vec<_>>()
            );
        }
    }
}
