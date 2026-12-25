use super::*;

#[test]
fn only_a_plan_with_atom_faces_links_its_pills() {
    let config = MacosAppConfig::defaults_for("Atoms");
    let pill = include_str!("../../../../apple/fonts/AtomPill.swift");
    let field = include_str!("../../../../apple/fonts/FieldAtoms.swift");
    for (tag, faces, linked) in [
        ("text \"[Sam](who:1)\"", "", [false, false]),
        ("text \"[Sam](who:1)\"", "atomFaces=[]", [true, false]),
        (
            "textarea aria-label=\"To\" value=\"Hi\"",
            "",
            [false, false],
        ),
        (
            "textarea aria-label=\"To\" value=\"Hi\"",
            "atomFaces=[]",
            [true, true],
        ),
    ] {
        let kinds = faces.replace("atomFaces=[]", "atoms=\"who\"");
        let source = format!(
            "atom who link=\"who:\"\ncomponent App:\n  view:\n    {tag} markup=\"markdown\" {kinds} {faces}\n"
        );
        let plan = contract::compile(&source).unwrap();
        for release in [false, true] {
            let (_, links) = emit_links(&select_for_plan(&plan, &config, release));
            assert_eq!(
                [pill, field].map(|part| links.contains(part)),
                linked,
                "{source}"
            );
            assert_eq!(
                links.contains("applyAtoms(snapshot)"),
                linked[1],
                "{source}"
            );
        }
    }
}
