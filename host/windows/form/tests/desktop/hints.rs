//! The hint of an open editor while its window narrows and widens.
use super::*;

const LONG: &str = "Add a subject that tells the reader what this letter is about";

pub(super) unsafe fn check() -> Result<()> {
    let folder = tempfile::tempdir().unwrap();
    let plan = folder.path().join("letter.plan");
    let source = include_str!("../../letter.contract").replacen(
        "placeholder=\"Add a subject\"",
        &format!("placeholder=[\"{LONG}\", \"Subject\"]"),
        1,
    );
    std::fs::write(&plan, contract::compile(&source).unwrap().encode()).unwrap();
    let app = App(Command::new(env!("CARGO_BIN_EXE_exact-windows-form"))
        .arg(&plan)
        .spawn()
        .unwrap());
    let (root, subject, _) = draft_fields(&app);
    let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let field = automation.ElementFromHandle(subject)?;
    assert_eq!(field.CurrentHelpText()?.to_string(), LONG);
    shortcut(app.0.id(), root, subject, &[VK_CONTROL, VK_A]);
    handled(root);
    let text: IUIAutomationTextPattern = field.GetCurrentPatternAs(UIA_TextPatternId)?;
    let selected =
        || -> Result<String> { Ok(text.GetSelection()?.GetElement(0)?.GetText(-1)?.to_string()) };
    assert_eq!(selected()?, "Weekend plans");

    let (tx, rx) = std::sync::mpsc::channel();
    let changes: IUIAutomationPropertyChangedEventHandler = Changes(tx).into();
    automation.AddPropertyChangedEventHandlerNativeArray(
        &field,
        TreeScope_Element,
        None,
        &changes,
        &[UIA_HelpTextPropertyId],
    )?;
    let _listening = Listening(|| {
        let _ = automation.RemovePropertyChangedEventHandler(&field, &changes);
    });
    let mut outer = RECT::default();
    GetWindowRect(root, &mut outer)?;
    let less = 200 * GetDpiForWindow(root) as i32 / 96;
    for (less, expected) in [(less, "Subject"), (0, LONG)] {
        SetWindowPos(
            root,
            None,
            0,
            0,
            outer.right - outer.left - less,
            outer.bottom - outer.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )?;
        assert_eq!(rx.recv_timeout(Duration::from_secs(8)).unwrap(), expected);
        assert_eq!(field.CurrentHelpText()?.to_string(), expected);
        assert_eq!(focus(root), Some(subject));
        assert_eq!(selected()?, "Weekend plans");
    }
    Ok(())
}
