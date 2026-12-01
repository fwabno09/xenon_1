//! Spelling: the bundled English (US) dictionary, read offline.
//!
//! The word list is SCOWL's Hunspell `en_US` (`assets/dict/`, licence
//! beside it and in `NOTICE`). Its affix file uses only prefixes, suffixes
//! and simple end-of-word conditions, so it is expanded once into a table
//! of every accepted word; the Hunspell engine itself is not needed, and
//! this crate takes no dependency for it. Compound rules, which that file
//! uses only for ordinals such as "21st", are not expanded: words with
//! digits in them are not checked.

use std::collections::BTreeMap;
use std::sync::OnceLock;

const DIC: &str = include_str!("../assets/dict/en_US.dic");
const AFF: &str = include_str!("../assets/dict/en_US.aff");

/// Ordinary words the 2020 list lacks and slides use.
const ALSO_WORDS: &str = "exoplanets apps chatbot chatbots emojis selfies hashtags podcasts \
datasets microplastics livestream livestreaming unfollow doomscrolling unbreathable recycler \
recyclers webserver webservers plaintext lookups cryptographically postsecondary underserved \
callout callouts textbox textboxes pptx";

/// Frequent misspellings and what was meant, best guess first. These come
/// before anything found by distance.
const KNOWN_MISTAKES: &str = "teh=the;hte=the;adn=and;nad=and;alot=a lot;aswell=as well;\
infact=in fact;incase=in case;noone=no one;thier=their;becuase=because;becasue=because;\
beacuse=because;becouse=because;recieve=receive;recieved=received;seperate=separate;\
seperately=separately;definately=definitely;defiantely=definitely;occured=occurred;\
occuring=occurring;untill=until;wich=which;whcih=which;wierd=weird;beleive=believe;\
acheive=achieve;enviroment=environment;goverment=government;tommorow=tomorrow;\
tommorrow=tomorrow;accomodate=accommodate;neccessary=necessary;necesary=necessary;\
arguement=argument;begining=beginning;calender=calendar;concious=conscious;\
existance=existence;foriegn=foreign;freind=friend;grammer=grammar;independant=independent;\
knowlege=knowledge;millenium=millennium;publically=publicly;succesful=successful;\
sucessful=successful;suprise=surprise;truely=truly;writting=writing;wirting=writing;\
dont=don't;doesnt=doesn't;didnt=didn't;isnt=isn't;wasnt=wasn't;werent=weren't;\
arent=aren't;hasnt=hasn't;havent=haven't;hadnt=hadn't;wouldnt=wouldn't;shouldnt=shouldn't;\
couldnt=couldn't;im=I'm;ive=I've;youre=you're;theyre=they're;thats=that's;whats=what's;\
waht=what;taht=that;tihs=this;thsi=this;whith=with;wiht=with;hwo=how;yuo=you;\
peice=piece;posess=possess;reccomend=recommend;recomend=recommend;tendancy=tendency;\
temperture=temperature;tempature=temperature;atmoshpere=atmosphere;gravitty=gravity;\
moutain=mountain;sceince=science;speach=speech;stragegy=strategy;langauge=language;\
probly=probably;prolly=probably;realy=really;finaly=finally;usualy=usually;thru=through";

/// Common words, which win when two candidates are equally close.
const COMMON: &str = "the be to of and a in that have i it for not on with he as you do at \
this but his by from they we say her she or an will my one all would there their what so up \
out if about who get which go me when make can like time no just him know take people into \
year your good some could them see other than then now look only come its over think also \
back after use two how our work first well way even new want because any these give day most \
us is are was were been has had did does said made went words word very much many more long \
little own old right big high different small large next early young important few public \
same able planet planets earth sun moon star stars space system solar orbit rotation ice gas \
giant cold hot water wind year years day days hours light dark world life hand part child \
eye woman man place week case point company number group problem fact being through where \
before between under again while each should still such here both life never down off always \
those school state family student students country question during without however around \
small found called discovered takes slide presentation data report results team plan project \
market sales price growth study research science history energy heat mass size distance \
surface atmosphere temperature because really something example information business";

/// Parts of hyphenated words that are not words alone.
const HYPHEN_PARTS: &str = "anti auto bi co counter de e ex extra infra inter intra macro \
micro mid mini multi nano neo non post pre pro proto pseudo quasi re semi socio sub super tri \
ultra un";

struct Affix {
    prefix: bool,
    cross: bool,
    flag: char,
    strip: String,
    add: String,
    /// The end (or, for a prefix, the start) a word must have: one set of
    /// allowed characters per position, `true` meaning "none of these".
    when: Vec<(bool, String)>,
}

impl Affix {
    fn apply(&self, word: &str) -> Option<String> {
        let chars: Vec<char> = word.chars().collect();
        if chars.len() < self.when.len() {
            return None;
        }
        let from = if self.prefix {
            0
        } else {
            chars.len() - self.when.len()
        };
        for (&c, (none_of, set)) in chars.iter().skip(from).zip(&self.when) {
            if set.contains(c) == *none_of {
                return None;
            }
        }
        if self.prefix {
            word.strip_prefix(&self.strip)
                .map(|rest| format!("{}{rest}", self.add))
        } else {
            word.strip_suffix(&self.strip)
                .map(|stem| format!("{stem}{}", self.add))
        }
    }
}

fn parse_affixes(aff: &str) -> Vec<Affix> {
    let mut out = Vec::new();
    let mut cross: BTreeMap<(bool, char), bool> = BTreeMap::new();
    for line in aff.lines() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let prefix = match f.first() {
            Some(&"PFX") => true,
            Some(&"SFX") => false,
            _ => continue,
        };
        let Some(flag) = f.get(1).and_then(|s| s.chars().next()) else {
            continue;
        };
        if f.len() == 4 {
            cross.insert((prefix, flag), f[2] == "Y");
        } else if f.len() >= 5 {
            let mut when = Vec::new();
            let mut c = f[4].chars();
            while let Some(first) = c.next() {
                if first == '[' {
                    let set: String = c.by_ref().take_while(|&x| x != ']').collect();
                    match set.strip_prefix('^') {
                        Some(rest) => when.push((true, rest.to_string())),
                        None => when.push((false, set)),
                    }
                } else if first == '.' {
                    when.push((true, String::new()));
                } else {
                    when.push((false, first.to_string()));
                }
            }
            let or_empty = |s: &str| {
                if s == "0" {
                    String::new()
                } else {
                    s.to_string()
                }
            };
            out.push(Affix {
                prefix,
                cross: cross.get(&(prefix, flag)).copied().unwrap_or(false),
                flag,
                strip: or_empty(f[2]),
                add: or_empty(f[3]),
                when,
            });
        }
    }
    out
}

/// One accepted spelling, as written in the dictionary.
struct Form {
    text: String,
    /// `false` for what the dictionary marks NOSUGGEST: accepted, never offered.
    offer: bool,
}

pub struct Dictionary {
    /// Lower-case word to the spellings accepted for it.
    words: BTreeMap<String, Vec<Form>>,
    mistakes: BTreeMap<&'static str, &'static str>,
    common: BTreeMap<&'static str, ()>,
    hyphen_parts: BTreeMap<&'static str, ()>,
}

/// The dictionary, built on first use.
pub fn dictionary() -> &'static Dictionary {
    static DICTIONARY: OnceLock<Dictionary> = OnceLock::new();
    DICTIONARY.get_or_init(Dictionary::build)
}

fn is_all_caps(word: &str) -> bool {
    !word.chars().any(|c| c.is_ascii_lowercase())
}

/// Is every letter after the first lower case, and the first a capital?
fn is_title(word: &str) -> bool {
    let mut c = word.chars();
    c.next().is_some_and(|f| f.is_ascii_uppercase()) && !c.any(|x| x.is_ascii_uppercase())
}

impl Dictionary {
    fn build() -> Self {
        fn put(words: &mut BTreeMap<String, Vec<Form>>, text: String, offer: bool) {
            let forms = words.entry(text.to_ascii_lowercase()).or_default();
            if !forms.iter().any(|f| f.text == text) {
                forms.push(Form { text, offer });
            }
        }
        let affixes = parse_affixes(AFF);
        let mut words = BTreeMap::new();
        for line in DIC.lines().skip(1) {
            let (word, flags) = line.trim().split_once('/').unwrap_or((line.trim(), ""));
            if word.is_empty() || word.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            let offer = !flags.contains('!');
            put(&mut words, word.to_string(), offer);
            for affix in affixes.iter().filter(|a| flags.contains(a.flag)) {
                let Some(made) = affix.apply(word) else {
                    continue;
                };
                if affix.cross && !affix.prefix {
                    for pre in affixes
                        .iter()
                        .filter(|p| p.prefix && p.cross && flags.contains(p.flag))
                    {
                        if let Some(both) = pre.apply(&made) {
                            put(&mut words, both, offer);
                        }
                    }
                }
                put(&mut words, made, offer);
            }
        }
        for word in ALSO_WORDS.split_whitespace() {
            put(&mut words, word.to_string(), true);
        }
        Self {
            words,
            mistakes: KNOWN_MISTAKES
                .split(';')
                .filter_map(|p| p.split_once('='))
                .collect(),
            common: COMMON.split_whitespace().map(|w| (w, ())).collect(),
            hyphen_parts: HYPHEN_PARTS.split_whitespace().map(|w| (w, ())).collect(),
        }
    }

    /// Whether `word` is in the dictionary with a capitalisation it allows:
    /// "paris" is wrong, while "Planet" and "PLANET" are both fine.
    fn listed(&self, word: &str) -> bool {
        self.words
            .get(&word.to_ascii_lowercase())
            .is_some_and(|forms| {
                is_all_caps(word)
                    || forms.iter().any(|f| {
                        f.text == word
                            || (is_title(word) && !f.text.chars().any(|c| c.is_ascii_uppercase()))
                    })
            })
    }

    /// Whether `word` should be left without a red line. `hyphenated` says
    /// it is one part of a hyphenated word.
    pub fn accepts(&self, word: &str, hyphenated: bool) -> bool {
        // Single letters, and words in other alphabets or with accents
        // (which this unaccented list cannot judge), are never marked.
        if word.chars().count() < 2 || !word.chars().all(|c| c.is_ascii() || c == '\u{2019}') {
            return true;
        }
        let word = word.replace('\u{2019}', "'");
        if self.listed(&word) {
            return true;
        }
        for ending in ["'s", "'S"] {
            if word
                .strip_suffix(ending)
                .is_some_and(|base| self.listed(base))
            {
                return true;
            }
        }
        if word
            .strip_suffix('\'')
            .is_some_and(|base| self.listed(base))
        {
            return true;
        }
        if hyphenated
            && self
                .hyphen_parts
                .contains_key(word.to_ascii_lowercase().as_str())
        {
            return true;
        }
        // Short all-capitals words are acronyms, and a capital inside a
        // word is a name somebody coined (PowerPoint, GPUs).
        let caps = is_all_caps(&word);
        (caps && word.len() <= 5) || (!caps && word.chars().skip(1).any(|c| c.is_ascii_uppercase()))
    }

    /// Up to five replacements for `word`, best first, capitalised as it is.
    pub fn suggest(&self, word: &str) -> Vec<String> {
        const LIMIT: f32 = 2.5;
        let curly = word.contains('\u{2019}');
        let plain = word.replace('\u{2019}', "'");
        let lower = plain.to_ascii_lowercase();
        if lower.len() > 40 || !lower.is_ascii() {
            return Vec::new();
        }
        let mut best: Vec<String> = Vec::new();
        if let Some(known) = self.mistakes.get(lower.as_str()) {
            best.push((*known).to_string());
        }
        // The same letters with the capitals the dictionary wants.
        if let Some(forms) = self.words.get(&lower) {
            best.extend(forms.iter().filter(|f| f.offer).map(|f| f.text.clone()));
        }

        let typed = lower.as_bytes();
        let reach = if typed.len() <= 3 { 1.4 } else { LIMIT };
        let mut near: Vec<(f32, &str)> = Vec::new();
        for (key, forms) in &self.words {
            if key.len().abs_diff(typed.len()) > 2 || key == &lower || !key.is_ascii() {
                continue;
            }
            let Some(form) = forms.iter().find(|f| f.offer) else {
                continue;
            };
            let Some(mut cost) = distance(typed, key.as_bytes(), reach) else {
                continue;
            };
            if self.common.contains_key(key.as_str()) {
                cost -= 0.45;
            }
            if typed.first() != key.as_bytes().first() {
                cost += 0.35;
            }
            // A name is a poor guess for a word typed in lower case, and a
            // possessive for a word typed without one.
            if form.text != *key && plain == lower {
                cost += 0.5;
            }
            if key.ends_with("'s") && !lower.ends_with("'s") {
                cost += 0.7;
            }
            near.push((cost, form.text.as_str()));
        }
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)));
        best.extend(near.into_iter().take(8).map(|(_, text)| text.to_string()));

        let mut out: Vec<String> = Vec::new();
        for guess in best {
            let mut shown = if plain.len() > 1 && is_all_caps(&plain) {
                guess.to_ascii_uppercase()
            } else if plain.starts_with(|c: char| c.is_ascii_uppercase()) {
                capitalised(&guess)
            } else {
                guess
            };
            if curly {
                shown = shown.replace('\'', "\u{2019}");
            }
            if shown != word && !out.contains(&shown) {
                out.push(shown);
            }
            if out.len() == 5 {
                break;
            }
        }
        out
    }
}

/// `word` with its first letter in upper case.
pub fn capitalised(word: &str) -> String {
    let mut c = word.chars();
    c.next()
        .map_or_else(String::new, |first| first.to_uppercase().chain(c).collect())
}

/// How far a typed word is from a candidate, in the slips people make:
/// two letters swapped, a doubled letter missed, one vowel for another all
/// cost less than an arbitrary change. `None` beyond `limit`.
fn distance(typed: &[u8], want: &[u8], limit: f32) -> Option<f32> {
    const MAX: usize = 43;
    if typed.len() >= MAX || want.len() >= MAX {
        return None;
    }
    let vowel = |c: u8| b"aeiouy".contains(&c);
    let mut two_back = [0.0f32; MAX];
    let mut back = [0.0f32; MAX];
    let mut row = [0.0f32; MAX];
    let mut edge = 0.0f32;
    for slot in back.iter_mut().take(want.len() + 1) {
        *slot = edge;
        edge += 1.0;
    }
    for i in 1..=typed.len() {
        let a = typed[i - 1];
        row[0] = back[0] + 1.0;
        let mut least = row[0];
        for j in 1..=want.len() {
            let b = want[j - 1];
            let swap = if a == b {
                0.0
            } else if vowel(a) && vowel(b) {
                0.8
            } else {
                1.1
            };
            let extra = if i > 1 && typed[i - 2] == a {
                0.65
            } else {
                1.0
            };
            let missed = if j > 1 && want[j - 2] == b {
                0.65
            } else {
                0.95
            };
            let mut v = (back[j - 1] + swap)
                .min(back[j] + extra)
                .min(row[j - 1] + missed);
            if i > 1 && j > 1 && a == want[j - 2] && typed[i - 2] == b {
                v = v.min(two_back[j - 2] + 0.7);
            }
            row[j] = v;
            least = least.min(v);
        }
        // A swap can still reach back one row, hence the slack.
        if least > limit + 0.8 {
            return None;
        }
        two_back = back;
        back = row;
    }
    Some(back[want.len()]).filter(|&d| d <= limit)
}

#[cfg(test)]
mod tests {
    use super::dictionary;

    #[test]
    fn real_words_and_their_endings_are_accepted() {
        let d = dictionary();
        for word in [
            "planet",
            "Planets",
            "PLANETS",
            "orbiting",
            "discovered",
            "happiest",
            "happiness",
            "unhappy",
            "rereading",
            "Uranus",
            "Uranus's",
            "don't",
            "don\u{2019}t",
            "students'",
            "I'm",
            "colder",
            "rotation",
            "atmosphere",
            "exoplanets",
            "NASA",
            "PowerPoint",
            "GPUs",
        ] {
            assert!(d.accepts(word, false), "{word} is spelled correctly");
        }
        assert!(d.accepts("pre", true));
    }

    #[test]
    fn misspellings_are_caught() {
        let d = dictionary();
        for word in [
            "teh",
            "recieve",
            "planit",
            "definately",
            "Atmoshpere",
            "orbitting",
            "paris",
            "dont",
        ] {
            assert!(!d.accepts(word, false), "{word} is misspelled");
        }
    }

    #[test]
    fn the_word_that_was_meant_is_offered_first() {
        let d = dictionary();
        for (typed, meant) in [
            ("teh", "the"),
            ("recieve", "receive"),
            ("Recieve", "Receive"),
            ("alot", "a lot"),
            ("paris", "Paris"),
            ("palnet", "planet"),
            ("planit", "planet"),
            ("rotaton", "rotation"),
            ("presentaton", "presentation"),
            ("distence", "distance"),
        ] {
            let got = d.suggest(typed);
            assert_eq!(
                got.first().map(String::as_str),
                Some(meant),
                "{typed}: {got:?}"
            );
        }
    }
}
