//! Generated input shared by the solutions of one day that select the same
//! generator.

use crate::{Error, Selected};
use std::{any::TypeId, collections::BTreeMap, marker::PhantomData};

/// The identity of a generator function: the `TypeId` of its function item.
#[doc(hidden)]
pub fn key<F: 'static>(_: &F) -> TypeId {
    TypeId::of::<F>()
}

/// Holds when `F`'s output for `&'static str` input is `'static`. `TypeId`
/// ignores lifetimes, and a function item satisfies `'static` even with a
/// lifetime parameter that only its return type uses, as in
/// `fn make<'y>(raw: &str) -> Vec<&'y str>`. Requiring a `'static` result
/// fixes every such lifetime to `'static`, so `F` and the input lifetime alone
/// determine the stored type.
#[doc(hidden)]
pub trait StaticOutput<S> {}

impl<F, S: 'static> StaticOutput<S> for F where F: FnOnce(&'static str) -> S {}

/// Any value; lets [`Shared`] own values of different types.
trait Erased {}

impl<T: ?Sized> Erased for T {}

/// One day's raw input and the values its generators have produced.
///
/// A value is stored under the `TypeId` of the `'static` function `F` that
/// produced it from `&'a str`. With [`StaticOutput`],
/// `F: FnOnce(&'a str) -> Result<T, Error>` determines `T` for a given `'a`,
/// and `'a` is invariant, so a stored value is always read back as the type
/// it was stored as.
///
/// A generator whose output names a lifetime unrelated to its input is
/// rejected, so a stored reference can't be read back at a longer lifetime:
///
/// ```compile_fail,E0597
/// use aoc_harness::{Error, Shared};
/// use std::cell::Cell;
///
/// fn make<'y>(_: &str) -> Result<Cell<Option<&'y String>>, Error> {
///     Ok(Cell::new(None))
/// }
///
/// let raw = String::new();
/// let local = String::from("short-lived");
/// let mut shared = Shared::new(&raw);
/// shared.borrow(make).unwrap().0.set(Some(&local));
/// let escaped: &'static String = shared.borrow(make::<'static>).unwrap().0.get().unwrap();
/// ```
#[doc(hidden)]
pub struct Shared<'a> {
    raw: &'a str,
    values: Vec<(TypeId, Box<dyn Erased + 'a>)>,
    invariant: PhantomData<fn(&'a ()) -> &'a ()>,
}

impl<'a> Shared<'a> {
    pub fn new(raw: &'a str) -> Self {
        Self {
            raw,
            values: Vec::new(),
            invariant: PhantomData,
        }
    }

    pub fn raw(&self) -> &'a str {
        self.raw
    }

    fn position(&self, key: TypeId) -> Option<usize> {
        self.values.iter().position(|(k, _)| *k == key)
    }

    /// Borrows `generate`'s value, generating and storing it first if
    /// needed. Also returns whether the value was already stored.
    pub fn borrow<F, T, S>(&mut self, generate: F) -> Result<(&T, bool), Error>
    where
        F: FnOnce(&'a str) -> Result<T, Error> + StaticOutput<S> + 'static,
        T: 'a,
    {
        let (index, reused) = match self.position(key(&generate)) {
            Some(index) => (index, true),
            None => {
                let value = generate(self.raw)?;
                self.values.push((TypeId::of::<F>(), Box::new(value)));
                (self.values.len() - 1, false)
            }
        };

        let value: *const dyn Erased = &*self.values[index].1;
        // SAFETY: values under `TypeId::of::<F>()` are only stored above, as
        // the `T` that `F` returns for this same invariant `'a`.
        let value = unsafe { &*value.cast::<T>() };
        Ok((value, reused))
    }

    /// Takes `generate`'s stored value when `reuse` is set, or generates a
    /// new one without storing it. Also returns whether the value was stored.
    pub fn take<F, T, S>(&mut self, generate: F, reuse: bool) -> Result<(T, bool), Error>
    where
        F: FnOnce(&'a str) -> Result<T, Error> + StaticOutput<S> + 'static,
        T: 'a,
    {
        if let Some(index) = self.position(key(&generate)).filter(|_| reuse) {
            let (_, value) = self.values.swap_remove(index);
            let value = Box::into_raw(value).cast::<T>();
            // SAFETY: as in `borrow`, the box was allocated as a `Box<T>`.
            return Ok((*unsafe { Box::from_raw(value) }, true));
        }

        Ok((generate(self.raw)?, false))
    }
}

/// Visits `solutions` in order with one [`Shared`] per run of same-day
/// solutions, passing whether no later solution of that run uses the same
/// generator. Stops when `each` returns `false`. Every shared value is
/// dropped before this returns.
#[doc(hidden)]
pub fn share_input<'s, 'i>(
    solutions: &[Selected<'s>],
    inputs: &'i BTreeMap<u8, String>,
    mut each: impl FnMut(Selected<'s>, &mut Shared<'i>, bool) -> bool,
) {
    let mut shared: Option<(u8, Shared<'i>)> = None;

    for (index, solution) in solutions.iter().enumerate() {
        let current = match &mut shared {
            Some((day, current)) if *day == solution.day => current,
            _ => {
                // Release the previous day's values before the next day starts.
                shared = None;
                let current = Shared::new(&inputs[&solution.day]);
                &mut shared.insert((solution.day, current)).1
            }
        };
        let key = (solution.input)();
        let last = !solutions[index + 1..]
            .iter()
            .take_while(|s| s.day == solution.day)
            .any(|s| (s.input)() == key);

        if !each(*solution, current, last) {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};

    thread_local! {
        static GENERATIONS: Cell<usize> = const { Cell::new(0) };
    }

    fn lines(raw: &str) -> Result<Vec<&str>, Error> {
        GENERATIONS.with(|g| g.set(g.get() + 1));
        Ok(raw.lines().collect())
    }

    fn length(raw: &str) -> Result<Rc<usize>, Error> {
        Ok(Rc::new(raw.len()))
    }

    #[test]
    fn borrowers_share_one_generation_per_generator() {
        let raw = String::from("a\nb");
        let mut shared = Shared::new(&raw);
        GENERATIONS.with(|g| g.set(0));

        let (first, first_reused) = shared.borrow(lines).unwrap();
        let first = first.clone();
        let (second, second_reused) = shared.borrow(lines).unwrap();
        let second = second.clone();
        let (length, length_reused) = shared.borrow(length).unwrap();

        assert_eq!(first, ["a", "b"]);
        assert_eq!(second, first);
        assert_eq!(**length, 3);
        assert!(!first_reused && second_reused && !length_reused);
        assert_eq!(GENERATIONS.with(Cell::get), 1);
    }

    #[test]
    fn take_moves_the_stored_value_only_when_reused() {
        let raw = String::from("a\nb");
        let mut shared = Shared::new(&raw);
        let (stored, _) = shared.borrow(length).unwrap();
        let stored = Rc::clone(stored);

        let (fresh, fresh_reused) = shared.take(length, false).unwrap();
        let (taken, taken_reused) = shared.take(length, true).unwrap();
        let (again, again_reused) = shared.take(length, true).unwrap();

        assert!(!Rc::ptr_eq(&fresh, &stored) && !fresh_reused);
        assert!(Rc::ptr_eq(&taken, &stored) && taken_reused);
        assert!(!Rc::ptr_eq(&again, &stored) && !again_reused);
        assert_eq!(Rc::strong_count(&stored), 2);
    }
}
