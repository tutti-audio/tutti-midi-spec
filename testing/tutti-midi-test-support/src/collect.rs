//! What a machine's call made, collected into a `Vec` for a test to read.

/// What a call that fills a sink returns, joined with what it put there.
pub trait Collected<A> {
    /// What the test reads.
    type Output;

    /// The call's own result and the actions it made.
    fn with(self, made: Vec<A>) -> Self::Output;
}

impl<A> Collected<A> for () {
    type Output = Vec<A>;

    fn with(self, made: Vec<A>) -> Vec<A> {
        made
    }
}

impl<A, T, E> Collected<A> for Result<T, E> {
    type Output = Result<(T, Vec<A>), E>;

    fn with(self, made: Vec<A>) -> Self::Output {
        self.map(|ok| (ok, made))
    }
}

/// Runs `call` with an empty `Vec` as its sink, and returns the `Vec` with it: the actions
/// for a call that returns nothing, and `Ok((value, actions))` for one that returns a `Result`.
pub fn collected<A, R: Collected<A>>(call: impl FnOnce(&mut Vec<A>) -> R) -> R::Output {
    let mut made = Vec::new();
    let result = call(&mut made);
    result.with(made)
}
