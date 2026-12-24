/// The query for one record of the inbox. Page.swift writes a NUL before each of the three parts.
/// An older extension wrote the text alone.
func shareValue(_ record: String) -> String? {
  var parts = record.split(separator: "\0", maxSplits: 3, omittingEmptySubsequences: false)
  if parts.count != 4 || !parts[0].isEmpty { parts = ["", "", "", record[...]] }
  var query = ""
  for (name, part) in zip(shareNames, parts.dropFirst()) where !name.isEmpty && !part.isEmpty {
    guard let value = shareEncoded(part) else { return nil }
    query += (query.isEmpty ? "?" : "&") + name + "=" + value
  }
  return query
}
