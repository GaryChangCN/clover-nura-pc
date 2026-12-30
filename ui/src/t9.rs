//! A compact, read-only index over the Rime Ice dictionaries shipped on Clover.
//! Store byte offsets into the original data, never typed text or usage history.
use std::{fs, io::Read, path::Path};

pub const MAX: usize = 18;
pub const KEYS: [&str; 8] = ["ABC", "DEF", "GHI", "JKL", "MNO", "PQRS", "TUV", "WXYZ"];

fn number(pinyin: &str) -> Option<u64> {
    let mut n = 0u64;
    for ch in pinyin.bytes().filter(|&c| c != b' ') {
        if !ch.is_ascii_lowercase() || n >= 100_000_000_000_000_000 {
            return None;
        }
        n = n * 10 + u64::from(b"22233344455566677778889999"[(ch - b'a') as usize] - b'0');
    }
    (n > 0).then_some(n)
}

#[derive(Debug)]
pub struct Word<'a> {
    pub text: &'a str,
    pub pinyin: &'a str,
    pub used: usize,
}

pub struct Dictionary {
    text: String,
    entries: Vec<(u64, std::cmp::Reverse<u32>, u32)>,
}
impl Dictionary {
    pub fn load(dir: &Path) -> Option<Self> {
        let mut text = String::new();
        for name in ["8105", "base"] {
            let f = fs::File::open(dir.join(format!("{name}.dict.yaml"))).ok()?;
            if !f.metadata().ok()?.is_file() {
                return None;
            }
            f.take(32 << 20).read_to_string(&mut text).ok()?;
            text.push('\n');
        }
        let dict = Self::parse(text);
        (!dict.entries.is_empty()).then_some(dict)
    }
    fn parse(text: String) -> Self {
        let mut entries = Vec::with_capacity(text.len() / 28);
        let mut offset = 0;
        for line in text.split_inclusive('\n') {
            let at = offset;
            offset += line.len() as u32;
            let mut cols = line.trim_end().split('\t');
            let Some(word) = cols
                .next()
                .filter(|w| !w.is_empty() && !w.starts_with('#') && w.chars().count() <= 10)
            else {
                continue;
            };
            let Some(n) = cols.next().and_then(number) else {
                continue;
            };
            if word.chars().any(char::is_control) {
                continue;
            }
            let weight = cols.next().and_then(|w| w.parse().ok()).unwrap_or(0);
            entries.push((n, std::cmp::Reverse(weight), at));
        }
        entries.sort_unstable();
        Self { text, entries }
    }
    pub fn words(&self, digits: &str) -> Vec<Word<'_>> {
        let mut words = vec![];
        if digits.len() > MAX || !digits.bytes().all(|c| (b'2'..=b'9').contains(&c)) {
            return words;
        }
        let Ok(mut n) = digits.parse::<u64>() else {
            return words;
        };
        // Prefer whole phrases. Keep shorter matches to allow manual segmentation.
        let mut seen = std::collections::HashSet::new();
        for used in (1..=digits.len()).rev() {
            let from = self.entries.partition_point(|v| v.0 < n);
            for &(_, _, offset) in self.entries[from..].iter().take_while(|v| v.0 == n) {
                let mut cols = self.text[offset as usize..]
                    .lines()
                    .next()
                    .unwrap()
                    .split('\t');
                let (text, pinyin) = (cols.next().unwrap(), cols.next().unwrap());
                if seen.insert((text, used)) {
                    words.push(Word { text, pinyin, used });
                }
            }
            n /= 10;
        }
        words
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t9_groups_and_phrases() {
        for (i, k) in KEYS.iter().enumerate() {
            for c in k.chars() {
                assert_eq!(
                    number(&c.to_ascii_lowercase().to_string()),
                    Some(i as u64 + 2)
                );
            }
        }
        let dict = Dictionary::parse("你\tni\t30\n米\tmi\t4\n你好\tni hao\t1\n错\tA\t8\n".into());
        assert_eq!(dict.words("64")[0].text, "你");
        let result = dict.words("644269");
        assert_eq!(
            (result[0].text, result[0].pinyin, result[0].used),
            ("你好", "ni hao", 5)
        );
        assert_eq!(result[1].used, 2);
        for bad in ["", "0", "&", "11", "abc", "6442💬", "2222222222222222222"] {
            assert!(dict.words(bad).is_empty())
        }
    }
    #[test]
    fn shipped_words() {
        let Some(dir) = std::env::var_os("CLOVER_TEST_DICT") else {
            return;
        };
        let dict = Dictionary::load(Path::new(&dir)).unwrap();
        for (keys, word) in [
            ("64426", "你好"),
            ("94664486", "中国"),
            ("2345464", "北京"),
            ("96636", "我们"),
            ("943943", "谢谢"),
        ] {
            let result = dict.words(keys);
            let rank = result.iter().position(|w| w.text == word).unwrap();
            println!("{keys} {word} rank {}", rank + 1);
            assert!(rank < 5);
        }
    }
}
