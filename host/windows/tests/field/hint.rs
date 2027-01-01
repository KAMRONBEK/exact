//! The hint of an editor that stays open.
use super::*;
use crate::field::Hint;
use std::mem::ManuallyDrop;
use windows::Win32::UI::{Accessibility::UIA_HelpTextPropertyId, TextServices::*};
use windows_core::{implement, Interface, Ref, BSTR};

#[implement(ITfCompositionSink)]
struct Sink;
impl ITfCompositionSink_Impl for Sink_Impl {
    fn OnCompositionTerminated(&self, _: u32, _: Ref<ITfComposition>) -> Result<()> {
        Ok(())
    }
}

/// Begin to compose at the selection.
#[implement(ITfEditSession)]
struct Compose(ITfContext);
impl ITfEditSession_Impl for Compose_Impl {
    fn DoEditSession(&self, cookie: u32) -> Result<()> {
        unsafe {
            let mut selected = [TF_SELECTION::default()];
            let mut count = 0;
            self.0
                .GetSelection(cookie, TF_DEFAULT_SELECTION, &mut selected, &mut count)?;
            let [selected] = selected;
            let range = ManuallyDrop::into_inner(selected.range).ok_or(E_UNEXPECTED)?;
            let owner: ITfContextComposition = self.0.cast()?;
            let sink: ITfCompositionSink = Sink.into();
            owner.StartComposition(cookie, &range, &sink)?;
            range.SetText(cookie, 0, &[0x6771])
        }
    }
}

#[test]
#[ignore = "requires a private Windows desktop"]
fn an_open_editor_changes_its_hint_while_a_person_composes() -> Result<()> {
    let _desktop = isolated::enter()?;
    unsafe {
        OleInitialize(None)?;
        let _apartment = Apartment;
        let parent = window::window()?;
        window::show(parent.0)?;
        let host = Rc::new(Host::default());
        let hint = |text: &str| Hint {
            text: text.into(),
            colour: 0x58697aff,
            size: None,
        };
        let field = editor(parent.0, &host, Some(hint("Search by title")))?;
        let store = field.store();
        let binding = Binding::focus(&store)?;
        let session: ITfEditSession = Compose(binding.context().clone()).into();
        let flags = TF_ES_SYNC | TF_ES_READWRITE;
        binding
            .context()
            .RequestEditSession(binding.client(), &session, flags)?
            .ok()?;
        assert!(store.is_composing());
        let kept = || Ok::<_, windows_core::Error>((store.value()?, store.composition()));
        let before = kept()?;
        let help = || -> Result<String> {
            let value = field
                .automation()?
                .GetPropertyValue(UIA_HelpTextPropertyId)?;
            Ok(BSTR::try_from(&value)?.to_string())
        };
        assert_eq!(help()?, "Search by title");
        for text in ["Find", "Search by title"] {
            field.set_hint(Some(&hint(text)))?;
            assert_eq!(help()?, text);
            assert!(store.is_composing());
            assert_eq!(kept()?, before);
        }
        DestroyWindow(field.hwnd)
    }
}
