//! List and array method inventory held by the measured catalogue.

fn identifiers() -> Vec<String> {
    let mut identifiers = Vec::new();
    for namespace in ["list", "arr"] {
        for method in [
            "len", "sum", "mean", "median", "min", "max", "first", "last", "n_unique", "arg_max",
            "arg_min", "std", "var", "any", "all", "sort", "unique",
        ] {
            identifiers.push(format!("Expr.{namespace}.{method}"));
        }
    }
    identifiers.extend(
        [
            "Expr.list.reverse",
            "Expr.arr.reverse",
            "Expr.list.explode",
            "Expr.arr.explode",
            "Expr.list.drop_nulls",
            "Expr.arr.to_list",
        ]
        .map(str::to_owned),
    );
    identifiers.sort();
    identifiers.dedup();
    identifiers
}

#[test]
fn the_catalogue_holds_the_forty_methods() {
    let ids = identifiers();
    assert_eq!(ids.len(), 40, "{ids:?}");
    let missing: Vec<&String> = ids
        .iter()
        .filter(|id| dageist_catalog::entry(id).is_none())
        .collect();
    assert!(
        missing.is_empty(),
        "{} are not entries: {missing:?}",
        missing.len()
    );
}
