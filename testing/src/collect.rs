//! Collects the actions a call produces into a `Vec`, so a test can compare them.

/// Pairs the result of a call with the items it wrote to its output collection.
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

/// Calls `call` with an empty `Vec`. Returns the `Vec`, or `Ok((value, vec))` if the call returns
/// `Ok(value)`.
pub fn collected<A, R: Collected<A>>(call: impl FnOnce(&mut Vec<A>) -> R) -> R::Output {
    let mut made = Vec::new();
    let result = call(&mut made);
    result.with(made)
}
