//! The catalogue's ordered inventory of omitted forms.

use dageist_catalog::omitted_forms;
use dageist_engine_contract::Rule;

#[test]
fn each_omitted_form_is_of_a_parameter_of_an_entry_the_catalogue_has_and_is_listed_once_in_order() {
    let forms = omitted_forms();
    assert!(!forms.is_empty(), "the list holds the form of is_in");
    for form in forms {
        let entry = dageist_catalog::entry(form.entry())
            .unwrap_or_else(|| panic!("{} is no entry of the catalogue", form.entry()));
        assert!(
            entry
                .parameters()
                .iter()
                .any(|parameter| parameter.name() == form.parameter()),
            "{} has no parameter {}",
            form.entry(),
            form.parameter()
        );
        assert!(
            Rule::from_name(form.rule()).is_some(),
            "{} is no rule the engine holds",
            form.rule()
        );
        assert!(!form.form().is_empty() && !form.deprecation().is_empty());
        assert!(form.issue().contains('#'), "{}", form.issue());
    }
    assert!(
        forms
            .windows(2)
            .all(|pair| (pair[0].entry(), pair[0].parameter())
                < (pair[1].entry(), pair[1].parameter())),
        "the forms are ordered by entry and parameter, and none is listed twice"
    );
}
