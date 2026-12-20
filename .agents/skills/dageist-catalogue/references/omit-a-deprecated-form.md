# Omit A Deprecated Form

A form of a parameter that Polars deprecates is [omitted](../../../../docs/explanation.md#the-omitted-forms), not catalogued, and
only where the form that replaces it is catalogued. Name a rule in `Rule` in
`crates/dageist-engine-contract/src/refusal.rs` whose words, in `rule_statement` in
`crates/dageist-catalog/src/allowed/rules.rs`, say what to give instead, and make the offers refuse the
form with it, as `forbids_argument` in that file does for `is_in`: the offers, the tables' generator and a run of a document
read it before they ask Polars. List the form in `crates/dageist-catalog/src/omitted.rs`, with the entry and the
parameter, the Polars issue and warning, the bug that prompted the omission where there is one, and the rule, and
teach `step_holding` in `crates/dageist-editor/tests/document/omitted.rs` to build a step that holds it: the test
there holds each listed form to the walk. Then refresh [the tables](refresh-the-tables.md), the
[snapshots the host writes](../../../../docs/how-to.md#refresh-the-offers-snapshots) and the public API audit of the engine, and name the rule
in the view's `RULE_NAMES` in `ui/packages/host/src/contract.ts`.
