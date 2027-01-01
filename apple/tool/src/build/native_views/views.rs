//! A view's typed surface is compiled in its provider target. The host owns
//! decoding and dispatch so providers never have to parse a props dictionary.
use super::calls::{encode, input};
use exact_module_schema::{
    codegen::{swift_command, swift_event, swift_label, swift_member, swift_type, swift_view},
    FieldDecl, ModuleSchema, TypeRef, ViewCommandDecl,
};
use std::fmt::Write;

fn raw_string(schema: &ModuleSchema, ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Id { .. } | TypeRef::String { .. } | TypeRef::Bytes { .. } => true,
        TypeRef::Named { name } => schema.enums.iter().any(|e| e.name == *name),
        TypeRef::Option { inner } => raw_string(schema, inner),
        _ => false,
    }
}

fn fields(name: &str, props: &[FieldDecl], out: &mut String) {
    writeln!(out, "  struct {name}: Decodable {{").unwrap();
    for field in props {
        writeln!(
            out,
            "    let {}: {}",
            swift_member(&field.name),
            swift_type(&field.ty, field.optional)
        )
        .unwrap();
    }
    out.push_str("  }\n");
}

pub(super) fn emit(
    schema: &ModuleSchema,
    module: &str,
    provider_type: &str,
    slots: bool,
    out: &mut String,
) {
    // All sibling providers compile, including those that place children in
    // other apps. Without a child in this plan the assignment is always empty.
    if !slots && schema.views.iter().any(|v| v.slot) {
        out.push_str(
            r#"
import SwiftUI
public enum ExactSlotted: Identifiable {
  public var id: UInt64 { switch self {} }
  public var view: ExactSlotView { switch self {} }
}
@MainActor public final class ExactSlotView: ExactAppModules.ExactNativeView, ObservableObject {
  #if os(macOS)
    public func sizeThatFits(_ size: CGSize) -> CGSize { fittingSize }
  #endif
}
#if os(macOS)
  public struct ExactSlottedView: NSViewRepresentable {
    private let child: ExactSlotted
    public init(_ child: ExactSlotted) { self.child = child }
    public func makeNSView(context: Context) -> ExactSlotView { child.view }
    public func updateNSView(_ view: ExactSlotView, context: Context) {}
  }
#else
  public struct ExactSlottedView: UIViewRepresentable {
    private let child: ExactSlotted
    public init(_ child: ExactSlotted) { self.child = child }
    public func makeUIView(context: Context) -> ExactSlotView { child.view }
    public func updateUIView(_ view: ExactSlotView, context: Context) {}
  }
#endif
@MainActor open class ExactSlotInstance: ExactNativeInstance {
  private var assigned = false
  func assignEmptySlot() {
    guard !assigned else { return }
    assigned = true
    slotChange([])
  }
  open func slotChange(_ assigned: [ExactSlotted]) {}
}
"#,
        );
    }
    for view in &schema.views {
        let class = swift_view(module, &view.name);
        let base = if view.slot {
            "ExactSlotInstance"
        } else {
            "ExactNativeInstance"
        };
        writeln!(out,r#"
@MainActor class {class}: {base} {{
  static let tag = {:?}
  static func factory(
    measureAtWidth fit: @escaping @MainActor (CGFloat, Props, ExactNativeFactory.MeasurementContext) -> ExactNativeFactory.Measurement?,
    _ make: @escaping ({provider_type}, ExactNativeEvents) -> {class}
  ) -> ExactNativeFactory {{
    factory(measureAtWidth: {{ width, props in
      fit(width, props, ExactNativeFactory.measurementContext)
    }}, make)
  }}
  static func factory(
    measureAtWidth: (@MainActor (CGFloat, Props) -> ExactNativeFactory.Measurement?)? = nil,
    _ make: @escaping ({provider_type}, ExactNativeEvents) -> {class}
  ) -> ExactNativeFactory {{
    let measure: ExactNativeFactory.Measure?
    if let fit = measureAtWidth {{
      measure = {{ width, raw in fit(width, try decodeProps(raw)) }}
    }} else {{
      measure = nil
    }}
    return ExactNativeFactory(for: {provider_type}.self, firstFrame: true, measureAtWidth: measure) {{ module, props, events in
      let instance = make(module,events)
      do {{
        try instance.setProps(props)
        return instance
      }} catch {{
        instance.destroy()
        throw error
      }}
    }}
  }}"#,view.name).unwrap();

        fields("Props", &view.props, out);
        let keys = view
            .props
            .iter()
            .filter(|f| !raw_string(schema, &f.ty))
            .map(|f| format!("{:?}", f.name))
            .collect::<Vec<_>>()
            .join(", ");
        let props = input(schema, &view.props);
        let empty = if view.slot && !slots {
            "\n    assignEmptySlot()"
        } else {
            ""
        };
        writeln!(
            out,
            r#"  func update(_ props: Props) throws {{}}
  private static func decodeProps(_ raw: [String: String]) throws -> Props {{
    let bytes = try ExactNativeInstance.encodeProps(raw, structured: [{keys}])
    return try JSONDecoder().decode(Props.self, from: {props})
  }}
  final override func setProps(_ raw: [String: String]) throws {{
    try update(Self.decodeProps(raw)){empty}
  }}"#
        )
        .unwrap();

        for event in &view.events {
            let name = &event.name;
            let method = swift_event(name);
            if event.payload == TypeRef::Unit {
                writeln!(
                    out,
                    "  func {method}() throws {{ try events.event({name:?}) }}"
                )
                .unwrap();
            } else {
                let ty = swift_type(&event.payload, false);
                let body = encode(schema, &event.payload);
                writeln!(out,"  func {method}(_ result: {ty}) throws {{ try events.event({name:?}, encoded: {body}) }}").unwrap();
            }
        }
        commands(schema, &view.commands, out);
        out.push_str("}\n");
    }
}

fn parameters(fields: &[FieldDecl]) -> String {
    fields
        .iter()
        .map(|f| {
            format!(
                "{}: {}",
                swift_member(&f.name),
                swift_type(&f.ty, f.optional)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn commands(schema: &ModuleSchema, commands: &[ViewCommandDecl], out: &mut String) {
    if commands.iter().any(|c| !c.answers()) {
        let units = commands.iter().filter(|c| !c.answers());
        out.push_str("  enum Command {\n");
        for command in units.clone() {
            write!(out, "    case {}", swift_command(command)).unwrap();
            if !command.args.is_empty() {
                write!(out, "({})", parameters(&command.args)).unwrap();
            }
            out.push('\n');
        }
        out.push_str(
            r#"  }
  func perform(_ command: Command) throws {
    throw ModuleCallError.declaredRefusal(reason: "Unhandled command")
  }
  final override func command(_ name: String, args: [String: Any]) throws {
    switch name {
"#,
        );
        for command in units {
            let args = decode(schema, command, out);
            let member = swift_command(command);
            writeln!(out, "      try perform(.{member}{args})").unwrap();
        }
        out.push_str(
            "    default: throw ModuleCallError.declaredRefusal(reason: name)\n    }\n  }\n",
        );
    }

    if !commands.iter().any(|c| c.answers()) {
        return;
    }
    let replies = commands.iter().filter(|c| c.answers());
    for command in replies.clone() {
        let method = swift_member(&command.name);
        let args = parameters(&command.args);
        let result = swift_type(&command.result, false);
        writeln!(
            out,
            r#"  func {method}({args}) throws -> {result} {{
    throw ModuleCallError.declaredRefusal(reason: "Unhandled command")
  }}"#
        )
        .unwrap();
    }
    out.push_str(
        r#"  final override func commandReply(_ name: String, args: [String: Any]) throws -> Data {
    switch name {
"#,
    );
    for command in replies {
        let method = swift_member(&command.name);
        let args = decode(schema, command, out);
        let result = swift_type(&command.result, false);
        let body = encode(schema, &command.result);
        writeln!(
            out,
            "      let result: {result} = try self.{method}{args}\n      return try {body}"
        )
        .unwrap();
    }
    out.push_str("    default: return try super.commandReply(name, args: args)\n    }\n  }\n");
}

/// Empty command cases have no parentheses. A method always has them.
fn decode(schema: &ModuleSchema, command: &ViewCommandDecl, out: &mut String) -> String {
    let name = &command.name;
    writeln!(out, "    case {name:?}:").unwrap();
    if command.args.is_empty() {
        return if command.answers() { "()" } else { "" }.into();
    }
    // Each case has its own scope. Module type names start with a letter.
    fields("_Arguments", &command.args, out);
    let body = input(schema, &command.args);
    writeln!(
        out,
        r#"      let bytes = try JSONSerialization.data(withJSONObject: args)
      let value = try JSONDecoder().decode(_Arguments.self, from: {body})"#
    )
    .unwrap();
    let values = command
        .args
        .iter()
        .map(|f| format!("{}: value.{}", swift_label(&f.name), swift_member(&f.name)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("({values})")
}

#[cfg(all(test, target_os = "macos"))]
#[path = "views_tests.rs"]
mod tests;
