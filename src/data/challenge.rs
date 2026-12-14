// SPDX-License-Identifier: GPL-3.0-only
//! "Solve a sum to dismiss" (Challenge.kt): sums for each level, and one attempt at dismissing.
//! Answers are always whole numbers from 0 to 999, so the keypad needs no minus.

use rand::Rng;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Op {
    Plus,
    Minus,
    Times,
}

impl Op {
    pub fn symbol(self) -> &'static str {
        match self {
            Op::Plus => "+",
            Op::Minus => "−",
            Op::Times => "×",
        }
    }
}

/// `a op1 b`, or `a op1 b op2 c` with times before plus and minus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Sum {
    pub a: i32,
    pub op1: Op,
    pub b: i32,
    pub op2: Option<Op>,
    pub c: i32,
}

fn apply(x: i32, op: Op, y: i32) -> i32 {
    match op {
        Op::Plus => x + y,
        Op::Minus => x - y,
        Op::Times => x * y,
    }
}

impl Sum {
    pub fn two(a: i32, op1: Op, b: i32) -> Sum {
        Sum { a, op1, b, op2: None, c: 0 }
    }
    pub fn three(a: i32, op1: Op, b: i32, op2: Op, c: i32) -> Sum {
        Sum { a, op1, b, op2: Some(op2), c }
    }
    pub fn answer(&self) -> i32 {
        match self.op2 {
            None => apply(self.a, self.op1, self.b),
            Some(op2) if op2 == Op::Times && self.op1 != Op::Times => apply(self.a, self.op1, apply(self.b, op2, self.c)),
            Some(op2) => apply(apply(self.a, self.op1, self.b), op2, self.c),
        }
    }
    /// "7 × 14 + 38"
    pub fn text(&self) -> String {
        let first = format!("{} {} {}", self.a, self.op1.symbol(), self.b);
        match self.op2 {
            None => first,
            Some(op) => format!("{first} {} {}", op.symbol(), self.c),
        }
    }
}

pub const OFF: i32 = 0;
pub const EASY: i32 = 1;
pub const MEDIUM: i32 = 2;
pub const HARD: i32 = 3;

/// A sum for [level] (1 easy … 3 hard).
pub fn generate(level: i32, r: &mut impl Rng) -> Sum {
    match level.clamp(EASY, HARD) {
        EASY => {
            if r.gen_bool(0.5) {
                Sum::two(r.gen_range(2..21), Op::Plus, r.gen_range(2..21))
            } else {
                let a = r.gen_range(10..31);
                Sum::two(a, Op::Minus, r.gen_range(2..a - 1))
            }
        }
        MEDIUM => match r.gen_range(0..3) {
            0 => Sum::two(r.gen_range(12..90), Op::Plus, r.gen_range(12..90)),
            1 => {
                let a = r.gen_range(40..100);
                Sum::two(a, Op::Minus, r.gen_range(11..a - 9))
            }
            _ => Sum::two(r.gen_range(3..10), Op::Times, r.gen_range(6..13)),
        },
        _ => match r.gen_range(0..3) {
            0 => Sum::three(r.gen_range(6..13), Op::Times, r.gen_range(11..20), Op::Plus, r.gen_range(11..100)),
            1 => {
                let a = r.gen_range(6..13);
                let b = r.gen_range(11..20);
                Sum::three(a, Op::Times, b, Op::Minus, r.gen_range(11..(a * b).min(100)))
            }
            _ => Sum::three(r.gen_range(11..100), Op::Plus, r.gen_range(6..13), Op::Times, r.gen_range(11..20)),
        },
    }
}

pub const MAX_WRONG: u32 = 3;
pub const MAX_DIGITS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Correct,
    Wrong(u32),
    NewSum,
}

/// One attempt: the current sum and the wrong answers given for it. After 3 wrong answers there's
/// a fresh sum, so nobody is stuck on one they can't do.
pub struct Session {
    level: i32,
    pub sum: Sum,
    pub wrong: u32,
}

impl Session {
    pub fn new(level: i32) -> Session {
        Session { level, sum: generate(level, &mut rand::thread_rng()), wrong: 0 }
    }
    pub fn submit(&mut self, answer: Option<i32>) -> Outcome {
        if answer == Some(self.sum.answer()) {
            return Outcome::Correct;
        }
        self.wrong += 1;
        if self.wrong >= MAX_WRONG {
            self.sum = generate(self.level, &mut rand::thread_rng());
            self.wrong = 0;
            return Outcome::NewSum;
        }
        Outcome::Wrong(MAX_WRONG - self.wrong)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers() {
        assert_eq!(Sum::three(7, Op::Times, 14, Op::Plus, 38).answer(), 136);
        assert_eq!(Sum::three(56, Op::Plus, 6, Op::Times, 17).answer(), 158);
        assert_eq!(Sum::three(12, Op::Times, 13, Op::Minus, 45).answer(), 111);
        let mut r = rand::thread_rng();
        for level in [EASY, MEDIUM, HARD] {
            for _ in 0..5000 {
                let s = generate(level, &mut r);
                assert!((0..=999).contains(&s.answer()), "{s:?}");
            }
        }
    }

    #[test]
    fn three_wrong_new_sum() {
        let mut s = Session::new(EASY);
        let right = s.sum.answer();
        assert_eq!(s.submit(Some(right + 1)), Outcome::Wrong(2));
        assert_eq!(s.submit(None), Outcome::Wrong(1));
        assert_eq!(s.submit(Some(-1)), Outcome::NewSum);
        let r = s.sum.answer();
        assert_eq!(s.submit(Some(r)), Outcome::Correct);
    }
}
