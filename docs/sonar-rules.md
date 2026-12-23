# Sonar's Rust rules

How each of Sonar's 85 published Rust rules is checked. All of them are checked by
`scripts/check.sh`, through Clippy or the compiler, and none is marked as not applying. Read a rule in
[Sonar's analyzer repository](https://github.com/SonarSource/sonar-rust/tree/master/sonar-rust-plugin/src/main/resources/org/sonar/l10n/rust/rules/rust).

- A name alone is a Clippy lint that the settings in `Cargo.toml` enable.
- "(turned on)" marks a lint that Clippy leaves off unless `Cargo.toml` names it.
- S3776 also needs review. Sonar counts nested branches more heavily than Clippy does, so Clippy can
  pass a function that Sonar would report.
- Three lints in Sonar's mapping no longer exist under that name. The table shows the current name.
- S106 covers `print!` and `println!`. The command-line programs write their answers with `writeln!`,
  which it does not report.

Rule list and mapping taken from Sonar's `master` branch on 2026-12-22.

| Rule | Title | Checked by |
|------|-------|------------|
| S106 | Standard outputs should not be used directly to log anything | `print_stdout` (turned on) |
| S107 | Functions should not have too many parameters | `too_many_arguments` |
| S126 | "if ... else if" constructs should end with "else" clauses | `else_if_without_else` (turned on) |
| S905 | Non-empty statements should change control flow or have at least one side-effect | `no_effect` |
| S920 | Match expression conditions should not have boolean type | `match_bool` |
| S1116 | Empty statements should be removed | `unnecessary_semicolon` |
| S1488 | Local variables should not be declared and then immediately returned | `let_and_return` |
| S1612 | Closures should be replaced with function pointers | `redundant_closure_for_method_calls` |
| S1656 | Variables should not be self-assigned | `self_assignment` |
| S1751 | Loops with at most one iteration should be refactored | `never_loop` |
| S1764 | Identical expressions should not be used on both sides of a binary operator | `eq_op` |
| S1858 | "to_string()" should never be called on a String value | `implicit_clone` |
| S1862 | Related "if/else if" statements should not have the same condition | `ifs_same_cond` |
| S2148 | Underscores should be used to make large numbers readable | `unreadable_literal` |
| S2185 | Erasing mathematical operations should not be performed | `erasing_op` |
| S2193 | "while" loop counters should not have floating type | `while_float` (turned on) |
| S2198 | Unnecessary mathematical comparisons should not be made | `absurd_extreme_comparisons` |
| S2208 | Wildcard imports should not be used | `wildcard_imports` |
| S2260 | Rust source files should not have syntax errors | compiler |
| S2437 | Unnecessary bit operations should not be performed | `ineffective_bit_mask` |
| S2479 | Invisible Unicode characters should not be used | `invisible_characters` |
| S2589 | Boolean expressions should not be gratuitous | `overly_complex_bool_expr` |
| S3498 | Field init shorthand should be used | `redundant_field_names` |
| S3723 | Array elements should be separated by commas | `possible_missing_comma` |
| S3776 | Cognitive Complexity of functions should not be too high | `cognitive_complexity` at 15, and review |
| S3807 | Null pointers should not be passed to functions expecting non-null arguments | compiler `invalid_null_arguments` |
| S4275 | Getters should access the expected fields | `misnamed_getters` |
| S4325 | Redundant casts should be avoided | `unnecessary_cast` |
| S4962 | "std::ptr::null" should be used to denote the null pointer | `zero_ptr` |
| S5856 | Regular expressions should be syntactically valid | `invalid_regex` |
| S6164 | Mathematical constants should not be hardcoded | `approx_constant` |
| S6466 | Accessing an array element should not trigger a panic | `out_of_bounds_indexing` |
| S6913 | Clamping values with `cmp::min` and `cmp::max` should use correct ranges | `min_max` |
| S7089 | Inline vector literals should be preferred to chains of insertions | `vec_init_then_push` |
| S7200 | Avoid resizing a vector to zero using `vec.resize(0, value)` | `vec_resize_to_zero` |
| S7411 | Shared code in all branches should be extracted | `branches_sharing_code` (turned on) |
| S7412 | Pointer arithmetic should not be performed on zero-sized types | `zst_offset` |
| S7413 | Await should be used for awaitable returns in async blocks and functions | `async_yields_async` |
| S7414 | Avoid transmutes that can never be correct | `wrong_transmute` |
| S7415 | Immutable variables should not be used in while loop conditions | `while_immutable_condition` |
| S7417 | Manual PartialOrd implementation should be avoided when Ord is derived | `derive_ord_xor_partial_ord` |
| S7418 | Lint attributes should not be used on crate imports | `useless_attribute` |
| S7419 | I/O buffers should be processed entirely | `unused_io_amount` |
| S7420 | Collections should not be transmuted to different types | `unsound_collection_transmute` |
| S7421 | Closures of `type Fn(...) -> Ord` should not return the unit type | `unit_return_expecting_ord` |
| S7422 | Unit values should not be hashed | `unit_hash` |
| S7423 | Unit values should not be compared | `unit_cmp` |
| S7424 | Avoid manual PartialEq implementation with a derived Hash | `derived_hash_with_manual_eq` |
| S7425 | `MaybeUninit::uninit().assume_init()` should not be used | `uninit_assumed_init` |
| S7426 | C-like enums should not have unportable variants | `enum_clike_unportable_variant` |
| S7427 | Null pointers should not be transmuted | `transmuting_null` |
| S7428 | Case mismatches in pattern arms of match expressions should be avoided | `match_str_case_mismatch` |
| S7429 | Null function pointers should not be created through `transmute` | `transmute_null_to_fn` |
| S7430 | `splitn` should not be used with a limit of 0 or 1 | `suspicious_splitn` |
| S7431 | `size_of::<T>` should not be used to count elements of type `T` | `size_of_in_element_count` |
| S7432 | Reversed ranges and slices should not be empty | `reversed_empty_ranges` |
| S7433 | Raw pointers should not be casted to slices with differently sized elements | `cast_slice_different_sizes` |
| S7436 | Redundant comparisons should be removed | `redundant_comparisons` |
| S7437 | Variables should be swapped using `std::mem::swap` | `almost_swapped` |
| S7438 | Incompatible bit masks should not be used in comparisons | `bad_bit_mask` |
| S7439 | Comparisons with overlapping ranges that are always false should not be made | `impossible_comparisons` |
| S7440 | Formatting trait implementations should not be recursive | `recursive_format_impl` |
| S7441 | Lines read from the standard input should be trimmed | `read_line_without_trim` |
| S7442 | `unwrap()` should only be used when there is a value to unwrap | `panicking_unwrap` |
| S7443 | Calls to `std::mem::transmute` should not be evaluated eagerly | `eager_transmute` |
| S7444 | `checked_add` and `overflowing_add` should be used to prevent overflows | `panicking_overflow_checks` |
| S7445 | `env!` should be preferred over `option_env!` | `option_env_unwrap` |
| S7446 | Functions expecting raw pointer arguments should be marked as unsafe | `not_unsafe_ptr_arg_deref` |
| S7447 | File open options should be consistent | `nonsensical_open_options` |
| S7448 | Unix file permissions should be set with octal values | `non_octal_unix_permissions` |
| S7449 | The `#[inline]` attribute should not be used on trait methods without implementation | `inline_fn_without_body` |
| S7450 | Synchronization locks should not be dropped immediately after acquisition | `let_underscore_lock` |
| S7451 | Remainder operations with `1` or `-1` should be avoided | `modulo_one` |
| S7453 | Functions should not return mutable references from immutable parameters | `mut_from_ref` |
| S7454 | Numeric literal suffixes should not be mistyped | `mistyped_literal_suffixes` |
| S7455 | The return value of `next` should not be looped over | `iter_next_loop` |
| S7456 | `skip(0)` should not be used on iterators | `iter_skip_zero` |
| S7457 | Calls to `step_by` that always panic should not be made | `iterator_step_by_zero` |
| S7458 | Inherent shadowing definitions of to_string should be avoided | `inherent_to_string_shadow_display` |
| S7459 | `set_len` should not be called on uninitialized vectors | `uninit_vec` |
| S7460 | Serde `visit_str` method should be implemented when `visit_string` is implemented | `serde_api_misuse` |
| S7461 | Conflicting `Borrow` and `Hash` implementations should be avoided | `impl_hash_borrow_with_str_and_bytes` |
| S7462 | `mem::uninitialized` and `mem::zeroed()` should not be used to replace values | `mem_replace_with_uninit` |
| S7463 | `saturating_sub` should be used to avoid subtraction underflow | `inverted_saturating_sub` |
| S7464 | Infinite iterators should be finished off with a terminating operation | `infinite_iter` |
