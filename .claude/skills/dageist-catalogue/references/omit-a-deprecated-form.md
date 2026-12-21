# Omit A Deprecated Form

Polars deprecates some forms of a parameter. dageist
[omits](omitted-forms.md) such a form from the catalogue. The rule that a form
is omitted only where its replacement is catalogued is in
[`omitted.rs`](../../../../crates/dageist-catalog/src/omitted.rs).

Name a rule in `Rule` in `crates/dageist-engine-contract/src/refusal.rs`. Its
statement, in `rule_statement` in `crates/dageist-catalog/src/allowed/rules.rs`,
must say what to give instead. Make the offers refuse the form with this rule,
as `forbids_argument` in that file does for `is_in`. The offers, the tables'
generator and a run of a document read the rule before they ask Polars.

List the form in `crates/dageist-catalog/src/omitted.rs`. Give the entry, the
parameter, the Polars issue and warning, and the rule with it. If a bug caused
the omission, give it too. Teach `step_holding` in
`crates/dageist-editor/tests/document/omitted.rs` to build a step that contains
the form. The test in that file holds each listed form to the walk.

Then refresh [the tables](refresh-the-tables.md), the
[snapshots that the host writes](../../../../docs/reference/host-snapshots.md#refresh-a-snapshot)
and the public API audit of the engine. Also name the rule in `RULE_NAMES` of
the view, in `ui/packages/host/src/contract.ts`.

A form on which Polars panics, and which it keeps current, needs a rule and a
grid. The list in `omitted.rs` holds the deprecated forms only. The page
[omitted-forms.md](omitted-forms.md) lists these rules.
