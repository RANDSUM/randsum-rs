//! Where die values come from: a random source, or a replay of fixed values.

use crate::error::Error;

/// The faces a die can show when one value is drawn.
#[derive(Clone, Copy, Debug)]
pub enum Faces<'a> {
    /// The integers `low` to `high`: standard, percentile, Fate, zero-bias and geometric dice,
    /// and the die of an explode sequence.
    Range {
        /// The lowest face.
        low: i64,
        /// The highest face.
        high: i64,
    },
    /// The listed faces of a Custom Faces die, numeric or not.
    Listed(usize),
    /// What is left of a draw die's pass through its faces (Section 4.4).
    Remaining(&'a [i64]),
}

impl Faces<'_> {
    /// How many faces there are.
    pub fn len(&self) -> u64 {
        match *self {
            Faces::Range { low, high } => high.abs_diff(low) + 1,
            Faces::Listed(n) => n as u64,
            Faces::Remaining(left) => left.len() as u64,
        }
    }

    /// Whether there are no faces.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// A source of die values. Each call draws one value, as a 0-based index into `faces`.
pub trait DieSource {
    /// Picks one of `faces`.
    ///
    /// # Errors
    /// When the source cannot give a value, such as a replay that has run out.
    fn pick(&mut self, faces: Faces<'_>) -> Result<u64, Error>;
}

/// A random source: xoshiro256** seeded from the operating system's hash keys,
/// mapped to faces without bias by rejection sampling (Section 13.4).
///
/// It is not cryptographically secure. Where people can see earlier results and
/// rely on later ones, supply a [`DieSource`] backed by a CSPRNG.
#[derive(Clone, Debug)]
pub struct SystemRandom {
    state: [u64; 4],
}

impl SystemRandom {
    /// A source seeded from the operating system.
    pub fn new() -> Self {
        use std::hash::{BuildHasher, Hasher};
        let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        hasher.write_u128(now);
        Self::seeded(hasher.finish())
    }

    /// A source with a fixed seed, for repeatable rolls.
    pub fn seeded(seed: u64) -> Self {
        // SplitMix64 fills the state, as the xoshiro authors recommend.
        let mut x = seed;
        let mut next = || {
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        };
        SystemRandom {
            state: [next(), next(), next(), next()],
        }
    }

    fn next_u64(&mut self) -> u64 {
        let s = &mut self.state;
        let result = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        result
    }

    /// A uniform integer in `0..n`, by rejection sampling; 0 when `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        if n == 0 {
            return 0;
        }
        // Reject the top values that would make some remainders more likely.
        let zone = u64::MAX - (u64::MAX % n + 1) % n;
        loop {
            let r = self.next_u64();
            if r <= zone {
                return r % n;
            }
        }
    }
}

impl Default for SystemRandom {
    fn default() -> Self {
        Self::new()
    }
}

impl DieSource for SystemRandom {
    fn pick(&mut self, faces: Faces<'_>) -> Result<u64, Error> {
        Ok(self.below(faces.len()))
    }
}

/// Replays fixed die values, in the order they are drawn, as the conformance vectors do (Section 11.3).
///
/// A value is the face a die shows; on a Custom Faces die it is the face's 1-based position.
#[derive(Clone, Debug)]
pub struct Replay {
    values: Vec<i64>,
    next: usize,
}

impl Replay {
    /// A replay of `values`.
    pub fn new(values: Vec<i64>) -> Self {
        Replay { values, next: 0 }
    }

    /// How many values have been drawn.
    pub fn calls(&self) -> usize {
        self.next
    }
}

impl DieSource for Replay {
    fn pick(&mut self, faces: Faces<'_>) -> Result<u64, Error> {
        let Some(&value) = self.values.get(self.next) else {
            return Err(Error::source(format!(
                "the replay ran out after {} values",
                self.values.len()
            )));
        };
        self.next += 1;
        let index = match faces {
            Faces::Range { low, high } => {
                (low..=high).contains(&value).then(|| value.abs_diff(low))
            }
            Faces::Listed(n) => u64::try_from(value - 1).ok().filter(|&i| i < n as u64),
            Faces::Remaining(left) => left.iter().position(|&v| v == value).map(|i| i as u64),
        };
        index.ok_or_else(|| {
            Error::source(format!(
                "the replayed value {value} is not a face the die can show"
            ))
        })
    }
}
