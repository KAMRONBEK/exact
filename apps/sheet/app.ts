type Cell = {
  address: string, source: string, result: string, issue: boolean, numeric: boolean,
  sourceBytes: number, valueBytes: number,
}
type Row = { index: number, cells: Cell[] }
type FillLimit = { row: number, column: number, lastRow: number, lastColumn: number }
type Sheet = {
  start: number, firstFormula: number, firstForward: number, columns: string[], rows: Row[],
  limits: FillLimit[], formulas: number, errors: number[], error: string, tsv: string,
}

const letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ"
const decimal = /^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)$/

const aggregates = ["SUM", "AVERAGE", "MIN", "MAX", "COUNT"]
const comparisons = ["<>", "<=", ">=", "=", "<", ">"]
const maxDepth = 32
const maxRows = 4096
// One private-use UTF-16 unit per row keeps a full sort in one history entry.
const orderBase = 0xe000

type Summary = {
  first: number, last: number,
  count: number, sum: number, min: number, max: number,
}

// Shift the decimal point in the shortest spelling. Multiplying by a
// power of ten first can turn 1.005 into a value just below 100.5.
function round(value: number, precision: number): number {
  if (!Number.isFinite(value) || !Number.isFinite(precision)) throw "#NUM!"
  const places = Math.trunc(precision)
  const parts = String(Math.abs(value)).split("e")
  const mantissa = parts[0].split(".")
  const digits = mantissa[0] + (mantissa[1] || "")
  const keep = mantissa[0].length + Number(parts[1] || 0) + places
  if (keep >= digits.length) return value
  if (keep < 0) return 0
  let prefix = digits.slice(0, keep)
  if (digits.charAt(keep) >= "5") {
    let end = keep
    while (end > 0 && digits.charAt(end - 1) === "9") end--
    const next = end ? Number(digits.charAt(end - 1)) + 1 : 1
    prefix = digits.slice(0, Math.max(0, end - 1)) + String(next) + "0".repeat(keep - end)
  }
  const result = Number((prefix || "0") + "e" + String(-places))
  if (!Number.isFinite(result)) throw "#NUM!"
  return value < 0 ? -result : result
}

function compare(left: number, op: string | undefined, right: number): boolean {
  if (op === "=") return left === right
  if (op === "<") return left < right
  if (op === ">") return left > right
  if (op === "<=") return left <= right
  if (op === ">=") return left >= right
  return left !== right
}

function formula(
  source: string,
  rows: number,
  columns: number,
  read: (row: number, col: number) => number | string,
  ranges: Map<number, Summary> | undefined,
): number {
  const text = source.toUpperCase()
  const conditional = text.includes("IF(")
  let pos = 1
  function take(token: string): boolean {
    while (text.charAt(pos) === " ") pos++
    if (text.slice(pos, pos + token.length) !== token) return false
    pos += token.length
    return true
  }
  function address(evaluate: boolean): number[] {
    while (text.charAt(pos) === " ") pos++
    if (text.charAt(pos) === "$") pos++
    const start = pos
    while (pos < text.length && text.charAt(pos) >= "A" && text.charAt(pos) <= "Z") pos++
    if (pos === start) throw "#REF!"
    const col = pos - start === 1 ? letters.indexOf(text.charAt(start)) : -1
    if (text.charAt(pos) === "$") pos++
    const digit = pos
    while (pos < text.length && text.charAt(pos) >= "0" && text.charAt(pos) <= "9") pos++
    if (digit === pos || text.charAt(digit) === "0") throw "#REF!"
    const row = Number(text.slice(digit, pos)) - 1
    if (evaluate && (row >= rows || col < 0 || col >= columns)) throw "#REF!"
    return [row, col]
  }
  function range(evaluate: boolean) {
    const first = address(evaluate)
    if (!take(":")) throw "#ERROR!"
    const last = address(evaluate)
    return { row: first[0], col: first[1], height: last[0] - first[0] + 1, width: last[1] - first[1] + 1 }
  }
  function criterion(evaluate: boolean): string | number {
    if (take('"')) {
      const start = pos
      while (true) {
        pos = text.indexOf('"', pos)
        if (pos < 0) throw "#ERROR!"
        pos++
        if (text.charAt(pos) !== '"') return text.slice(start, pos - 1).replace(/""/g, '"')
        pos++
      }
    }
    const literal = /^[+-]?(?:[0-9]+\.?[0-9]*|\.[0-9]+)/.exec(text.slice(pos))
    if (literal) {
      pos += literal[0].length
      return Number(literal[0])
    }
    const cell = address(evaluate)
    return evaluate ? read(cell[0], cell[1]) : 0
  }
  function grouped(kind: "count" | "sum" | "average", evaluate: boolean): number {
    const keys = range(evaluate)
    if (!take(",")) throw "#ERROR!"
    let target = criterion(evaluate)
    const amounts = kind !== "count" && take(",") ? range(evaluate) : keys
    if (!take(")")) throw "#ERROR!"
    if (!evaluate) return 0
    if (keys.height < 1 || keys.width < 1 ||
        keys.height !== amounts.height || keys.width !== amounts.width) throw "#REF!"
    let op: string | undefined
    if (typeof target === "string") {
      const label = target.trim().toUpperCase()
      op = comparisons.find(token => label.startsWith(token))
      const operand = op ? label.slice(op.length).trim() : label
      if (decimal.test(operand)) target = Number(operand)
      else if (op || /[?*~]/.test(label)) throw "#VALUE!"
      else target = label
    }
    if (typeof target === "number" && !Number.isFinite(target)) throw "#NUM!"
    let total = 0
    let count = 0
    for (let r = 0; r < keys.height; r++) {
      for (let c = 0; c < keys.width; c++) {
        const key = read(keys.row + r, keys.col + c)
        const match = typeof target === "number"
          ? typeof key === "number" && compare(key, op || "=", target)
          : typeof key === "string" && key.toUpperCase() === target
        if (!match) continue
        if (kind === "count") {
          count++
          continue
        }
        const amount = amounts === keys ? key : read(amounts.row + r, amounts.col + c)
        if (typeof amount === "number") {
          total += amount
          count++
        }
      }
    }
    if (kind === "count") return count
    if (kind === "sum") return total
    if (!count) throw "#DIV/0!"
    return total / count
  }
  function condition(depth: number, evaluate: boolean): boolean {
    const left = expression(depth, evaluate)
    const op = comparisons.find(token => take(token))
    const right = op ? expression(depth, evaluate) : 0
    if (!evaluate) return false
    if (!Number.isFinite(left) || !Number.isFinite(right)) throw "#NUM!"
    return compare(left, op, right)
  }
  function atom(depth: number, evaluate: boolean): number {
    if (depth > 24) throw "#DEPTH!"
    if (take("-")) return -atom(depth + 1, evaluate)
    if (take("+")) return atom(depth + 1, evaluate)
    if (take("(")) {
      const result = expression(depth + 1, evaluate)
      if (!take(")")) throw "#ERROR!"
      return result
    }
    if (conditional && take("IF(")) {
      const matches = condition(depth + 1, evaluate)
      if (!take(",")) throw "#ERROR!"
      const first = expression(depth + 1, evaluate && matches)
      if (!take(",")) throw "#ERROR!"
      const second = expression(depth + 1, evaluate && !matches)
      if (!take(")")) throw "#ERROR!"
      return matches ? first : second
    }
    if (text.charAt(pos) === "R" && take("ROUND(")) {
      const value = expression(depth + 1, evaluate)
      if (!take(",")) throw "#ERROR!"
      const places = expression(depth + 1, evaluate)
      if (!take(")")) throw "#ERROR!"
      return evaluate ? round(value, places) : 0
    }
    if (conditional && take("COUNTIF(")) return grouped("count", evaluate)
    if (conditional && take("SUMIF(")) return grouped("sum", evaluate)
    if (conditional && take("AVERAGEIF(")) return grouped("average", evaluate)
    const aggregate = aggregates.find(name => take(name + "("))
    if (aggregate) {
      const a = address(evaluate)
      if (!take(":")) throw "#ERROR!"
      const b = address(evaluate)
      if (!take(")")) throw "#REF!"
      if (!evaluate) return 0
      if (b[0] < a[0] || b[1] < a[1]) throw "#REF!"
      // Keep one completed prefix per column span. Extend in row order so
      // a running total rounds exactly as it would on a fresh scan.
      const span = a[1] * columns + b[1]
      const saved = ranges?.get(span)
      const prefix = saved && saved.first === a[0] && saved.last <= b[0] ? saved : undefined
      let count = prefix?.count ?? 0
      let sum = prefix?.sum ?? 0
      let min = prefix?.min ?? 0
      let max = prefix?.max ?? 0
      for (let r = prefix ? prefix.last + 1 : a[0]; r <= b[0]; r++) {
        for (let c = a[1]; c <= b[1]; c++) {
          const value = read(r, c)
          if (typeof value !== "number") continue
          min = count ? Math.min(min, value) : value
          max = count ? Math.max(max, value) : value
          sum += value
          count++
        }
      }
      if (prefix?.last !== b[0]) {
        ranges?.set(span, { first: a[0], last: b[0], count, sum, min, max })
      }
      if (aggregate === "MIN") return min
      if (aggregate === "MAX") return max
      if (aggregate === "COUNT") return count
      if (aggregate === "AVERAGE") {
        if (count === 0) throw "#DIV/0!"
        return sum / count
      }
      return sum
    }
    if (text.charAt(pos) === "$" || (text.charAt(pos) >= "A" && text.charAt(pos) <= "Z")) {
      const ref = address(evaluate)
      if (!evaluate) return 0
      const value = read(ref[0], ref[1])
      if (typeof value === "number") return value
      if (value === "") return 0
      throw "#VALUE!"
    }
    const first = pos
    while (pos < text.length && "0123456789.".includes(text.charAt(pos))) pos++
    const token = text.slice(first, pos)
    if (!decimal.test(token)) throw "#ERROR!"
    return Number(token)
  }
  function factor(depth: number, evaluate: boolean): number {
    let value = atom(depth, evaluate)
    while (take("%")) value /= 100
    return value
  }
  function product(depth: number, evaluate: boolean): number {
    let n = factor(depth, evaluate)
    while (true) {
      if (take("*")) n *= factor(depth, evaluate)
      else if (take("/")) {
        const d = factor(depth, evaluate)
        if (evaluate && d === 0) throw "#DIV/0!"
        if (evaluate) n /= d
      } else return n
    }
  }
  function expression(depth: number, evaluate: boolean): number {
    let n = product(depth, evaluate)
    while (true) {
      if (take("+")) n += product(depth, evaluate)
      else if (take("-")) n -= product(depth, evaluate)
      else return n
    }
  }
  // Validate both branches before a conditional can spend the sheet's read budget.
  if (conditional) {
    expression(0, false)
    if (pos !== text.length) throw "#ERROR!"
    pos = 1
  }
  const n = expression(0, true)
  if (pos !== text.length) throw "#ERROR!"
  if (!Number.isFinite(n)) throw "#NUM!"
  return n
}

function byteLength(text: string): number {
  let bytes = 0
  for (let i = 0; i < text.length; i++) {
    const unit = text.charCodeAt(i)
    if (unit < 128) bytes++
    else if (unit < 2048) bytes += 2
    else if (unit >= 0xd800 && unit <= 0xdfff) bytes += 2
    else bytes += 3
  }
  return bytes
}

type Edit = { row: number, column: number, text: string, fill: string, height: number, width: number }

// Numeric keys may have more significant digits than a double can hold.
// Compare normalized digits, and keep the original text with its row.
function sortKey(value: string, index: number) {
  const text = value.trim()
  if (!decimal.test(text)) {
    return { index, kind: text ? 2 : 3, digits: 0, key: text.toLowerCase() }
  }
  const parts = text.replace(/^[+-]/, "").split(".")
  const units = parts[0].replace(/^0+/, "")
  const fraction = (parts[1] || "").replace(/0+$/, "")
  const kind = !units && !fraction ? 0 : text.startsWith("-") ? -1 : 1
  return { index, kind, digits: units.length, key: units + "." + fraction }
}

export function sortRows(values: readonly string[]): { ascending: string, descending: string } {
  const keys = values.map(sortKey)
  function order(direction: number): string {
    keys.sort((a, b) => {
      if (a.kind !== b.kind) {
        return (a.kind - b.kind) * (a.kind < 2 && b.kind < 2 ? direction : 1)
      }
      const comparison = a.digits - b.digits || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0)
      return comparison * direction * (a.kind < 0 ? -1 : 1) || a.index - b.index
    })
    return keys.every((key, i) => key.index === i) ? "" : keys.map(key => String.fromCharCode(orderBase + key.index)).join("")
  }
  return { ascending: order(1), descending: order(-1) }
}

function expands(fill: string): boolean {
  return fill === "expand" || fill === "expandDown" || fill === "expandRight"
}

// Pastes supply their own text. Stop at the next fill or clear because a
// fill can copy earlier results beyond the rectangle that gets replaced.
function replacedFill(fill: Edit, edits: readonly Edit[], index: number): boolean {
  for (let i = index + 1; i < edits.length; i++) {
    const next = edits.at(i)!
    if (!next.fill || expands(next.fill)) continue
    // A covering fill in the same direction reads a leading edge that
    // the earlier fill left untouched.
    return (next.fill === "clear" || next.fill === fill.fill) &&
      next.row <= fill.row && next.column <= fill.column &&
      next.row + next.height >= fill.row + fill.height &&
      next.column + next.width >= fill.column + fill.width
  }
  return false
}

function shifted(source: string, down: number, right: number): string {
  if ((!down && !right) || !source.trim().startsWith("=")) return source
  // Adjacent quoted segments also protect doubled quotes inside a label.
  return source.replace(/"[^"]*(?:"|$)|(^|[=<>+\-*\/:,( ])(\$?)([a-zA-Z])(\$?)([1-9][0-9]{0,3})\b/g,
    (match, before, fixedColumn, column, fixedRow, row) => {
      if (match.startsWith('"')) return match
      if (right && !fixedColumn) {
        const index = letters.indexOf(column.toUpperCase()) + right
        // Keep the source beyond Z so an out-of-table reference remains visible.
        const name = index < letters.length ? letters.charAt(index) : "A" + letters.charAt(index - letters.length)
        column = column === column.toLowerCase() ? name.toLowerCase() : name
      }
      return before + fixedColumn + column + fixedRow + (fixedRow ? row : Number(row) + down)
    })
}

function fillDistance(source: string, remaining: number, axis: "row" | "column"): number {
  const fits = (n: number) => (axis === "row" ? shifted(source, n, 0) : shifted(source, 0, n)).length <= 256
  if (fits(remaining)) return remaining
  let low = 0
  let high = remaining
  while (high - low > 1) {
    const mid = Math.floor((low + high) / 2)
    if (fits(mid)) low = mid
    else high = mid
  }
  return low
}

function csvRow(line: string, row: number): string[] {
  const fields: string[] = []
  let start = 0
  while (true) {
    if (fields.length === letters.length) throw `Row ${row} exceeds 26 columns (A–Z).`
    const address = letters.charAt(fields.length) + row
    let end = start
    let text: string
    if (line.charAt(start) === '"') {
      end++
      while (true) {
        end = line.indexOf('"', end)
        if (end < 0) throw `${address} needs a closing quote on the same line.`
        if (line.charAt(end + 1) !== '"') break
        end += 2
      }
      text = line.slice(start + 1, end).replace(/""/g, '"')
      end++
      if (end < line.length && line.charAt(end) !== ",") throw `Expected a comma after ${address}.`
    } else {
      end = line.indexOf(",", start)
      if (end < 0) end = line.length
      text = line.slice(start, end)
      if (text.includes('"')) throw `Unexpected quote in ${address}.`
    }
    if (text.includes("\t")) throw `Remove the tab in ${address} before importing.`
    fields.push(text)
    if (end === line.length) return fields
    start = end + 1
  }
}

export function calculate(input: string, edits: readonly Edit[], csv: boolean, boundary: readonly Row[], replay: number): Sheet {
  const empty = (error: string): Sheet => ({
    start: 0, firstFormula: 0, firstForward: 0, columns: [], rows: [], limits: [], formulas: 0, errors: [], error, tsv: "",
  })
  if (input.length > 65536) return empty("Open a smaller table (64 KiB maximum).")
  if (input.includes("\u0000")) return empty("Remove null characters before opening this table.")
  const lines = input.replace(/^\uFEFF/, "").replace(/\r\n?/g, "\n").split("\n")
  if (lines.at(-1) === "") lines.pop()
  if (lines.length === 0) return empty("This table is empty.")
  if (lines.length > maxRows) return empty("Open a table with at most 4,096 rows.")
  const data: string[][] = []
  let width = 1
  for (const line of lines) {
    let row: string[]
    try {
      row = csv ? csvRow(line, data.length + 1) : line.split("\t")
    } catch (error) {
      return empty(typeof error === "string" ? error : "Could not read this CSV file.")
    }
    if (row.length > letters.length) return empty("Open a table with up to 26 columns (A–Z).")
    width = Math.max(width, row.length)
    for (let i = 0; i < row.length; i++) {
      if (row[i].length > 256) return empty(`Keep ${letters.charAt(i)}${data.length + 1} within 256 characters.`)
    }
    data.push(row)
  }
  if (data.length * width > 6144) {
    return empty(`This table has ${data.length} rows and ${width} columns. Open up to 6,144 cells including blanks.`)
  }
  // A later fill can start inside an earlier one. Carry its original
  // source and total offset until the last edit touching each cell.
  const fills = new Map<number, { source: string, down: number, right: number }>()
  // Later pastes can widen a table without moving an earlier fill.
  const stride = letters.length
  function applyFills(): boolean {
    for (const [i, fill] of fills) {
      const row = data.at(Math.floor(i / stride))!
      const c = i % stride
      const source = shifted(fill.source, fill.down, fill.right)
      if (source.length > 256) return false
      while (row.length < c) row.push("")
      row.splice(c, 1, source)
    }
    fills.clear()
    return true
  }
  let historyUnits = 0
  for (let index = 0; index < edits.length; index++) {
    const edit = edits.at(index)!
    historyUnits += edit.text.length
    if (index >= 128 || edit.text.length > 4096 || historyUnits > 32768 + 256 * (index + 1)) {
      return empty("Undo the last edit to stay within the history limit.")
    }
    if (edit.fill === "sort") {
      // A fill can refer to a row about to move. Materialize it first.
      if (!applyFills() || data.some(row => row.some(source => source.trim().startsWith("=")))) {
        return empty("Undo the sort. Sorting requires a table without formulas.")
      }
      const order = edit.text.split("").map(unit => unit.charCodeAt(0) - orderBase)
      const height = edit.height
      if (edit.row < 0 || height < 2 || edit.row + height > data.length ||
          edit.column < 0 || edit.column >= width || order.length !== height ||
          order.some(i => i < 0 || i >= height) ||
          new Set(order).size !== height) {
        return empty("Undo the invalid row order.")
      }
      const rows = data.slice(edit.row, edit.row + height)
      data.splice(edit.row, height, ...order.map(i => rows.at(i)!))
      continue
    }
    if (edit.fill && !expands(edit.fill)) {
      const across = edit.fill === "right"
      if ((!across && edit.fill !== "down" && edit.fill !== "clear") ||
          edit.row < 0 || edit.height < 1 || edit.row + edit.height > data.length ||
          edit.column < 0 || edit.width < 1 || edit.column + edit.width > width) {
        return empty("Choose a range inside the table.")
      }
      if (edit.fill === "clear") {
        const end = edit.column + edit.width
        for (let r = edit.row; r < edit.row + edit.height; r++) {
          data.at(r)!.fill("", edit.column, end)
          for (let c = edit.column; c < end; c++) fills.delete(r * stride + c)
        }
        continue
      }
      if (replacedFill(edit, edits, index)) continue
      const count = across ? edit.height : edit.width
      const length = across ? edit.width : edit.height
      for (let i = 0; i < count; i++) {
        const r = across ? edit.row + i : edit.row
        const c = across ? edit.column : edit.column + i
        const start = r * stride + c
        const prior = fills.get(start)
        const source = prior?.source ?? data.at(r)?.at(c) ?? ""
        for (let delta = 1; delta < length; delta++) {
          const down = (prior?.down ?? 0) + (across ? 0 : delta)
          const right = (prior?.right ?? 0) + (across ? delta : 0)
          fills.set(start + (across ? delta : delta * stride), { source, down, right })
        }
      }
      continue
    }
    const block = edit.text.split("\n").map(line => line.split("\t"))
    const columns = block[0].length
    if (expands(edit.fill)) {
      const rows = Math.max(data.length, edit.row + block.length)
      width = Math.max(width, edit.column + columns)
      if (rows > maxRows || width > letters.length || rows * width > 6144) {
        return empty("Undo the paste to keep the table within the size limit.")
      }
      while (data.length < rows) data.push([])
    }
    if (edit.row < 0 || edit.column < 0 ||
        edit.column + columns > width || /[\r\0]/.test(edit.text) ||
        block.some(row => row.length !== columns || row.some(value => value.length > 256))) {
      return empty("Choose a rectangle that fits in the table.")
    }
    let r = edit.row
    for (const cells of block) {
      const row = data.at(r)
      if (!row) return empty("The pasted cells extend past the table.")
      while (row.length < edit.column) row.push("")
      row.splice(edit.column, columns, ...cells)
      for (let c = 0; c < columns; c++) fills.delete(r * stride + edit.column + c)
      r++
    }
  }
  if (!applyFills()) return empty("Undo the fill to keep each cell within 256 characters.")
  const columns = letters.slice(0, width).split("")
  const rows: Row[] = []
  const limits: FillLimit[] = []
  const results = new Map<number, number | string>()
  const ranges = new Map<number, Summary>()
  const errors: number[] = []
  let formulas = 0
  let reads = 0
  let firstForward = data.length
  let evaluating = 0
  function read(row: number, col: number, depth: number): number | string {
    if (depth > maxDepth || ++reads > 65536) throw "#LIMIT!"
    // A cache hit or a failing reference can still depend on a later edit.
    if (row > evaluating && evaluating < firstForward) firstForward = evaluating
    const index = row * width + col
    const cached = results.get(index)
    if (typeof cached === "string") throw cached
    if (typeof cached === "number") return cached
    const source = (data.at(row)?.at(col) || "").trim()
    // A label or empty cell is skipped in a range. A direct reference
    // distinguishes the two. Only numbers and failures enter the cache.
    if (!source.startsWith("=") && !decimal.test(source)) return source
    results.set(index, "#CYCLE!")
    try {
      const n = source.startsWith("=")
        ? formula(source, data.length, width, (r, c) => read(r, c, depth + 1), depth < maxDepth ? ranges : undefined)
        : Number(source)
      if (!Number.isFinite(n)) throw "#NUM!"
      results.set(index, n)
      return n
    } catch (e) {
      // A shorter path to the same cell can still fit the reference depth.
      if (e === "#LIMIT!") results.delete(index)
      else results.set(index, typeof e === "string" ? e : "#ERROR!")
      throw e
    }
  }
  // Replay formulas in order, including the retained rows. Later cells
  // need their exact results, range summaries and remaining read budget.
  const prior = boundary.at(0)
  const start = prior && prior.index >= 0 && prior.index + 1 < data.length && prior.cells.length === width
    ? prior.index + 1 : 0
  let firstFormula = data.length
  for (let r = Math.min(start, replay); r < data.length; r++) {
    evaluating = r
    const previous = start > 0 && r === start ? prior : rows.at(-1)
    const cells: Cell[] = []
    let sources = 0
    let values = 0
    for (let c = 0; c < width; c++) {
      const source = data.at(r)?.at(c) || ""
      let result = ""
      let issue = false
      const text = source.trim()
      const computed = text.startsWith("=")
      if (computed) {
        if (!formulas) firstFormula = r
        formulas++
        try {
          const n = read(r, c, 0)
          if (r >= start) result = typeof n === "number" ? String(Number(n.toPrecision(12))) : n
        } catch (e) {
          errors.push(r * width + c)
          issue = true
          result = typeof e === "string" ? e : "#ERROR!"
        }
      }
      // A shift adds at most two characters per reference. Only send
      // bounds for formulas that could grow beyond the cell limit.
      if (computed && source.length > 128) {
        const lastRow = r + fillDistance(source, data.length - r - 1, "row")
        const lastColumn = c + fillDistance(source, width - c - 1, "column")
        if (lastRow < data.length - 1 || lastColumn < width - 1) {
          limits.push({ row: r, column: c, lastRow, lastColumn })
        }
      }
      if (r < start) continue
      const address = letters.charAt(c) + String(r + 1)
      // Count one separator per cell. Copy and export decide whether
      // the last row needs its terminator.
      const size = byteLength(source)
      sources += size + 1
      values += (computed ? byteLength(result) : size) + 1
      const above = previous?.cells.at(c)
      // Literal cells already carry their displayed text in source.
      cells.push({
        address, source, result, issue,
        numeric: computed ? !issue : decimal.test(text) && Number.isFinite(Number(text)),
        sourceBytes: sources + (above?.sourceBytes || 0),
        valueBytes: values + (above?.valueBytes || 0),
      })
    }
    if (r >= start) rows.push({ index: r, cells })
  }
  // The reader consumes one leading byte order mark and one final newline.
  const prefix = data[0][0].startsWith("\uFEFF") ? "\uFEFF" : ""
  const suffix = width === 1 && data.at(-1)?.[0] === "" ? "\n" : ""
  const bytes = rows[rows.length - 1].cells[width - 1].sourceBytes - 1 + byteLength(prefix) + suffix.length
  const tsv = bytes > 65536 ? ""
    : prefix + data.map(row => row.join("\t") + "\t".repeat(width - row.length)).join("\n") + suffix
  return { start, firstFormula, firstForward, columns, rows, limits, formulas, errors, error: "", tsv }
}
