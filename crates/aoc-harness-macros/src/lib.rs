//! Typed adapters. Registration discovery reads Rust modules, never proc-macro global state.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as Tokens;
use quote::{format_ident, quote};
use std::path::{Path, PathBuf};
use syn::{punctuated::Punctuated, FnArg, Item, ItemFn, Meta, ReturnType, Token, Type};

/// The part of a `#[aoc(dayN, both)]` solver, which answers both parts with
/// one call. Matches the runtime's `BOTH`.
const BOTH: u8 = 0;

#[derive(Clone)]
struct Registration {
    day: u8,
    /// 1 or 2, [`BOTH`] for a solver answering both parts, or `None` for a
    /// generator serving every part.
    part: Option<u8>,
    name: Option<String>,
    /// The generator name a solver selects with `generator = name`, in place of its own name.
    generator: Option<String>,
    default: bool,
    fresh: bool,
    value_output: bool,
    borrow: bool,
}

/// One registration argument: `_` in the part position, or an ordinary meta item.
enum Argument {
    AnyPart(Token![_]),
    Meta(Box<Meta>),
}

impl syn::parse::Parse for Argument {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        if input.peek(Token![_]) {
            return Ok(Self::AnyPart(input.parse()?));
        }

        Ok(Self::Meta(Box::new(input.parse()?)))
    }
}

impl Registration {
    fn parse(tokens: Tokens, generator: bool) -> syn::Result<Self> {
        use syn::parse::Parser;
        let args = Punctuated::<Argument, Token![,]>::parse_terminated.parse2(tokens)?;
        let mut any_part = None;
        let mut reg = Self {
            day: 0,
            part: None,
            name: None,
            generator: None,
            default: false,
            fresh: false,
            value_output: false,
            borrow: false,
        };

        for (index, arg) in args.iter().enumerate() {
            let arg = match arg {
                Argument::AnyPart(token) if index == 1 && generator => {
                    any_part = Some(token);
                    continue;
                }
                Argument::AnyPart(token) => {
                    let message = if generator {
                        "`_` stands for any part and must follow the day"
                    } else {
                        "solutions need part1, part2, or both; `_` is only for #[aoc_generator]"
                    };
                    return Err(syn::Error::new_spanned(token, message));
                }
                Argument::Meta(meta) => &**meta,
            };

            match arg {
                Meta::Path(path) => {
                    let ident = path
                        .get_ident()
                        .ok_or_else(|| syn::Error::new_spanned(path, "expected an identifier"))?;
                    let value = ident.to_string();
                    if index == 0 {
                        reg.day = value
                            .strip_prefix("day")
                            .and_then(|v| v.parse().ok())
                            .filter(|v| (1..=25).contains(v))
                            .ok_or_else(|| {
                                syn::Error::new_spanned(path, "expected day1 through day25")
                            })?;
                    } else if index == 1 && value == "both" {
                        if generator {
                            return Err(syn::Error::new_spanned(
                                path,
                                "`both` is only for #[aoc]; write (dayN) for a generator that serves both parts",
                            ));
                        }
                        reg.part = Some(BOTH);
                    } else if index == 1 && value.starts_with("part") {
                        reg.part = Some(
                            value
                                .strip_prefix("part")
                                .and_then(|v| v.parse().ok())
                                .filter(|v| (1..=2).contains(v))
                                .ok_or_else(|| {
                                    syn::Error::new_spanned(path, "expected part1 or part2")
                                })?,
                        );
                    } else if value == "default" {
                        reg.default = true;
                    } else if (reg.part.is_some() || any_part.is_some()) && reg.name.is_none() {
                        reg.name = Some(value);
                    } else {
                        return Err(syn::Error::new_spanned(
                            path,
                            "unexpected registration argument",
                        ));
                    }
                }
                Meta::NameValue(value) if value.path.is_ident("bench_input") && !generator => {
                    if value.value != syn::parse_quote!("fresh") {
                        return Err(syn::Error::new_spanned(
                            value,
                            "bench_input must be \"fresh\"",
                        ));
                    }
                    reg.fresh = true;
                }
                Meta::NameValue(value) if value.path.is_ident("generator") => {
                    if generator {
                        return Err(syn::Error::new_spanned(
                            value,
                            "generator = ... is only for #[aoc]; it selects a generator by name",
                        ));
                    }
                    let syn::Expr::Path(path) = &value.value else {
                        return Err(syn::Error::new_spanned(
                            &value.value,
                            "generator must name a generator registration, such as generator = alpha",
                        ));
                    };
                    let ident = path.path.get_ident().ok_or_else(|| {
                        syn::Error::new_spanned(
                            path,
                            "generator must name a generator registration, such as generator = alpha",
                        )
                    })?;
                    reg.generator = Some(ident.to_string());
                }
                Meta::NameValue(value) if value.path.is_ident("output") => {
                    if value.value != syn::parse_quote!("value") {
                        return Err(syn::Error::new_spanned(value, "output must be \"value\""));
                    }
                    reg.value_output = true;
                }
                Meta::NameValue(value) if value.path.is_ident("input") && !generator => {
                    if value.value != syn::parse_quote!("borrow") {
                        return Err(syn::Error::new_spanned(value, "input must be \"borrow\""));
                    }
                    reg.borrow = true;
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        arg,
                        "invalid registration argument",
                    ))
                }
            }
        }

        if reg.day == 0 || (!generator && reg.part.is_none()) || (generator && reg.default) {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "expected day, part1, part2, or both (for solvers), optional name, optional default",
            ));
        }
        if reg.combined() && reg.value_output {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "output = \"value\" does not apply to `both`; return a (part1, part2) tuple",
            ));
        }
        if let (Some(token), None) = (any_part, &reg.name) {
            return Err(syn::Error::new_spanned(
                token,
                "`_` must be followed by a name, such as (day1, _, sorted); write (day1) for a whole-day generator",
            ));
        }

        Ok(reg)
    }

    fn combined(&self) -> bool {
        self.part == Some(BOTH)
    }

    /// Whether two solver registrations answer a common part.
    fn overlaps(&self, other: &Self) -> bool {
        self.part == other.part || self.combined() || other.combined()
    }

    fn alias(&self, function: &syn::Ident) -> syn::Ident {
        format_ident!(
            "__aoc_input_{}_{}_{}_{}_{}",
            self.day,
            self.part.unwrap_or(0),
            if self.name.is_some() { "named" } else { "base" },
            self.name.as_deref().unwrap_or("unnamed"),
            function
        )
    }

    fn label(&self) -> String {
        let name = self.name.as_deref().unwrap_or("default");
        match self.part {
            Some(BOTH) => format!("day{}/both/{name}", self.day),
            Some(part) => format!("day{}/part{part}/{name}", self.day),
            None => format!("day{}/{name}", self.day),
        }
    }

    fn adapter(&self, generator: bool, function: &syn::Ident) -> syn::Ident {
        let kind = if generator { "generator" } else { "solution" };
        format_ident!(
            "__aoc_{}_{}_{}_{}_{}_{}",
            kind,
            self.day,
            self.part.unwrap_or(0),
            if self.name.is_some() { "named" } else { "base" },
            self.name.as_deref().unwrap_or("unnamed"),
            function
        )
    }
}

/// The event year of the module expanding a registration. Attribute macros
/// cannot see the `aoc_lib!` mapping, so the crate root's `__aoc_year_of`
/// resolves it during const evaluation.
fn year_of_module() -> Tokens {
    quote!({ crate::__aoc_year_of(::core::module_path!()) })
}

/// The `aoc` argument that marks harness glue; see [`hidden_from_rust_analyzer`].
const HIDDEN: &str = "__aoc_hidden";

/// An attribute that hides a generated item from rust-analyzer, which sets
/// `cfg(rust_analyzer)`.
///
/// Registration glue refers to items `aoc_lib!` generates from its scan of
/// the module tree. rust-analyzer re-expands `aoc_lib!` only when its own
/// tokens change, so after a registration or day module changes, its cached
/// expansion no longer matches the attributes' glue, and it reports errors on
/// attributes that rustc accepts. Without the glue, rust-analyzer still
/// analyzes each registered function, and `cargo check` reports harness errors.
///
/// `#[cfg(not(rust_analyzer))]` would hide the glue too, but rust-analyzer
/// fades cfg-disabled code at the registration it came from. Under
/// `cfg_attr`, `aoc` expands the item with [`hidden`] instead. It goes through
/// the runtime's `aoc` re-export, which every runtime version provides.
fn hidden_from_rust_analyzer() -> Tokens {
    let marker = format_ident!("{HIDDEN}");
    quote!(#[cfg_attr(rust_analyzer, crate::__aoc_runtime::aoc(#marker))])
}

/// Expands an item marked by [`hidden_from_rust_analyzer`] under
/// rust-analyzer. A function keeps its signature with a placeholder body, so
/// crate-root functions such as `__aoc_events` still resolve; other items
/// disappear.
fn hidden(item: TokenStream) -> TokenStream {
    match syn::parse::<ItemFn>(item) {
        Ok(mut function) => {
            function.block = syn::parse_quote!({ ::core::unreachable!() });
            quote!(#function).into()
        }
        Err(_) => TokenStream::new(),
    }
}

/// The path that calls a registered function from its adapter. Unlike a bare
/// name, a path never resolves to a local variable of the generated code, so
/// functions may share those names, such as `input` or `start`.
fn registered(function: &syn::Ident) -> Tokens {
    quote!(self::#function)
}

fn argument(function: &ItemFn) -> syn::Result<&Type> {
    if function.sig.asyncness.is_some()
        || function.sig.unsafety.is_some()
        || function.sig.inputs.len() != 1
        || function.sig.generics.type_params().next().is_some()
        || function.sig.generics.const_params().next().is_some()
    {
        return Err(syn::Error::new_spanned(&function.sig, "registered functions must be safe, synchronous functions with one argument and no type/const parameters"));
    }

    match function.sig.inputs.first().unwrap() {
        FnArg::Typed(arg) => Ok(&arg.ty),
        arg => Err(syn::Error::new_spanned(arg, "expected a function argument")),
    }
}

#[derive(Clone, Copy)]
enum OutputKind {
    Value,
    Result,
    Option,
}

fn output(function: &ItemFn, reg: &Registration) -> syn::Result<(Type, OutputKind)> {
    let ReturnType::Type(_, ty) = &function.sig.output else {
        return Err(syn::Error::new_spanned(
            &function.sig,
            "registered functions must return a value",
        ));
    };
    if let Type::Path(path) = &**ty {
        if let Some(segment) = path.path.segments.last() {
            if !reg.value_output && (segment.ident == "Result" || segment.ident == "Option") {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    if let Some(syn::GenericArgument::Type(value)) = args.args.first() {
                        return Ok((
                            value.clone(),
                            if segment.ident == "Result" {
                                OutputKind::Result
                            } else {
                                OutputKind::Option
                            },
                        ));
                    }
                }
            }
        }
    }
    Ok(((**ty).clone(), OutputKind::Value))
}

/// Converts a fallible call into a `Result` carrying the runtime error, or
/// returns `None` when the call produces a plain value.
fn converted(call: &Tokens, kind: OutputKind, reg: &Registration, phase: &str) -> Option<Tokens> {
    let day = reg.day;
    let part = match reg.part {
        Some(p) => quote!(Some(#p)),
        None => quote!(None),
    };
    let name = reg.name.as_deref().unwrap_or("default");

    match kind {
        OutputKind::Value => None,
        OutputKind::Result => Some(
            quote!(#call.map_err(|error| crate::__aoc_runtime::Error::phase(#day, #part, #name, #phase, error))),
        ),
        OutputKind::Option => Some(
            quote!(#call.ok_or_else(|| crate::__aoc_runtime::Error::no_value(#day, #part, #name, #phase))),
        ),
    }
}

/// Evaluates a call to its value. A fallible call's converted `Result` is
/// followed by `handle`, such as `?` or an unwrap.
///
/// Callers never wrap the value back in `Ok`: user-span `Ok(call?)` triggers
/// `clippy::needless_question_mark` in consumer crates.
fn checked(
    call: Tokens,
    kind: OutputKind,
    reg: &Registration,
    phase: &str,
    handle: Tokens,
) -> Tokens {
    match converted(&call, kind, reg, phase) {
        Some(result) => quote!(#result #handle),
        None => call,
    }
}

/// Whether a reference argument ties its own named lifetime to the value it
/// borrows: the lifetime also appears inside the type, a lifetime has bounds
/// or a where clause, or a type macro could hide either.
fn ties_lifetimes(arg: &Type, generics: &syn::Generics) -> bool {
    struct Uses<'a>(&'a syn::Ident, bool);
    impl<'ast> syn::visit::Visit<'ast> for Uses<'_> {
        fn visit_lifetime(&mut self, lifetime: &'ast syn::Lifetime) {
            self.1 |= lifetime.ident == *self.0;
        }

        fn visit_type_macro(&mut self, _: &'ast syn::TypeMacro) {
            self.1 = true;
        }
    }

    let Type::Reference(reference) = arg else {
        return false;
    };
    let Some(outer) = &reference.lifetime else {
        return false;
    };
    if !generics
        .lifetimes()
        .any(|p| p.lifetime.ident == outer.ident)
    {
        return false;
    }

    let mut uses = Uses(&outer.ident, false);
    syn::visit::Visit::visit_type(&mut uses, &reference.elem);

    uses.1 || generics.where_clause.is_some() || generics.lifetimes().any(|p| !p.bounds.is_empty())
}

// `batched` means the input is a reference to its owner, as supplied by
// Criterion or borrowed from shared input.
fn invocation(
    arg: &Type,
    reg: &Registration,
    batched: bool,
    generics: &syn::Generics,
) -> syn::Result<Tokens> {
    match arg {
        Type::Reference(r) => {
            let mutable = r.mutability.is_some();
            let owner = match (mutable, batched) {
                (true, true) => quote!(&mut *input),
                (false, true) => quote!(&*input),
                (true, false) => quote!(&mut input),
                (false, false) => quote!(&input),
            };
            let mut target = (*r.elem).clone();
            // Solver lifetime names belong to the original function. Let Rust
            // infer those lifetimes in each generated adapter's local scope.
            struct InferLifetimes<'a>(&'a syn::Generics);
            impl syn::visit_mut::VisitMut for InferLifetimes<'_> {
                fn visit_lifetime_mut(&mut self, lifetime: &mut syn::Lifetime) {
                    if self
                        .0
                        .lifetimes()
                        .any(|p| p.lifetime.ident == lifetime.ident)
                    {
                        *lifetime = syn::Lifetime::new("'_", lifetime.apostrophe);
                    }
                }
            }
            syn::visit_mut::VisitMut::visit_type_mut(&mut InferLifetimes(generics), &mut target);
            Ok(if reg.borrow {
                if mutable {
                    quote!(::std::borrow::BorrowMut::<#target>::borrow_mut(#owner))
                } else {
                    quote!(::std::borrow::Borrow::<#target>::borrow(#owner))
                }
            } else {
                owner
            })
        }
        _ if reg.borrow => Err(syn::Error::new_spanned(
            arg,
            "input = \"borrow\" requires a reference argument and a generator",
        )),
        _ => Ok(quote!(input)),
    }
}

/// Parses the function under `#[aoc]` or `#[aoc_generator]`.
///
/// An item that is not valid Rust at all is returned unchanged: rustc has already reported
/// its syntax error, and repeating it from the macro only adds noise.
fn annotated_function(item: TokenStream) -> Result<ItemFn, TokenStream> {
    let tokens = Tokens::from(item);

    match syn::parse2::<ItemFn>(tokens.clone()) {
        Ok(function) => Ok(function),
        Err(_) if syn::parse2::<Item>(tokens.clone()).is_err() => Err(tokens.into()),
        Err(error) => Err(error.into_compile_error().into()),
    }
}

/// Registers a function that parses the puzzle input for solvers.
///
/// ```rust,ignore
/// use aoc_harness::aoc_generator;
///
/// #[aoc_generator(day1)]
/// fn parse(input: &str) -> Result<Vec<u64>, std::num::ParseIntError> {
///     input.lines().map(str::parse).collect()
/// }
/// ```
///
/// # Arguments
///
/// | Form | Applies to |
/// | --- | --- |
/// | `(day1)` | every implementation of day 1 |
/// | `(day1, part2)` | every part 2 implementation |
/// | `(day1, part2, sorted)` | the `sorted` implementation of part 2 |
/// | `(day1, _, sorted)` | the `sorted` implementation of either part |
///
/// Add `output = "value"` to treat a returned `Result` or `Option` as the
/// parsed value instead of unwrapping it.
///
/// # Selection
///
/// Each [`macro@aoc`] solver uses the most specific matching generator. For
/// `#[aoc(day1, part2, sorted)]` the order is `(day1, part2, sorted)`, then
/// `(day1, _, sorted)`, then `(day1, part2)`, then `(day1)`. A named generator
/// only applies to implementations with that name, or to solvers that select
/// it with `generator = sorted`. Stack several `#[aoc_generator]` attributes on
/// one function to register it under several identities.
///
/// # Signature
///
/// The function takes `&str` or `&[u8]`, the input with trailing newlines
/// removed, and returns the parsed value, which may borrow from the input. It
/// may return `Result<T, E>` with `E: std::error::Error`, or `Option<T>`; an
/// `Err` or `None` stops the run with an error naming the day, part, and
/// variant. The function stays an ordinary Rust function.
///
/// Registrations are found by scanning the crate's module tree from
/// [`aoc_lib!`] or [`aoc_main!`]; write the attribute directly on the function,
/// not through `cfg_attr`, another macro, `include!`, or a renamed import.
#[proc_macro_attribute]
pub fn aoc_generator(args: TokenStream, item: TokenStream) -> TokenStream {
    let function = match annotated_function(item) {
        Ok(function) => function,
        Err(output) => return output,
    };
    let result = (|| {
        let reg = Registration::parse(args.into(), true)?;
        let conditions: Vec<_> = function
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
            .collect();
        let arg = argument(&function)?;
        let (out, fallible) = output(&function, &reg)?;
        let name = &function.sig.ident;
        let adapter = reg.adapter(true, name);
        let parse = format_ident!("parse");
        let mut signature = function.sig.clone();
        signature.ident = parse.clone();

        let Type::Reference(reference) = arg else {
            return Err(syn::Error::new_spanned(
                arg,
                "generator input must be &str or &[u8]",
            ));
        };
        let valid_input = match &*reference.elem {
            Type::Path(p) => p.path.is_ident("str"),
            Type::Slice(s) => matches!(&*s.elem, Type::Path(p) if p.path.is_ident("u8")),
            _ => false,
        };
        if reference.mutability.is_some() || !valid_input {
            return Err(syn::Error::new_spanned(
                arg,
                "generator input must be &str or &[u8]",
            ));
        }

        let lifetime = &reference.lifetime;
        signature.inputs = syn::parse_quote!(raw: &#lifetime str);
        signature.output =
            syn::parse_quote!(-> ::std::result::Result<#out, crate::__aoc_runtime::Error>);
        let input = if matches!(&*reference.elem, Type::Slice(_)) {
            quote!(raw.as_bytes())
        } else {
            quote!(raw)
        };
        let target = registered(name);
        let call = quote!(#target(#input));
        let body = converted(&call, fallible, &reg, "generator")
            .unwrap_or_else(|| quote!(::std::result::Result::Ok(#call)));
        let label = format!("generator/{}", reg.label());
        let year = year_of_module();
        let hide = hidden_from_rust_analyzer();

        Ok(quote! {
            #function

            #[doc(hidden)]
            #hide
            #(#conditions)*
            #[allow(private_interfaces)]
            impl crate::#adapter<#year> {
                pub(crate) #signature { #body }

                #[doc(hidden)]
                pub(crate) fn check(raw: &str) -> ::std::result::Result<(), crate::__aoc_runtime::Error> {
                    ::std::hint::black_box(Self::parse(raw)?);
                    ::std::result::Result::Ok(())
                }

                #[doc(hidden)]
                pub(crate) fn bench(c: &mut crate::__aoc_runtime::criterion::Criterion, raw: &str) {
                    c.bench_function(#label, |b| b.iter_batched(|| (), |_| {
                        ::std::hint::black_box(Self::parse(::std::hint::black_box(raw)).unwrap_or_else(|e| panic!("{e}")))
                    }, crate::__aoc_runtime::criterion::BatchSize::PerIteration));
                }
            }
        })
    })();
    result.unwrap_or_else(syn::Error::into_compile_error).into()
}

/// Registers a solver for one day and part, or for both parts at once.
///
/// ```rust,ignore
/// use aoc_harness::aoc;
///
/// #[aoc(day1, part1)]
/// fn part1(numbers: &[u64]) -> u64 {
///     numbers.iter().sum()
/// }
///
/// #[aoc(day1, part2, sorted, default)]
/// fn part2_sorted(numbers: &mut Vec<u64>) -> u64 {
///     numbers.sort_unstable();
///     numbers.last().copied().unwrap_or(0)
/// }
///
/// // Part 2 continues from part 1's work: solve both in one call.
/// #[aoc(day2, both)]
/// fn solve(numbers: &[u64]) -> (u64, usize) {
///     let total = numbers.iter().sum();
///     (total, numbers.iter().filter(|&&n| n * 2 > total).count())
/// }
/// ```
///
/// # Arguments
///
/// The day and part come first, then the optional name and options in any order.
///
/// | Argument | Meaning |
/// | --- | --- |
/// | `day1` … `day25` | The puzzle day. Required, first. |
/// | `part1`, `part2`, `both` | The puzzle part, or `both` for a solver that answers both. Required, second. |
/// | `name` | Names an alternative implementation, such as `sorted`. |
/// | `default` | Makes this implementation the one normal runs use. |
/// | `generator = name` | Uses the generator registered as `name` instead of this solver's own name. |
/// | `input = "borrow"` | Passes the generated value through `Borrow`/`BorrowMut` to the argument type. |
/// | `bench_input = "fresh"` | Regenerates the input for every benchmark iteration of a `&T` solver, and never shares it in runs. |
/// | `output = "value"` | Treats a returned `Result` or `Option` as the answer instead of unwrapping it. |
///
/// Normal runs use the `default` implementation, otherwise the unnamed one,
/// otherwise the only one registered for the day and part.
///
/// # Both parts
///
/// A `both` solver counts as an implementation of part 1 and of part 2. Its
/// name, including the unnamed default, is taken in both parts, so it cannot
/// share a name with a separate solver of either part. Default selection
/// considers it for each part; when it is the default for both, runs call it
/// once and report two answers. It uses only generators that serve every
/// part: `(day, _, name)`, then `(day)`.
///
/// # Input
///
/// The solver takes one argument from the selected [`macro@aoc_generator`]:
/// `&T`, `&mut T`, or an owned `T`. Ordinary deref coercions apply, so a
/// `Vec<T>` can be taken as `&[T]`. Without a generator, a solver taking `&str`
/// or `&[u8]` receives the input with trailing newlines removed.
///
/// The generator is the most specific match: `(day, part, name)`, then
/// `(day, _, name)`, then `(day, part)`, then `(day)`. With
/// `generator = alpha`, only `(day, part, alpha)` and `(day, _, alpha)` are
/// considered and a missing generator is a compile error. Naming another
/// generator while one is registered under the solver's own name is also a
/// compile error.
///
/// Runs generate input once per day and generator registration. `&T` solvers
/// borrow the shared value; a `T` or `&mut T` solver takes it when no later
/// solver of the day uses that generator, and otherwise gets fresh input.
///
/// # Output
///
/// The answer must implement `Display + 'static`. A return type whose last
/// path segment is `Result` (with `E: std::error::Error`) or `Option` is
/// unwrapped; an `Err` or `None` stops the run with an error naming the day,
/// part, and variant. A `both` solver returns `(part1, part2)` after that
/// unwrapping; each answer implements `Display + 'static`, and
/// `output = "value"` does not apply.
///
/// The function must be safe, synchronous, and free of type or const
/// parameters. It stays an ordinary Rust function you can call from tests.
/// Write the attribute directly on the function; registrations are found by
/// scanning the crate's module tree from [`aoc_lib!`] or [`aoc_main!`].
#[proc_macro_attribute]
pub fn aoc(args: TokenStream, item: TokenStream) -> TokenStream {
    if args.to_string() == HIDDEN {
        return hidden(item);
    }

    let function = match annotated_function(item) {
        Ok(function) => function,
        Err(output) => return output,
    };
    let result = (|| {
        let reg = Registration::parse(args.into(), false)?;
        let conditions: Vec<_> = function
            .attrs
            .iter()
            .filter(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
            .collect();
        let arg = argument(&function)?;
        let (_, fallible) = output(&function, &reg)?;
        let name = &function.sig.ident;
        let adapter = reg.adapter(false, name);
        let alias = reg.alias(name);
        let year = year_of_module();
        let hide = hidden_from_rust_analyzer();
        let selected = quote!(<crate::#alias<#year> as crate::__aoc_runtime::Select>);
        let argument = invocation(arg, &reg, false, &function.sig.generics)?;
        let target = registered(name);
        let call = quote!(#target(::std::hint::black_box(#argument)));
        let panic = quote!(.unwrap_or_else(|e| panic!("{e}")));

        // Immutable solvers borrow the day's shared input. Others take it when
        // no later solver needs it, and `bench_input = "fresh"` solvers,
        // which may mutate through a shared reference, never reuse it. A shared
        // value's lifetimes outlive the call, so a solver tying them to a
        // shorter borrow, as in `&'a Grid<'a>`, parses its own input.
        let generate = quote!(<#selected::Generator>::parse);
        let local = ties_lifetimes(arg, &function.sig.generics);
        let borrows =
            !local && matches!(arg, Type::Reference(r) if r.mutability.is_none()) && !reg.fresh;
        let fetch = if local {
            quote!(#generate(__aoc_cache.raw()).map(|input| (input, false)))
        } else if borrows {
            quote!(crate::__aoc_runtime::Shared::borrow(__aoc_cache, #generate))
        } else if reg.fresh {
            quote!(crate::__aoc_runtime::Shared::take(__aoc_cache, #generate, false))
        } else {
            quote!(crate::__aoc_runtime::Shared::take(__aoc_cache, #generate, __aoc_last))
        };
        let shared_argument = invocation(arg, &reg, borrows, &function.sig.generics)?;
        let shared_call = quote!(#target(::std::hint::black_box(#shared_argument)));
        let solve = checked(shared_call.clone(), fallible, &reg, "solver", quote!(?));
        let timed_solve = checked(
            shared_call,
            fallible,
            &reg,
            "solver",
            quote!(.map_err(|e| e.timings(generator, start.elapsed()))?),
        );
        let label = reg.label();
        let solver_label = format!("solver/{label}");
        let end_label = format!("end-to-end/{label}");
        // A `both` solver's tuple splits into its two answers, with any type
        // error reported at the return type. Resolving at the call site keeps
        // lints on user code from firing on the generated path.
        let answers = if reg.combined() {
            let span = match &function.sig.output {
                ReturnType::Type(_, ty) => syn::spanned::Spanned::span(ty),
                ReturnType::Default => proc_macro2::Span::call_site(),
            };
            let span = span.resolved_at(proc_macro2::Span::call_site());
            quote::quote_spanned!(span=> crate::__aoc_runtime::Both::answers(answer))
        } else {
            quote!(::std::vec![
                ::std::boxed::Box::new(answer) as ::std::boxed::Box<dyn ::std::fmt::Display>
            ])
        };
        let prepare = quote!(<#selected::Generator>::parse(::std::hint::black_box(raw)));
        let prepare_bench = quote!(#prepare #panic);
        let solve_bench = checked(call, fallible, &reg, "solver", panic.clone());

        let solver_loop = match arg {
            Type::Reference(r) if r.mutability.is_some() || reg.fresh => {
                let invoke = invocation(arg, &reg, true, &function.sig.generics)?;
                let solve = checked(
                    quote!(#target(::std::hint::black_box(#invoke))),
                    fallible,
                    &reg,
                    "solver",
                    panic,
                );
                quote! {
                    b.iter_batched_ref(|| #prepare_bench, |input| {
                        ::std::hint::black_box(#solve)
                    }, crate::__aoc_runtime::criterion::BatchSize::PerIteration);
                }
            }
            Type::Reference(_) => quote! {
                let input = #prepare_bench;
                b.iter_batched(|| (), |_| ::std::hint::black_box(#solve_bench), crate::__aoc_runtime::criterion::BatchSize::PerIteration);
            },
            _ => quote! {
                b.iter_batched(|| #prepare_bench, |input| ::std::hint::black_box(#solve_bench), crate::__aoc_runtime::criterion::BatchSize::PerIteration);
            },
        };

        Ok(quote! {
            #function

            #[doc(hidden)]
            #hide
            #(#conditions)*
            impl crate::#adapter<#year> {
                #[allow(unused_mut)]
                pub(crate) fn run(__aoc_cache: &mut crate::__aoc_runtime::Shared<'_>, __aoc_last: bool) -> ::std::result::Result<crate::__aoc_runtime::Invocation, crate::__aoc_runtime::Error> {
                    let start = ::std::time::Instant::now();
                    let (mut input, __aoc_reused) = #fetch.map_err(|e| e.timings(start.elapsed(), ::std::time::Duration::ZERO))?;
                    let __aoc_shared = #selected::HAS && __aoc_reused;
                    let generator = if #selected::HAS && !__aoc_shared { start.elapsed() } else { ::std::time::Duration::ZERO };

                    let start = ::std::time::Instant::now();
                    let answer = #timed_solve;
                    let solver = start.elapsed();

                    ::std::result::Result::Ok(crate::__aoc_runtime::Invocation { answers: #answers, generator, solver, shared: __aoc_shared })
                }

                #[doc(hidden)]
                #[allow(unused_mut)]
                pub(crate) fn execute(__aoc_cache: &mut crate::__aoc_runtime::Shared<'_>, __aoc_last: bool) -> ::std::result::Result<(), crate::__aoc_runtime::Error> {
                    let (mut input, _) = #fetch?;
                    ::std::hint::black_box(#solve);
                    ::std::result::Result::Ok(())
                }

                #[doc(hidden)]
                pub(crate) fn input() -> ::std::any::TypeId {
                    crate::__aoc_runtime::key(&#generate)
                }

                #[doc(hidden)]
                pub(crate) fn bench(c: &mut crate::__aoc_runtime::criterion::Criterion, raw: &str) {
                    c.bench_function(#solver_label, |b| { #solver_loop });
                    c.bench_function(#end_label, |b| b.iter(|| {
                        #[allow(unused_mut)]
                        let mut input = #prepare_bench;
                        ::std::hint::black_box(#solve_bench);
                    }));
                }
            }
        })
    })();
    result.unwrap_or_else(syn::Error::into_compile_error).into()
}

struct Found {
    reg: Registration,
    function: ItemFn,
    cfg: Vec<Tokens>,
    generator: bool,
    /// Module segments below the crate root, as `module_path!()` reports them.
    module: Vec<String>,
    file: PathBuf,
}

#[derive(Default)]
struct Scan {
    found: Vec<Found>,
    sources: Vec<PathBuf>,
    modules: Vec<Vec<String>>,
}

fn cfgs(attrs: &[syn::Attribute]) -> Vec<Tokens> {
    attrs
        .iter()
        .filter_map(|a| {
            if a.path().is_ident("cfg") {
                if let Meta::List(list) = &a.meta {
                    return Some(list.tokens.clone());
                }
            }
            None
        })
        .collect()
}

fn segment(ident: &syn::Ident) -> String {
    syn::ext::IdentExt::unraw(ident).to_string()
}

/// Parses a module file for scanning, skipping items that do not parse.
///
/// Rustc reports syntax errors itself at their exact location. Failing the whole registry
/// instead would also break every registration in the crate, burying the real error.
fn parse_source(text: &str) -> Option<syn::File> {
    if let Ok(file) = syn::parse_file(text) {
        return Some(file);
    }

    let tokens: Tokens = text.strip_prefix('\u{feff}').unwrap_or(text).parse().ok()?;
    let parser = |input: syn::parse::ParseStream<'_>| {
        use syn::parse::discouraged::Speculative;

        let attrs = input.call(syn::Attribute::parse_inner).unwrap_or_default();
        let mut items = Vec::new();
        while !input.is_empty() {
            let fork = input.fork();
            match fork.parse::<Item>() {
                Ok(item) => {
                    input.advance_to(&fork);
                    items.push(item);
                }
                Err(_) => {
                    input.parse::<proc_macro2::TokenTree>()?;
                }
            }
        }

        Ok(syn::File {
            shebang: None,
            attrs,
            items,
        })
    };
    syn::parse::Parser::parse2(parser, tokens).ok()
}

fn scan(
    path: &Path,
    file: &Path,
    module: &[String],
    items: Vec<Item>,
    inherited: &[Tokens],
    out: &mut Scan,
) -> syn::Result<()> {
    for item in items {
        match item {
            Item::Fn(function) => {
                for attr in &function.attrs {
                    let kind = attr
                        .path()
                        .segments
                        .last()
                        .map(|s| s.ident.to_string())
                        .unwrap_or_default();
                    if kind == "aoc" || kind == "aoc_generator" {
                        let Meta::List(list) = &attr.meta else {
                            continue;
                        };
                        let generator = kind == "aoc_generator";
                        // The attribute reports its own argument errors at the right span.
                        let Ok(reg) = Registration::parse(list.tokens.clone(), generator) else {
                            continue;
                        };
                        let mut cfg = inherited.to_vec();
                        cfg.extend(cfgs(&function.attrs));
                        out.found.push(Found {
                            reg,
                            function: function.clone(),
                            cfg,
                            generator,
                            module: module.to_vec(),
                            file: file.to_owned(),
                        });
                    }
                }
            }
            Item::Mod(m) => {
                let mut cfg = inherited.to_vec();
                cfg.extend(cfgs(&m.attrs));
                let name = segment(&m.ident);
                let mut child = module.to_vec();
                child.push(name.clone());
                out.modules.push(child.clone());

                if let Some((_, items)) = m.content {
                    scan(&path.join(&name), file, &child, items, &cfg, out)?;
                } else {
                    let override_path = m
                        .attrs
                        .iter()
                        .find(|a| a.path().is_ident("path"))
                        .and_then(|a| {
                            if let Meta::NameValue(v) = &a.meta {
                                if let syn::Expr::Lit(l) = &v.value {
                                    if let syn::Lit::Str(s) = &l.lit {
                                        return Some(s.value());
                                    }
                                }
                            }
                            None
                        });
                    let source = override_path.map(|p| path.join(p)).unwrap_or_else(|| {
                        let flat = path.join(format!("{name}.rs"));
                        if flat.exists() {
                            flat
                        } else {
                            path.join(&name).join("mod.rs")
                        }
                    });
                    // Absent cfg-disabled modules are legal Rust.
                    if !source.exists() && !cfg.is_empty() {
                        continue;
                    }
                    let text = std::fs::read_to_string(&source).map_err(|e| {
                        syn::Error::new_spanned(
                            &m.ident,
                            format!("cannot read {}: {e}", source.display()),
                        )
                    })?;
                    out.sources.push(source.clone());
                    let Some(parsed) = parse_source(&text) else {
                        continue;
                    };
                    cfg.extend(cfgs(&parsed.attrs));
                    let directory = if source.file_name().unwrap() == "mod.rs" {
                        source.parent().unwrap().to_owned()
                    } else {
                        source.with_extension("")
                    };
                    scan(&directory, &source, &child, parsed.items, &cfg, out)?;
                }
            }
            _ => {}
        }
    }
    Ok(())
}

struct Entry {
    year: Option<syn::Expr>,
    years: Option<YearModules>,
    default_year: Option<(syn::Ident, syn::Expr)>,
    lib: Option<syn::Path>,
    source: Option<String>,
}

struct YearModules {
    key: syn::Ident,
    pairs: Vec<(syn::Expr, syn::Visibility, syn::Path)>,
}

impl YearModules {
    fn declares_modules(&self) -> bool {
        self.key == "year_modules"
    }
}

impl syn::parse::Parse for Entry {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let mut entry = Self {
            year: None,
            years: None,
            default_year: None,
            lib: None,
            source: None,
        };
        while !input.is_empty() {
            let key: syn::Ident = input.parse()?;
            input.parse::<Token![=]>()?;
            match key.to_string().as_str() {
                "year" if entry.year.is_none() => entry.year = Some(input.parse()?),
                "years" | "year_modules" if entry.years.is_none() => {
                    let declares_modules = key == "year_modules";
                    let content;
                    syn::braced!(content in input);
                    let mut pairs = Vec::new();
                    while !content.is_empty() {
                        let year: syn::Expr = content.parse()?;
                        content.parse::<Token![=>]>()?;
                        let (visibility, module) = if declares_modules {
                            let visibility = content.parse()?;
                            let name: syn::Ident = content.parse()?;
                            (visibility, name.into())
                        } else {
                            (syn::Visibility::Inherited, content.call(syn::Path::parse_mod_style)?)
                        };
                        pairs.push((year, visibility, module));
                        if !content.is_empty() {
                            content.parse::<Token![,]>()?;
                        }
                    }
                    entry.years = Some(YearModules { key, pairs });
                }
                "default_year" if entry.default_year.is_none() => {
                    entry.default_year = Some((key, input.parse()?))
                }
                "lib" if entry.lib.is_none() => entry.lib = Some(input.parse()?),
                "source" if entry.source.is_none() => {
                    entry.source = Some(input.parse::<syn::LitStr>()?.value())
                }
                _ => {
                    return Err(syn::Error::new_spanned(
                        key,
                        "expected year, years, year_modules, default_year, lib, or source; years and year_modules are mutually exclusive",
                    ))
                }
            }
            if !input.is_empty() {
                input.parse::<Token![,]>()?;
            }
        }
        Ok(entry)
    }
}

/// One registered event year and the module tree its registrations live in.
struct Event {
    /// The year as an expression.
    value: Tokens,
    /// The year as a const generic argument naming a registration's adapter
    /// types; it matches what [`year_of_module`] yields in its module.
    argument: Tokens,
    /// The literal year from `years = { ... }`; unknown for `year = EXPR`.
    label: Option<u16>,
    /// Module segments below the crate root; empty for the crate root.
    module: Vec<String>,
    path: Option<syn::Path>,
    declaration: Option<syn::ItemMod>,
}

struct Mapping {
    events: Vec<Event>,
    default: Option<usize>,
    /// The `year = EXPR` expression, evaluated as a constant.
    constant: Option<syn::Expr>,
}

fn literal_year(expr: &syn::Expr, role: &str) -> syn::Result<u16> {
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Int(int),
        ..
    }) = expr
    else {
        return Err(syn::Error::new_spanned(
            expr,
            format!("{role} must be an integer literal such as 2025"),
        ));
    };

    match int.base10_parse::<u16>() {
        Ok(year) if year >= 2015 => Ok(year),
        _ => Err(syn::Error::new_spanned(
            int,
            format!("{role} must be an Advent of Code event year, 2015 or later"),
        )),
    }
}

fn module_segments(path: &syn::Path) -> syn::Result<Vec<String>> {
    let mut segments: Vec<_> = path.segments.iter().map(|s| segment(&s.ident)).collect();
    if segments.first().is_some_and(|s| s == "crate") {
        segments.remove(0);
    }

    if path.leading_colon.is_some()
        || segments.is_empty()
        || segments
            .iter()
            .any(|s| s == "crate" || s == "self" || s == "super")
    {
        return Err(syn::Error::new_spanned(
            path,
            "map each year to a module below the crate root, such as `2025 => y2025`",
        ));
    }
    Ok(segments)
}

fn mapping(entry: &Entry, executable: bool) -> syn::Result<Mapping> {
    if executable {
        let multi = entry.years.as_ref().map(|years| &years.key);
        if let Some(key) = multi.or(entry.default_year.as_ref().map(|(key, _)| key)) {
            return Err(syn::Error::new_spanned(
                key,
                "standalone aoc_main! supports one event year; declare years in aoc_lib! and run the library with aoc_main! { lib = crate_path }",
            ));
        }
    }

    match (&entry.year, &entry.years) {
        (Some(_), Some(years)) => Err(syn::Error::new_spanned(
            &years.key,
            if years.declares_modules() {
                "use either year = ... or year_modules = { ... }, not both"
            } else {
                "use either year = ... or years = { ... }, not both"
            },
        )),
        (Some(year), None) => {
            if let Some((key, _)) = &entry.default_year {
                return Err(syn::Error::new_spanned(
                    key,
                    "default_year requires years = { ... } or year_modules = { ... }",
                ));
            }

            Ok(Mapping {
                events: vec![Event {
                    value: quote!(crate::__AOC_YEAR),
                    argument: quote!({ crate::__AOC_YEAR }),
                    label: None,
                    module: Vec::new(),
                    path: None,
                    declaration: None,
                }],
                default: Some(0),
                constant: Some(year.clone()),
            })
        }
        (None, Some(years)) => {
            let key = &years.key;
            if years.pairs.is_empty() {
                return Err(syn::Error::new_spanned(
                    key,
                    format!("{key} must map at least one event year to a module"),
                ));
            }

            let mut events: Vec<Event> = Vec::new();
            for (year, visibility, path) in &years.pairs {
                let label = literal_year(year, &format!("each {key} key"))?;
                if events.iter().any(|e| e.label == Some(label)) {
                    return Err(syn::Error::new_spanned(
                        year,
                        format!("year {label} is mapped more than once"),
                    ));
                }

                let module = module_segments(path)?;
                for other in &events {
                    let (a, b) = (module.join("::"), other.module.join("::"));
                    if other.module == module {
                        return Err(syn::Error::new_spanned(
                            path,
                            format!("module `{a}` is mapped more than once"),
                        ));
                    }
                    if module.starts_with(&other.module) || other.module.starts_with(&module) {
                        return Err(syn::Error::new_spanned(
                            path,
                            format!("mapped modules must not nest: `{a}` and `{b}`"),
                        ));
                    }
                }

                let literal = proc_macro2::Literal::u16_unsuffixed(label);
                let declaration = years.declares_modules().then(|| {
                    let name = &path.segments[0].ident;
                    syn::parse_quote!(#visibility mod #name;)
                });
                events.push(Event {
                    value: quote!(#literal),
                    argument: quote!(#literal),
                    label: Some(label),
                    module,
                    path: Some(path.clone()),
                    declaration,
                });
            }

            let default = match &entry.default_year {
                Some((_, year)) => {
                    let label = literal_year(year, "default_year")?;
                    let index = events.iter().position(|e| e.label == Some(label));
                    Some(index.ok_or_else(|| {
                        syn::Error::new_spanned(
                            year,
                            format!("default_year {label} is not registered in {key}"),
                        )
                    })?)
                }
                None => (events.len() == 1).then_some(0),
            };
            Ok(Mapping {
                events,
                default,
                constant: None,
            })
        }
        (None, None) => Err(syn::Error::new(
            proc_macro2::Span::call_site(),
            if executable {
                "expected year = 2025 or lib = crate_path"
            } else {
                "expected year = 2025, years = { 2025 => y2025, ... }, or year_modules = { 2025 => y2025, ... }"
            },
        )),
    }
}

fn binary_source(
    dir: &Path,
    manifest: &toml::Value,
    explicit: Option<&str>,
) -> syn::Result<PathBuf> {
    let fail = |message: &str| syn::Error::new(proc_macro2::Span::call_site(), message);
    if let Some(source) = explicit {
        let path = Path::new(source);
        if path.is_absolute()
            || path
                .components()
                .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(fail(
                "source must be a relative path within the manifest directory",
            ));
        }
        let root = dir
            .join(path)
            .canonicalize()
            .map_err(|_| fail("cannot resolve source path"))?;
        if !root.starts_with(
            dir.canonicalize()
                .map_err(|_| fail("cannot resolve manifest directory"))?,
        ) {
            return Err(fail("source must stay within the manifest directory"));
        }
        return Ok(root);
    }

    let name = std::env::var("CARGO_BIN_NAME").map_err(|_| fail("binary target identity is unavailable; supply aoc_main! { year = ..., source = \"relative/path.rs\" }"))?;
    let mut candidates = Vec::new();
    if let Some(bins) = manifest.get("bin").and_then(|v| v.as_array()) {
        for bin in bins {
            if bin.get("name").and_then(|v| v.as_str()) == Some(&name) {
                if let Some(path) = bin.get("path").and_then(|v| v.as_str()) {
                    candidates.push(dir.join(path));
                }
            }
        }
    }
    if candidates.is_empty() {
        if manifest
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|v| v.as_str())
            == Some(&name)
        {
            candidates.push(dir.join("src/main.rs"));
        }
        candidates.push(dir.join(format!("src/bin/{name}.rs")));
        candidates.push(dir.join(format!("src/bin/{name}/main.rs")));
        candidates.retain(|p| p.is_file());
    }
    candidates.sort();
    candidates.dedup();
    if candidates.len() != 1 {
        return Err(fail(
            "binary source is ambiguous or unavailable; supply source = \"relative/path.rs\"",
        ));
    }
    Ok(candidates.remove(0))
}

/// Collects the crate's [`macro@aoc`] and [`macro@aoc_generator`]
/// registrations into a library the `cargo aoc-harness` CLI can run.
///
/// Write it once, at the crate root of the library (usually `src/lib.rs`):
///
/// ```rust,ignore
/// mod day01;
///
/// aoc_harness::aoc_lib! { year = 2025 }
/// ```
///
/// `year` must be a constant `u16` expression, such as `2025` or a `const`
/// item. To register several events in one crate, map each year to a module
/// below the crate root:
///
/// ```rust,ignore
/// mod y2019;
/// mod y2025;
///
/// aoc_harness::aoc_lib! { years = { 2019 => y2019, 2025 => y2025 }, default_year = 2025 }
/// ```
///
/// Registrations take their year from the mapped module they are in, so years
/// can reuse days, parts, and names. `cargo aoc-harness --year` selects one;
/// without it, commands use the only year or `default_year`. With `years`,
/// every registration must be inside a mapped module.
///
/// Use `year_modules` to let the macro declare the top-level year modules:
///
/// ```rust,ignore
/// aoc_harness::aoc_lib! {
///     year_modules = { 2019 => y2019, 2025 => pub y2025 },
///     default_year = 2025,
/// }
/// ```
///
/// Each module needs a `name.rs` or `name/mod.rs` beside the library root.
/// The CLI compiles only the selected year's module for single-year commands.
/// Plain Cargo builds, `--all-year-modules`, `--year all`, and `list` without
/// `--year` compile every year. Keep shared code outside the year modules.
///
/// The macro scans the module tree from the crate root, following `mod`
/// declarations and `#[path]`, and honors `#[cfg]` on modules and functions.
/// Duplicate registrations and conflicting defaults are compile errors.
#[proc_macro]
pub fn aoc_lib(input: TokenStream) -> TokenStream {
    expand_entry(input, false)
}

/// Defines `fn main` for running solutions with `cargo run` or the
/// `cargo aoc-harness` CLI.
///
/// Run a library that declares [`aoc_lib!`], from `src/main.rs`:
///
/// ```rust,ignore
/// aoc_harness::aoc_main! { lib = my_solutions }
/// ```
///
/// Or make a standalone binary that registers its own solutions, written at
/// the binary's crate root:
///
/// ```rust,ignore
/// mod day01;
///
/// aoc_harness::aoc_main! { year = 2025 }
/// ```
///
/// A standalone binary supports one event year; map several years with
/// `aoc_lib!` and run that library with `lib = ...`. If the binary's source
/// file can't be found from `Cargo.toml`, name it with
/// `source = "relative/path.rs"`.
#[proc_macro]
pub fn aoc_main(input: TokenStream) -> TokenStream {
    expand_entry(input, true)
}

fn expand_entry(input: TokenStream, executable: bool) -> TokenStream {
    let result = (|| -> syn::Result<Tokens> {
        let entry: Entry = syn::parse(input)?;
        if let Some(lib) = entry.lib {
            if !executable
                || entry.year.is_some()
                || entry.years.is_some()
                || entry.default_year.is_some()
                || entry.source.is_some()
            {
                return Err(syn::Error::new_spanned(
                    lib,
                    "use aoc_main! { lib = crate_path } without year, years, year_modules, or source",
                ));
            }
            return Ok(quote! { fn main() { ::std::process::exit(#lib::__aoc_harness_main()); } });
        }
        if !executable && entry.source.is_some() {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "source is only supported by standalone aoc_main!",
            ));
        }
        let mapping = mapping(&entry, executable)?;

        let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
        let manifest: toml::Value = std::fs::read_to_string(dir.join("Cargo.toml"))
            .map_err(|e| {
                syn::Error::new(
                    proc_macro2::Span::call_site(),
                    format!("cannot read manifest: {e}"),
                )
            })?
            .parse()
            .map_err(|e| {
                syn::Error::new(
                    proc_macro2::Span::call_site(),
                    format!("invalid manifest: {e}"),
                )
            })?;
        let root = if executable {
            binary_source(&dir, &manifest, entry.source.as_deref())?
        } else {
            dir.join(
                manifest
                    .get("lib")
                    .and_then(|l| l.get("path"))
                    .and_then(|p| p.as_str())
                    .unwrap_or("src/lib.rs"),
            )
        };
        let workspace = dir
            .ancestors()
            .filter_map(|path| {
                std::fs::read_to_string(path.join("Cargo.toml"))
                    .ok()?
                    .parse::<toml::Value>()
                    .ok()
            })
            .find_map(|value| value.get("workspace").cloned());
        let runtime_name = manifest
            .get("dependencies")
            .and_then(|d| d.as_table())
            .and_then(|deps| {
                deps.iter()
                    .find(|(name, value)| {
                        let inherited =
                            value.get("workspace").and_then(|v| v.as_bool()) == Some(true);
                        let value = if inherited {
                            workspace
                                .as_ref()
                                .and_then(|w| w.get("dependencies"))
                                .and_then(|d| d.get(*name))
                                .unwrap_or(value)
                        } else {
                            value
                        };
                        *name == "aoc-harness"
                            || value.get("package").and_then(|p| p.as_str()) == Some("aoc-harness")
                    })
                    .map(|(n, _)| n.replace('-', "_"))
            })
            .unwrap_or_else(|| "aoc_harness".into());
        let runtime = format_ident!("{}", runtime_name);
        let text = std::fs::read_to_string(&root).map_err(|e| {
            syn::Error::new(
                proc_macro2::Span::call_site(),
                format!("cannot read registry source: {e}"),
            )
        })?;
        let mut parsed = syn::parse_file(&text)?;
        let declarations = parsed.items.iter().filter(|item| matches!(item, Item::Macro(m) if m.mac.path.segments.last().is_some_and(|s| s.ident == "aoc_lib" || s.ident == "aoc_main"))).count();
        if declarations != 1 {
            return Err(syn::Error::new(
                proc_macro2::Span::call_site(),
                "declare exactly one aoc_lib! or standalone aoc_main! at the crate root",
            ));
        }

        let declares_modules = entry
            .years
            .as_ref()
            .is_some_and(YearModules::declares_modules);
        let mapping_key = if declares_modules {
            "year_modules"
        } else {
            "years"
        };
        let build_year_env = "AOC_HARNESS_BUILD_YEAR";
        let build_year = declares_modules
            .then(|| std::env::var(build_year_env).ok())
            .flatten();
        let build_year = build_year
            .as_deref()
            .and_then(|value| value.split_once(':'))
            .filter(|(_, package)| Path::new(package) == dir)
            .and_then(|(year, _)| year.parse::<u16>().ok());
        let mut declarations = Vec::new();
        for event in &mapping.events {
            let Some(declaration) = &event.declaration else {
                continue;
            };
            if parsed
                .items
                .iter()
                .any(|item| matches!(item, Item::Mod(module) if module.ident == declaration.ident))
            {
                return Err(syn::Error::new_spanned(
                    &declaration.ident,
                    "year_modules declares this module; remove its separate mod declaration",
                ));
            }
            if build_year.is_none() || build_year == event.label {
                parsed.items.push(Item::Mod(declaration.clone()));
                declarations.push(declaration);
            }
        }

        let mut scanned = Scan {
            sources: vec![root.clone()],
            ..Scan::default()
        };
        scan(
            root.parent().unwrap(),
            &root,
            &[],
            parsed.items,
            &cfgs(&parsed.attrs),
            &mut scanned,
        )?;

        for event in &mapping.events {
            if event.declaration.is_some() {
                continue;
            }
            if let Some(path) = &event.path {
                if !scanned.modules.contains(&event.module) {
                    return Err(syn::Error::new_spanned(
                        path,
                        format!(
                            "year {} maps to module `{}`, which the crate does not declare",
                            event.label.unwrap_or_default(),
                            event.module.join("::")
                        ),
                    ));
                }
            }
        }

        let found = &scanned.found;
        let mut years = Vec::with_capacity(found.len());
        for entry in found {
            let event = mapping
                .events
                .iter()
                .position(|e| entry.module.starts_with(&e.module));
            let Some(event) = event else {
                let kind = if entry.generator {
                    "#[aoc_generator]"
                } else {
                    "#[aoc]"
                };
                let location = match entry.module.first() {
                    None => format!("is at the crate root, outside every module mapped by aoc_lib! {mapping_key}; move it into a year module"),
                    Some(top) => format!(
                        "is in module `{}`, outside every module mapped by aoc_lib! {mapping_key}; move it into a year module or add `YEAR => {top}` to {mapping_key}",
                        entry.module.join("::")
                    ),
                };
                return Err(syn::Error::new(
                    proc_macro2::Span::call_site(),
                    format!(
                        "{kind} registration `{}` ({}) in {} {location}",
                        entry.function.sig.ident,
                        entry.reg.label(),
                        entry.file.display()
                    ),
                ));
            };
            years.push(event);
        }
        // Diagnostics name the year of `years = { ... }` mappings.
        let label = |index: usize| match mapping.events[years[index]].label {
            Some(year) => format!("{year} {}", found[index].reg.label()),
            None => found[index].reg.label(),
        };

        let hide = hidden_from_rust_analyzer();
        let mut diagnostics = Vec::new();
        for (index, a) in found.iter().enumerate() {
            for (other, b) in found.iter().enumerate().skip(index + 1) {
                let parts = if a.generator {
                    a.reg.part == b.reg.part
                } else {
                    a.reg.overlaps(&b.reg)
                };
                if years[index] == years[other]
                    && a.generator == b.generator
                    && a.reg.day == b.reg.day
                    && parts
                    && a.reg.name == b.reg.name
                {
                    let conditions = a.cfg.iter().chain(&b.cfg);
                    let kind = if a.generator { "generator" } else { "solution" };
                    let message = if a.reg.part == b.reg.part {
                        format!("duplicate {kind} identity: {}", label(index))
                    } else {
                        format!(
                            "duplicate solution identity: {} and {} share a part and a name; `both` uses its name in part 1 and part 2, so give one a different name or remove it",
                            label(index),
                            label(other)
                        )
                    };
                    diagnostics.push(quote! {
                        #[cfg(all(#(#conditions),*))]
                        #hide
                        const _: () = { compile_error!(#message); };
                    });
                }
            }
        }

        let mut markers = std::collections::BTreeMap::new();
        let mut selections = Vec::new();
        let mut solutions = vec![Vec::new(); mapping.events.len()];
        let mut generators = vec![Vec::new(); mapping.events.len()];
        for (index, entry) in found.iter().enumerate() {
            let event = years[index];
            let year = &mapping.events[event].argument;
            let reg = &entry.reg;
            let day = reg.day;
            let part = reg.part.unwrap_or(0);
            let name = reg.name.as_deref().unwrap_or("default");
            let named = reg.name.is_some();
            let explicit = reg.default;
            let cfg = &entry.cfg;
            let function = &entry.function.sig.ident;
            let adapter = reg.adapter(entry.generator, function);
            markers.insert(adapter.to_string(), adapter.clone());
            if entry.generator {
                generators[event].push(quote! {
                    #[cfg(all(#(#cfg),*))]
                    crate::__aoc_runtime::Generator {
                        day: #day, part: #part, name: #name,
                        bench: crate::#adapter::<#year>::bench, check: crate::#adapter::<#year>::check,
                    }
                });
                continue;
            }

            let alias = reg.alias(function);
            markers.insert(alias.to_string(), alias.clone());
            solutions[event].push(quote! {
                #[cfg(all(#(#cfg),*))]
                crate::__aoc_runtime::Solution {
                    day: #day, part: #part, name: #name, named: #named, explicit_default: #explicit,
                    run: crate::#adapter::<#year>::run, execute: crate::#adapter::<#year>::execute,
                    bench: crate::#adapter::<#year>::bench,
                    input: crate::#adapter::<#year>::input,
                }
            });

            // Each solution selects the most specific active generator of its own year.
            // A name match outranks a part match: (day, part, name), then
            // (day, _, name), then (day, part), then (day). `generator = name`
            // replaces the solution's own name and allows only named matches.
            let applies = |g: &Found, year: usize| {
                g.generator
                    && year == event
                    && g.reg.day == day
                    && (g.reg.part.is_none() || g.reg.part == reg.part)
            };
            let wanted = reg.generator.as_ref().or(reg.name.as_ref());
            let mut candidates: Vec<_> = found
                .iter()
                .zip(&years)
                .filter(|(g, year)| {
                    applies(g, **year)
                        && (g.reg.name.as_ref() == wanted
                            || (g.reg.name.is_none() && reg.generator.is_none()))
                })
                .map(|(g, _)| g)
                .collect();

            // A generator registered under the solution's own name would be
            // silently bypassed by `generator = other`.
            if let (Some(wanted), Some(own)) = (&reg.generator, &reg.name) {
                if wanted != own {
                    for (shadowed, _) in found
                        .iter()
                        .zip(&years)
                        .filter(|(g, year)| applies(g, **year) && g.reg.name.as_ref() == Some(own))
                    {
                        let conditions = cfg.iter().chain(&shadowed.cfg);
                        let message = format!(
                            "solution {} names generator = {wanted}, but a generator is registered for {own}; rename one or remove `generator = {wanted}`",
                            label(index)
                        );
                        diagnostics.push(quote! {
                            #[cfg(all(#(#conditions),*))]
                            #hide
                            const _: () = { compile_error!(#message); };
                        });
                    }
                }
            }
            candidates
                .sort_by_key(|g| std::cmp::Reverse((g.reg.name.is_some(), g.reg.part.is_some())));
            let mut higher = Vec::new();
            for candidate in candidates {
                let conditions = &candidate.cfg;
                let condition = quote!(all(#(#conditions),*));
                let generator = candidate.reg.adapter(true, &candidate.function.sig.ident);
                let generator_year = &mapping.events[event].argument;
                selections.push(quote! {
                    #[cfg(all(#(#cfg,)* #condition, not(any(#(#higher),*))))]
                    #hide
                    impl crate::__aoc_runtime::Select for crate::#alias<#year> {
                        type Generator = crate::#generator<#generator_year>;
                        const HAS: bool = true;
                    }
                });
                higher.push(condition);
            }

            let arg = argument(&entry.function)?;
            let raw = match arg {
                Type::Reference(r) if r.mutability.is_none() => match &*r.elem {
                    Type::Path(p) if p.path.is_ident("str") => Some(format_ident!("RawStr")),
                    Type::Slice(s) if matches!(&*s.elem, Type::Path(p) if p.path.is_ident("u8")) => {
                        Some(format_ident!("RawBytes"))
                    }
                    _ => None,
                },
                _ => None,
            };
            let fallback = if let Some(wanted) = &reg.generator {
                let error = format!("no generator named {wanted} for {}", label(index));
                quote!(
                    const _: () = {
                        compile_error!(#error);
                    };
                )
            } else if reg.borrow {
                let error = format!(
                    "input = \"borrow\" requires a registered generator for {}",
                    label(index)
                );
                quote!(
                    const _: () = {
                        compile_error!(#error);
                    };
                )
            } else if let Some(raw) = raw {
                quote! {
                    impl crate::__aoc_runtime::Select for crate::#alias<#year> {
                        type Generator = crate::__aoc_runtime::#raw;
                        const HAS: bool = false;
                    }
                }
            } else {
                let error = format!("no generator registered for {}", label(index));
                quote!(
                    const _: () = {
                        compile_error!(#error);
                    };
                )
            };
            selections.push(quote! {
                #[cfg(all(#(#cfg,)* not(any(#(#higher),*))))]
                #hide
                #fallback
            });
        }
        let sources = scanned
            .sources
            .iter()
            .map(|p| p.to_string_lossy().into_owned());
        let markers = markers.values().map(|marker| {
            quote! {
                #[doc(hidden)]
                #hide
                #[allow(non_camel_case_types, dead_code)]
                pub(crate) struct #marker<const YEAR: u16>;
            }
        });
        let validations = solutions.iter().zip(&generators).map(
            |(s, g)| quote!(#hide const _: () = crate::__aoc_runtime::validate(&[#(#s),*], &[#(#g),*]);),
        );
        // Keep the year metadata for explicit input!(year, day) calls and
        // year-scoped reports. Only compiled modules contribute registrations.
        let registries = mapping
            .events
            .iter()
            .zip(solutions.iter().zip(&generators))
            .map(|(event, (s, g))| {
                let year = &event.value;
                quote! {
                    crate::__aoc_runtime::Registry {
                        year: #year, manifest_dir: ::core::env!("CARGO_MANIFEST_DIR"),
                        solutions: &[#(#s),*], generators: &[#(#g),*],
                    }
                }
            });
        let year_of = mapping.events.iter().map(|event| {
            let year = &event.value;
            let module = if event.module.is_empty() {
                quote!(::core::module_path!())
            } else {
                let suffix = format!("::{}", event.module.join("::"));
                quote!(::core::concat!(::core::module_path!(), #suffix))
            };
            quote! {
                if crate::__aoc_runtime::within_module(path, #module) {
                    return ::core::option::Option::Some(#year);
                }
            }
        });
        let default = match mapping.default {
            Some(index) => {
                let year = &mapping.events[index].value;
                quote!(::core::option::Option::Some(#year))
            }
            None => quote!(::core::option::Option::None),
        };
        let single = mapping.events.len() == 1;
        // With one registered year, `input!(day)` reads it from any module.
        let only = if single {
            let year = &mapping.events[0].value;
            quote!(::core::option::Option::Some(#year))
        } else {
            quote!(::core::option::Option::None)
        };
        // A non-constant `year = EXPR` fails here, at the user's expression.
        let constant = mapping.constant.as_ref().map(|year| {
            quote! {
                #[doc(hidden)]
                const __AOC_YEAR: u16 = #year;
            }
        });

        let main = executable.then(|| {
            quote! {
                fn main() { ::std::process::exit(__aoc_harness_main()); }
            }
        });
        // Cargo tracks option_env! in rustc's dep-info, even though the macro
        // itself must read the selection before scanning any module files.
        let track_build_year = declares_modules.then(|| {
            quote!(
                const _: ::core::option::Option<&str> = ::core::option_env!(#build_year_env);
            )
        });
        let unmapped_registration = format!("an #[aoc] or #[aoc_generator] registration is outside every module mapped by aoc_lib! {mapping_key}");
        let unmapped_input = format!("input!(day) is outside every module mapped by aoc_lib! {mapping_key}; call it inside a year module or use input!(year, day)");

        Ok(quote! {
            #main
            #(#declarations)*
            #track_build_year
            #[doc(hidden)]
            pub use ::#runtime as __aoc_runtime;
            #constant

            // Read by `input!(day)` in aoc-harness 0.5.0; later runtimes use `__aoc_input_year`.
            #[doc(hidden)]
            #[allow(dead_code)]
            const __AOC_SINGLE_YEAR: bool = #single;

            /// Maps a `module_path!()` to the event year of its mapped module.
            #[doc(hidden)]
            #[allow(dead_code)]
            pub(crate) const fn __aoc_mapped_year(path: &str) -> ::core::option::Option<u16> {
                #(#year_of)*
                ::core::option::Option::None
            }

            /// Maps a registration's `module_path!()` to the event year of its
            /// mapped module.
            #[doc(hidden)]
            #[allow(dead_code)]
            pub(crate) const fn __aoc_year_of(path: &str) -> u16 {
                match __aoc_mapped_year(path) {
                    ::core::option::Option::Some(year) => year,
                    ::core::option::Option::None => ::core::panic!(#unmapped_registration),
                }
            }

            /// The year `input!(day)` reads: the only registered year, or the
            /// year of the module containing the call.
            #[doc(hidden)]
            #[allow(dead_code)]
            pub(crate) const fn __aoc_input_year(path: &str) -> u16 {
                if let ::core::option::Option::Some(year) = #only {
                    return year;
                }

                match __aoc_mapped_year(path) {
                    ::core::option::Option::Some(year) => year,
                    ::core::option::Option::None => ::core::panic!(#unmapped_input),
                }
            }

            #(#diagnostics)*
            #(#markers)*
            #(#selections)*
            const _: () = { #(let _ = include_str!(#sources);)* };
            #(#validations)*

            #[doc(hidden)]
            #hide
            pub fn __aoc_events() -> crate::__aoc_runtime::Events {
                const REGISTRIES: &[crate::__aoc_runtime::Registry] = &[#(#registries),*];
                crate::__aoc_runtime::Events { default_year: #default, registries: REGISTRIES }
            }

            /// The only registered year's registry, or the default year's.
            #[doc(hidden)]
            pub fn __aoc_registry() -> &'static crate::__aoc_runtime::Registry {
                crate::__aoc_events()
                    .registry(::core::option::Option::None)
                    .unwrap_or_else(|error| ::core::panic!("{error}"))
            }

            #[doc(hidden)]
            pub fn __aoc_harness_main() -> i32 {
                crate::__aoc_runtime::entry(__aoc_events())
            }
        })
    })();
    result.unwrap_or_else(syn::Error::into_compile_error).into()
}
