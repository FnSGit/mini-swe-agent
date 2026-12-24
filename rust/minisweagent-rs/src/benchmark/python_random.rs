//! CPython's `random.Random(seed).shuffle` (MT19937 + `randbelow`) so shuffled benchmark
//! instance order matches the Python runners.

pub struct PyRandom {
    state: [u32; 624],
    index: usize,
}

impl PyRandom {
    /// Python's `random.seed(int)` seeds MT19937 with `init_by_array` over the int's 32-bit
    /// words, not `init_genrand`.
    pub fn new(seed: u32) -> Self {
        let mut state = [0u32; 624];
        init_genrand(&mut state, 19650218);
        let key = [seed];
        let mut i = 1usize;
        let mut j = 0usize;
        for _ in 0..624usize.max(key.len()) {
            state[i] = (state[i] ^ ((state[i - 1] ^ (state[i - 1] >> 30)).wrapping_mul(1664525)))
                .wrapping_add(key[j])
                .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                state[0] = state[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
        }
        for _ in 0..623 {
            state[i] = (state[i]
                ^ ((state[i - 1] ^ (state[i - 1] >> 30)).wrapping_mul(1566083941)))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                state[0] = state[623];
                i = 1;
            }
        }
        state[0] = 0x80000000;
        Self { state, index: 624 }
    }

    fn generate(&mut self) -> u32 {
        if self.index >= 624 {
            self.twist();
        }
        let mut y = self.state[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        y
    }

    fn twist(&mut self) {
        for i in 0..624 {
            let y = (self.state[i] & 0x80000000) | (self.state[(i + 1) % 624] & 0x7fffffff);
            let mut next = y >> 1;
            if y & 1 != 0 {
                next ^= 0x9908b0df;
            }
            self.state[i] = self.state[(i + 397) % 624] ^ next;
        }
        self.index = 0;
    }

    fn getrandbits(&mut self, bits: u32) -> u32 {
        if bits == 0 {
            return 0;
        }
        self.generate() >> (32 - bits)
    }

    fn randbelow(&mut self, n: u32) -> u32 {
        let bits = 32 - n.leading_zeros();
        loop {
            let r = self.getrandbits(bits);
            if r < n {
                return r;
            }
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.randbelow(i as u32 + 1) as usize;
            items.swap(i, j);
        }
    }
}

fn init_genrand(state: &mut [u32; 624], seed: u32) {
    state[0] = seed;
    for i in 1..624 {
        state[i] = 1812433253u32
            .wrapping_mul(state[i - 1] ^ (state[i - 1] >> 30))
            .wrapping_add(i as u32);
    }
}
