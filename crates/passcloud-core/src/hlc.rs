use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// When an edit happened: a time that never runs backwards, so any two devices agree on which edit is newer.
/// Written as `milliseconds:count:writer`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hlc {
    pub ms: u64,
    count: u32,
    /// Random per process. Only breaks ties.
    writer: u32,
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{:08x}", self.ms, self.count, self.writer)
    }
}

impl FromStr for Hlc {
    type Err = &'static str;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let mut parts = text.split(':');
        let mut next = || parts.next().ok_or("a time has three parts");
        let bad = |_| "a time part is not a number";
        let (ms, count, writer) = (next()?, next()?, next()?);
        Ok(Self {
            ms: ms.parse().map_err(bad)?,
            count: count.parse().map_err(bad)?,
            writer: u32::from_str_radix(writer, 16).map_err(bad)?,
        })
    }
}

impl Serialize for Hlc {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Hlc {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

pub(crate) struct Clock(Hlc);

impl Clock {
    pub fn new(writer: u32) -> Self {
        Self(Hlc { ms: 0, count: 0, writer })
    }

    /// Later than every time returned or observed so far, even if the system clock went back.
    pub fn tick(&mut self, now_ms: u64) -> Hlc {
        if now_ms > self.0.ms {
            (self.0.ms, self.0.count) = (now_ms, 0);
        } else {
            self.0.count += 1;
        }
        self.0.clone()
    }

    pub fn observe(&mut self, seen: &Hlc) {
        (self.0.ms, self.0.count) = (self.0.ms, self.0.count).max((seen.ms, seen.count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_goes_back() {
        let mut clock = Clock::new(1);
        let a = clock.tick(1000);
        let b = clock.tick(400);
        assert!(b > a);
        let remote = Clock::new(2).tick(9000);
        clock.observe(&remote);
        assert!(clock.tick(1001) > remote);
    }

    #[test]
    fn text_round_trips() {
        let time = Clock::new(0xab).tick(1_766_500_000_000);
        assert_eq!(time.to_string(), "1766500000000:0:000000ab");
        assert_eq!(time.to_string().parse(), Ok(time));
        assert!("5:x:1".parse::<Hlc>().is_err());
    }
}
