use contract_types::check;

fn fields(source: &str) -> Result<usize, String> {
    let file = contract_syntax::parse(source).unwrap();
    let checked = check(&file, |_| false).map_err(|error| error.message)?;
    Ok(checked.types.shapes.map["PointerEvent"].len())
}

/// A host sends the fields that the plan's type has, so the type must not grow for other apps.
#[test]
fn a_pointer_event_has_a_character_range_only_where_the_app_reads_it() {
    let app = |value: &str| {
        format!(
            "component App:\n  state last: PointerEvent? = none\n  state start = -1\n  action inspect(e: PointerEvent):\n    last = some(e)\n    start = {value}\n  view:\n    text \"生\" contextmenu=inspect\n"
        )
    };
    assert_eq!(fields(&app("e.offsetX")), Ok(13));
    assert_eq!(fields(&app("e.characterRange?.start ?? -1")), Ok(14));
    assert_eq!(fields(&app("last?.characterRange?.start ?? -1")), Ok(14));

    let own = "type CharacterRange = { first: number }\n";
    assert_eq!(fields(&(own.to_owned() + &app("e.offsetX"))), Ok(13));
    let error = fields(&(own.to_owned() + &app("e.characterRange?.start ?? -1"))).unwrap_err();
    assert!(error.contains("rename the app's type"), "{error}");

    let own_field = "type Mark = { characterRange: number }\n";
    let mark = "Mark(characterRange=3).characterRange";
    assert_eq!(fields(&(own_field.to_owned() + &app(mark))), Ok(13));
}
