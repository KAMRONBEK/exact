import Foundation

typealias ShareAnswer = (status: UInt16, body: Data)
let shareLimit = 64 << 10

struct ShareDeadline {
  func budget() -> UInt32? { 1000 }
}

let info: [String: Any] = [
  "ExactShareOrigins": ["https://league.example:443", "http://localhost:8080"],
  "ExactShareSecrets": ["session", "empty", "split", "absent"],
  "ExactShareSecretService": "com.example.app/exact.secrets",
]

func value(_ key: String) -> Any? { info[key] }

func keychain(_ query: [CFString: Any], _ found: inout CFTypeRef?) -> OSStatus {
  precondition(query[kSecAttrService] as? String == "com.example.app/exact.secrets")
  let kept = ["session": "s3cret", "empty": "", "split": "a\r\nx: y", "undeclared": "other"]
  guard let text = kept[query[kSecAttrAccount] as? String ?? ""] else {
    return errSecItemNotFound
  }
  found = Data(text.utf8) as CFData
  return errSecSuccess
}

@main
class Controller {
  static func main() {
    func read(_ lines: String...) -> URLRequest? {
      request(Data(lines.joined(separator: "\n").utf8))
    }
    let sent = read(
      "https://league.example/scores?week=1", "authorization", "Bearer {secret:session}", "x-two",
      "{secret:session}-{secret:session}", "", "one\n\ntwo")
    precondition(sent?.httpMethod == "POST")
    precondition(sent?.url?.absoluteString == "https://league.example/scores?week=1")
    precondition(sent?.value(forHTTPHeaderField: "authorization") == "Bearer s3cret")
    precondition(sent?.value(forHTTPHeaderField: "x-two") == "s3cret-s3cret")
    precondition(sent?.value(forHTTPHeaderField: "content-type") == "text/plain;charset=UTF-8")
    precondition(sent?.httpBody == Data("one\n\ntwo".utf8))
    for url in [
      "https://league.example", "HTTPS://League.Example/a", "https://league.example:443/a",
      "http://localhost:8080/a",
    ] { precondition(read(url, "", "") != nil, url) }
    for url in [
      "https://evil.example/", "https://league.example.evil.example/", "http://league.example/",
      "https://league.example:444/", "https://league.example@evil.example/",
      "https://user:key@league.example/", "https://evil.example\\@league.example/",
      "https://evil.example#@league.example/", "https://evil.example?@league.example/",
      "https://league.example%2eevil.example/", "https:league.example/", "//league.example/", "/a",
      "http://localhost/", "",
    ] { precondition(read(url, "", "") == nil, url) }
    for value in [
      "{secret:undeclared}", "{secret:absent}", "{secret:empty}", "{secret:split}", "{secret:}",
      "{secret:session", "{secret:session}{secret:other}",
    ] { precondition(read("https://league.example/", "x-key", value, "", "") == nil, value) }
    precondition(read("https://league.example/", "x-key", "", "") == nil, "a name without a value")
  }
}
