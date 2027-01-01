# Android canvas accessibility

Run from the repository root with Kotlin 2, JDK 17 or newer and the Android 36 SDK.
Set `KOTLIN_HOME` to the compiler distribution and put the SDK build tools and
platform tools on `PATH`. Set `POPPINS` to the Poppins Regular font used by
the line height probe in `android/hybrid/tests/line_height`. Its line gap
checks that wrapped hints use the spacing of their own font size.

The JVM check exercises fractional offsets near the end of a page. The device
check uses the hybrid host's no-image selection with the production link role.
Its activity renders a small shop in a separate process. The test reads Android's
tree, activates a button and a link through their labels' virtual parents, and
checks that a disabled link refuses a second click. It also scrolls the panel
on both axes. Use an image with French system strings. Only the canvas uses
French, so the test can check the role `lien` without changing the device
language.

The probe also checks a revealed item painted outside its row and status icon
choices during height changes, translation, clipping and predictive Back.
It checks both bars before attachment, both choices during Back and the
navigation buttons at each edge. An attached dialog can update the buttons
and its window attributes while its canvas controls the status icons. It turns a mouse
wheel over a nested list, a snapping rail, a native view and a multiline editor.
It checks offset reports during row reveals and verifies that an aligned row
cancels a pending snap. Back must block wheel input on the canvas of a page,
sheet or centered modal even without a preview. The page check covers both
direct Back and a swipe through commit.

The text shadow checks compare the shifted digits with their original ink, check blur and clearing,
and sample a wrapped line and two Markdown colours with and without a selection. On API 31 and
later they also sample a Tier 2 glyph, its underline and its strikethrough.

The box shadow checks cover opacity, a translucent parent, spread at fitted corners, the order of layers,
inset layers inside a border and a scrolled box whose shadow stays visible. The border checks sample dashes,
round and square dots, a corner of two inks and dashes along rounded corners. A held control is photographed at rest, while pressed
and after its release. A hardware frame checks the edge behind tinted
glass, its rounded clip and the foreground colour. Another checks that an
italic letter keeps the ink past its box, unless the label hides its overflow
or its line is wider than the box. Thumbnails of a PNG, a JPEG and a WebP
file keep a line one pixel wide. A blurred picture has the brightness of a Gaussian
at an edge and one deviation to each side, at every fit. Two more panels check the solid fill with 80% opacity on the panel or its parent.
Run with blur enabled and disabled on API 37.2 or later to check both
paints. Older systems check the opaque fallback. The menu of a select is opened
on the page and in a dialog, left with Back and chosen from. The probe needs no
native library or network.

On a page and in a sheet, the probe taps the same point with a button above
and below a scrolled editor. It checks focus at a rounded pixel edge and
during layout motion. At five densities it measures text, hint and caret
positions and checks multiline text as the editor leaves content sizing.
It draws the focused editor’s cursor and handles across local scheme changes
and checks that the highlight keeps its opacity and the IME keeps its composing span.

On a fresh API 37.2 emulator with blur enabled, add `-e toggleGlass true`
after `am instrument -w` to detach and reattach the canvas, then toggle
window blur and high-contrast text on the same view. Android can recreate
the activity when display contrast changes. Run the probe separately with
raised display contrast to check that fallback.
The probe requires each setting to be unset and restores it after the check.
A paint update under blur must keep the same focused editor and leave the
sheet card transparent. A solid panel hides the button and unmounts the
field. Both must return when blur resumes. Each accessibility event must
see both panels in the same state.

```sh
set -eu
out=$(mktemp -d)
mkdir -p "$out/assets/app_assets"
cp "$POPPINS" "$out/assets/app_assets/Poppins-Regular.ttf"
echo '{"stacks":{"8":["Poppins"]}}' > "$out/assets/font-stacks.json"
sdk=$ANDROID_HOME/platforms/android-36/android.jar
std=$KOTLIN_HOME/lib/kotlin-stdlib.jar
host=android/hybrid/app/src/main/java/exact/android
probe=android/hybrid/tests/assistive
set --
for file in "$host"/*.kt; do
    case "$file" in
        */FieldSchemeStub.kt|*/HintSizeStub.kt|*/CaretStub.kt|*/ExactDynamicPaletteStub.kt) continue ;;
        */ExactDialogHostStub.kt|*/ScrollSnapStub.kt|*/WheelScrollStub.kt|*/ExactNativeViewHostStub.kt) continue ;;
        */GrowingFieldStub.kt|*/VerticalInputStub.kt|*/ExactFontRegistryStub.kt|*/LayoutMotionStub.kt|*/PressDetailStub.kt|*/PressFeedbackStub.kt|*/TapPositionsStub.kt) continue ;;
        */MaterialBackdropStub.kt|*/ExactPredictiveBackStub.kt|*/ExactTransformsStub.kt|*/BorderPatternStub.kt|*/BoxShadowStub.kt|*/ImageBlurStub.kt|*/StatusBarStub.kt|*/SelectMenuStub.kt|*/InlineControlsStub.kt|*/AtomsStub.kt|*/TextSelectionStub.kt|*/ParagraphStub.kt|*/VirtualHitTestStub.kt|*/ListRevealsStub.kt|*/RoundedClipsStub.kt|*/SceneOverflowStub.kt) continue ;;
        */LinkRoleStub.kt) file="$host/links/LinkRole.kt" ;;
    esac
    set -- "$@" "$file"
done
kotlinc -jvm-target 17 -no-stdlib -no-reflect -classpath "$sdk:$std" -d "$out/test.jar" "$@" \
    "$host/scroll/WheelScroll.kt" "$host/scroll/ScrollSnap.kt" "$host"/nativeviews/*.kt \
    "$host/press/PressDetail.kt" "$host/press/PressFeedback.kt" "$host/gestures/TapPositions.kt" "$host"/predictiveback/*.kt \
    "$host/transforms/ExactTransforms.kt" "$host/window/StatusBar.kt" "$host/paint/BorderPattern.kt" "$host/paint/BoxShadow.kt" "$host/paint/ImageBlur.kt" \
    "$host/fields/FieldScheme.kt" "$host/fields/Caret.kt" "$host/fields/HintSize.kt" "$host/colours/ExactDynamicPalette.kt" \
    "$host/fields/GrowingField.kt" "$host/fields/VerticalInput.kt" "$host/fonts/ExactFontRegistry.kt" "$host/layout/LayoutMotion.kt" \
    "$host/atoms/Atoms.kt" "$host/atoms/TextRuns.kt" "$host/atoms/FieldAtoms.kt" "$host/text/TextSelection.kt" \
    "$host/tier2/GlyphTextRenderer.kt" "$host/tier2/ExglWire.kt" \
    "$host/paragraph/Paragraph.kt" "$host/paragraph/InlineControls.kt" "$host/geometry/VirtualHitTest.kt" \
    "$host/lists/ListReveals.kt" "$host/scroll/SceneOverflow.kt" "$host/scroll/RoundedClips.kt" \
    "$host/glass/MaterialBackdrop.kt" "$host/dialogs/SheetDetentState.kt" "$host/dialogs/SheetPredictiveBackState.kt" \
    "$host/dialogs/ExactDialogHost.kt" "$host/dialogs/Alerts.kt" "$probe/CanvasProbe.kt" "$probe/GlassProbe.kt" "$probe/BarProbe.kt" "$probe/FieldProbe.kt" "$probe/InkProbe.kt" "$host/images/ImageShrink.kt" "$probe/ImageProbe.kt" "$probe/FieldScrollProbe.kt" "$host/pickers/SelectMenu.kt" "$host/pickers/OptionGroups.kt" "$host/pickers/OptionLines.kt" "$probe/SelectMenuProbe.kt" "$probe/WheelProbe.kt" android/hybrid/tests/jvm/AccessibilityScrollTest.kt
java -cp "$out/test.jar:$sdk:$std" exact.android.AccessibilityScrollTest
d8 --lib "$sdk" --min-api 29 --output "$out" "$out/test.jar" "$std"
aapt2 link -I "$sdk" -A "$out/assets" --manifest "$probe/AndroidManifest.xml" -o "$out/probe.apk"
(cd "$out" && zip -q probe.apk classes.dex)
keytool -genkeypair -alias test -keyalg RSA -keystore "$out/keys" -storepass testonly -dname CN=Test
apksigner sign --ks "$out/keys" --ks-pass pass:testonly --out "$out/signed.apk" "$out/probe.apk"
adb install -t "$out/signed.apk"
trap 'adb uninstall org.exact.canvasprobe' EXIT
adb shell am instrument -w org.exact.canvasprobe/exact.android.CanvasProbe | tee "$out/result"
grep -q 'result=passed' "$out/result"
```
