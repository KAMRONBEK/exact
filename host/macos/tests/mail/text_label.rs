#[test]
#[ignore = "asks AppKit for the names of labels and selectable text on the worker"]
fn text_labels_on_appkit() {
    exercise_labels(true, "TextLabels", "");
}

#[test]
#[ignore = "asks AppKit for the names of shaped text on the main thread"]
fn text_labels_on_main() {
    exercise_labels(false, "ShapedLabels", r#" text-wrap="balance""#);
}

fn exercise_labels(worker: bool, name: &str, shaped: &str) {
    let source = format!(
        r##"component App:
  state spoken = "4.9 of 5 stars"
  state opened = 0
  action say(value: string):
    spoken = value
  action open:
    opened = opened + 1
  view:
    column width="100%" height="100%":
      input value=spoken input=say aria-label="Spoken" testId="spoken" width=200 height=24
      text "★ 4.9" aria-label=spoken testId="named"{shaped}
      text "★ 4.9" testId="bare"{shaped}
      text "★ 4.9" user-select="text" aria-label=spoken testId="copied"
      text "★ 4.9" user-select="text" testId="copied-bare"
      text "★ 4.9" aria-label=spoken aria-hidden=true testId="hidden"{shaped}
      button aria-label="Open the reviews" press=open testId="open":
        text "★ 4.9" aria-label=spoken testId="inside"
      text `${{opened}} opened` testId="opened"
      list virtualized=true width=220 height=120:
        for i in range(40) key=i:
          row height=20:
            if i < 20:
              text "★ 4.9" aria-label=`Row ${{i}}` testId=`row${{i}}`
            else:
              text "★ 4.9" testId=`row${{i}}`
"##
    );
    super::exercise_list_fixture(worker, name, &source, include_str!("TextLabelWindow.swift"));
}

#[test]
#[ignore = "checks the pixels of a caption in an AppKit window"]
fn caption_shadow_on_appkit() {
    let source = r##"component App:
  state lit = true
  action clear:
    lit = false
  view:
    column background-color="white" width=160 height=410 testId="sheet" box-shadow="0 2px 4px black":
      text "78" font-size=32 width=160 height=80 color="black" background-color="white" text-shadow=(lit ? "70px 28px 6px red" : "none") testId="caption"
      text "78" font-size=32 width=160 height=80 color="black" text-box="trim-end text alphabetic" text-shadow="70px 28px 6px red" testId="trim"
      text "78" font-size=32 width=160 height=80 color="black" user-select="text" text-shadow="70px 28px 6px red" testId="reader"
      text "78" font-size=32 width=54 height=80 color="black" background-color="white" border-radius="8px 0 8px 0" text-shadow="70px 28px 6px red" testId="corners"
      text "78" font-size=32 width=160 height=40 color="black" text-shadow="0 1px 3px black" testId="reuse"
      button "Clear" press=clear testId="clear"
"##;
    super::exercise_list_fixture(
        false,
        "CaptionShadow",
        source,
        include_str!("CaptionShadow.swift"),
    );
}

#[test]
#[ignore = "compares caption pixels in a release AppKit window"]
fn caption_stroke_on_appkit() {
    let source = r##"component App:
  state lit = true
  action clear:
    lit = false
  view:
    column background-color="black" width=200 height=300 padding-left=12 testId="sheet":
      text "AVA" font-size=42 letter-spacing="-5px" width=180 height=80 color="#00ff00" testId="plain"
      text "AVA" font-size=42 letter-spacing="-5px" width=180 height=80 color="#00ff00" -webkit-text-stroke=(lit ? "12px light-dark(red, blue)" : "0") testId="edge"
      text "AVA" font-size=42 letter-spacing="-5px" width=180 height=80 color="#00ff00" -webkit-text-stroke="12px light-dark(red, blue)" text-shadow="90px 0 3px white" testId="both"
      button "Clear" press=clear testId="clear"
"##;
    super::exercise_list_fixture(
        false,
        "CaptionStroke",
        source,
        include_str!("CaptionStroke.swift"),
    );
}
