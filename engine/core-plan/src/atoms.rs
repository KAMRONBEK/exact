//! Inline atoms of a Markdown text: the faces a binding supplies, and what each declaration
//! measures and paints (LLP 1045.000 D2 to D4).

/// A length as an atom's declaration writes it: points, and a multiple of the label's size.
pub type AtomLength = [f32; 2];

/// What a pill keeps beside its label. `None` takes the platform's measure.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AtomRoom {
    /// The padding on each inline side.
    pub padding: Option<AtomLength>,
    /// The side of the icon's square.
    pub icon: Option<AtomLength>,
    /// The space between the icon and the label.
    pub gap: Option<AtomLength>,
    /// The border's width on every side, in points.
    pub border: f32,
}

/// What a pill paints. Each colour is a light and a dark `0xRRGGBBAA`; `None` takes the
/// platform's fill and the text's own ink.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AtomPaint {
    pub ink: Option<[u32; 2]>,
    pub fill: Option<[u32; 2]>,
    pub border: Option<[u32; 2]>,
    /// The radius of every corner, in points.
    pub radius: Option<f32>,
    pub underline: bool,
}

/// The declarations of a product's plan, compiled when the product is built. A macOS
/// development host opens any plan, so it reads the plan it is given.
#[derive(Clone, Copy)]
pub struct AtomLink {
    /// What a kind measures, by the text's `atoms` table and the kind's name in it.
    pub room: fn(&str, &str) -> Option<AtomRoom>,
    /// What a kind paints, by the text's `atomStyles` table and the kind's name in it.
    pub paint: fn(&exact_plan::Plan, &str, &str) -> Option<AtomPaint>,
    /// A face's colour: a theme entry by its name, or a CSS colour.
    pub colour: fn(&exact_plan::Plan, &str) -> Option<[u32; 2]>,
}

impl AtomLink {
    /// A product with no declaration of its own.
    pub const NONE: AtomLink = AtomLink {
        room: |_, _| None,
        paint: |_, _, _| None,
        colour: |_, text| crate::computed::colour_text(text),
    };
}

/// The bound list of `AtomFace` records as the named JSON the Markdown reader takes. Empty
/// fields are left out: the reader gives them their defaults. `None` where the value is not
/// such a list.
#[cfg(any(test, exact_inline_atoms))]
pub(crate) fn faces_json(value: &exact_plan::Value) -> Option<alloc::string::String> {
    use alloc::string::String;
    use exact_plan::Value;
    use exact_schema::decorations::ATOM_FACE_FIELDS;
    let Value::List(faces) = value else {
        return None;
    };
    let mut json = String::from("[");
    for face in faces.iter() {
        let Value::Record(fields) = face else {
            return None;
        };
        if fields.len() != ATOM_FACE_FIELDS.len() {
            return None;
        }
        json.push_str(if json.len() > 1 { ",{" } else { "{" });
        let mut first = true;
        for (name, field) in ATOM_FACE_FIELDS.iter().zip(fields.iter()) {
            let text = field.as_str()?;
            if text.is_empty() {
                continue;
            }
            if !core::mem::take(&mut first) {
                json.push(',');
            }
            exact_plan::value::quote_json(name, &mut json);
            json.push(':');
            exact_plan::value::quote_json(text, &mut json);
        }
        json.push('}');
    }
    json.push(']');
    Some(json)
}
