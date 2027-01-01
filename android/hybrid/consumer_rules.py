"""Write consumer.pro: the shrinker rules of each library, with the classes in its scope by name.

R8 cannot limit a rule to some classes. Each class pattern therefore becomes the names that it
matches among the library, what it depends on and what uses it, provider code included.
"""
import itertools, json, math, re, sys, zipfile
from functools import lru_cache
from pathlib import Path

LIMIT = 1_000_000
MANY = f"it pairs more than {LIMIT} classes and types"
ELSEWHERE = "a reference leads to a wildcard of another class in the list"
files = {}
# The class names that a rule can hold.
NAME = re.compile(r"[\w$-]+(?:\.[\w$-]+)*")
# A numbered wildcard is <1*>. A reference to it is <1>, as in the source.
MARK = re.compile(r"<(\d+)(\*{1,3}|[?%]|)>")
TOKEN = r"[\w$.*?%<>-]+"
MODIFIER = ("public|private|protected|static|final|abstract|native|synchronized|transient|volatile"
            "|strictfp|bridge|varargs|synthetic|interface|enum")
# R8 reads `*;` as every member and does not number it.
EVERY = re.compile(rf"([{{;]\s*(?:(?:@{TOKEN}|!?(?:{MODIFIER}))\s+)*)\*(?=\s*;)")


@lru_cache(None)
def load(name):
    jar, entry = files[name]
    return jar.read(entry)


@lru_cache(None)
def supertypes(name):
    """What a class extends and implements, directly or not (JVMS 4.1 and 4.4)."""
    data = load(name)

    def u2(at):
        return int.from_bytes(data[at:at + 2], "big")

    text, classes, at, i = {}, {}, 10, 1
    while i < u2(8):
        tag, value = data[at], u2(at + 1)
        if tag == 1:
            text[i] = data[at + 3:at + 3 + value]
            at += value
        elif tag == 7:
            classes[i] = value
        at += {1: 3, 7: 3, 8: 3, 15: 4, 16: 3, 19: 3, 20: 3, 5: 9, 6: 9}.get(tag, 5)
        i += 2 if tag in (5, 6) else 1
    direct = [u2(at + 4), *(u2(at + 8 + 2 * k) for k in range(u2(at + 6)))]
    names = {text[classes[n]].decode("utf-8", "replace").replace("/", ".") for n in direct if n}
    return names.union(*(supertypes(n) for n in names if n in files))


def lineage(name):
    """The classes whose members a condition finds in this class."""
    return [name, *sorted(supertypes(name) & files.keys())]


@lru_cache(None)
def types(name):
    """The types in the descriptors of a class and of what it inherits.

    A string constant can hold any text between L and a semicolon, so only names count.
    """
    found = re.findall(rb"(?=L([^;<>()\[\x00-\x1f]+);)", b"\0".join(map(load, lineage(name))))
    names = {t.decode("utf-8", "replace").replace("/", ".") for t in found}
    return sorted(filter(NAME.fullmatch, names))


def numbers(text, references=False):
    return {n for n, kind in MARK.findall(text) if not (references and kind)}


def fill(text, values):
    return MARK.sub(lambda m: values.get(m[1], m[0]), text)


def match(pattern, names):
    """Yield the names that fit, with the text of each wildcard: the shortest one, as in R8."""
    if not MARK.search(pattern):
        yield from ((n, {}) for n in [pattern] if n in names)
        return
    any_package = re.fullmatch(MARK, pattern)
    rule, *rest = MARK.split(pattern)
    rule = re.escape(rule)
    for number, kind, text in zip(rest[::3], rest[1::3], rest[2::3]):
        some = {"": "(?!)", "?": "[^.]", "*": "[^.]*?"}.get(kind, ".*?")
        rule += f"(?P<w{number}>{'.*?' if any_package else some})" + re.escape(text)
    for name in names:
        if found := re.fullmatch(rule, name):
            yield name, {key[1:]: value for key, value in found.groupdict().items()}


def fits(option, rest):
    """A test that rules out a class without a required annotation or the named supertype."""
    base, _, members = rest.partition("{")
    base = re.search(r"(?:extends|implements)\s+(?:@\S+\s+)?([\w$.-]+)\s*$", base)
    base = base and base[1] in files and base[1]
    # Annotations of the class, then those of its members.
    on_class, on_members = [
        [n.replace(".", "/").encode() for n in re.findall(r"(?<!!)@(?!interface\s)([\w$.-]+)", text)]
        for text in (option, members)]
    # A condition also finds inherited members. Other rules do not require the members to exist.
    inherits = option.startswith("-if")
    if not inherits and not option.startswith("-keepclasseswith"):
        on_members = []

    def test(name):
        return (all(n in load(name) for n in on_class)
                and all(any(n in load(c) for c in (lineage(name) if inherits else [name])) for n in on_members)
                and (not base or base in supertypes(name)))
    return test, bool(base or on_class or on_members)


def select(patterns, values, scope, users=None, qualified=False):
    """Yield the classes that a list selects. The first pattern that fits a class decides."""
    default = users if users is not None and qualified else scope
    decided = set()
    for item in map(str.strip, fill(patterns, values).split(",")):
        # A Kotlin library can name callbacks in the app or another dependency.
        # A bare wildcard (including one in a list) still belongs to the library.
        pattern = item.lstrip("!")
        named = re.match(r"[\w$-]+(?:\.|$)", pattern)
        # Exclusions must also cover named callbacks selected by a later pattern.
        candidates = users if users is not None and (named or item.startswith("!")) else default
        for name, held in match(pattern, candidates):
            if name not in decided:
                decided.add(name)
                if item[0] != "!":
                    yield name, held
    if item[0] == "!":
        yield from ((name, {}) for name in default if name not in decided)


def resolve(texts, scope, users=None):
    """Yield the rule with literal class names, once for each set of texts that it refers to."""
    number = itertools.count(1)

    def mark(m):
        return m[0] if m[1] else f"<{next(number)}{m[0]}>"

    kind, names, rest, head, kept, members = [
        re.sub(r"\*{1,3}|[?%]|<(\d+)>", mark, EVERY.sub("\\1\0", text)) for text in texts]
    used = numbers(kind + names + rest + head + kept + members, references=True)
    # A class name can also refer to a type in the condition.
    needed = numbers(kept, references=True) - numbers(names)
    # The descriptors do not say what the name of a member or of the supertype matched.
    typed = re.sub(rf"\b(?:extends|implements)\s+(?:@\S+\s+)?{TOKEN}|{TOKEN}(?=\s*[(;])", "", rest)
    tokens = [t for t in re.findall(TOKEN, kind + typed) if needed & numbers(t)]
    own = {n for n, wildcard in MARK.findall(kept) if wildcard}
    if used - numbers(names + "".join(tokens)) - own:
        raise ValueError("a reference leads to neither a class name nor a type in the condition")
    conditions = [("", {})]
    if names:
        test, qualified = fits(kind, rest)
        conditions = [(c, held) for c, held in select(names, {}, scope, users, qualified) if test(c)]
        if conditions and not used:
            conditions = [(",".join(c for c, _ in conditions), {})]
    total = tried = 0
    for condition, held in conditions:
        choices = [[v for _, v in match(fill(t, held), types(condition))] for t in tokens]
        tried += math.prod(map(len, choices))
        if tried > LIMIT:
            raise ValueError(MANY)
        for choice in itertools.product(*choices):
            values = dict(held)
            for more in choice:
                values.update(more)
            if used - own - values.keys():
                raise ValueError(ELSEWHERE)
            groups = {}
            test, qualified = fits(head, fill(members, values))
            for name, more in select(kept, values, scope, users, qualified):
                if not test(name):
                    continue
                key = tuple(item for item in more.items() if item[0] in used)
                groups.setdefault(key, []).append(name)
                total += 1
                if total > LIMIT:
                    raise ValueError(MANY)
            for more, found in groups.items():
                each = {**values, **dict(more)}
                if used - each.keys():
                    raise ValueError(ELSEWHERE)
                for text in [*condition.split(","), *found, *each.values()]:
                    if not re.fullmatch(r"[\w$.-]*", text):
                        raise ValueError(f"it cannot name {text!r}")
                rule = "".join([fill(kind, each), condition, fill(rest, each), fill(head, each),
                                ",".join(found), fill(members, each)])
                yield MARK.sub(lambda m: m[2], rule).replace("\0", "*")


def class_entry(name):
    return name.lower().endswith(".class") and not name.startswith("META-INF/") and name != "module-info.class"


def render(src, graph, paths, provider=None, kotlin_app=False):
    provided = set()
    for path in paths:
        jar = zipfile.ZipFile(path)
        names = {n[:-6].replace("/", "."): (jar, n) for n in jar.namelist() if class_entry(n)}
        files.update(names)
        if path == provider:
            # Exact's glue and modules are compiled with the provider code but belong to the host.
            provided = {n for n in names if not n.startswith(("exact.android.", "exact.modules."))}

    users = dict.fromkeys(sorted(n for n in files if NAME.fullmatch(n) and n != "module-info")) if kotlin_app else None
    with (src / "consumer.pro").open("w" if kotlin_app else "x") as out:
        for group in graph["rules"]:
            scope = dict.fromkeys(sorted(provided.union(*(graph["classes"][key] for key in group["scope"]))))
            for name in scope:
                if not NAME.fullmatch(name):
                    sys.exit(f"{group['source']}: a rule cannot name {name!r}. Rename the class or choose another library.")
            for head, spec, condition, line in group["directives"]:
                if not spec:
                    print(head, file=out)
                    continue
                texts = []
                for option, classes in [condition or ("", ""), (head, spec)]:
                    names = re.match(r"(?:[^\s{,]+(?:\s*,\s*[^\s{,]+)*)?", classes)[0]
                    texts += [option, names, classes[len(names):]]
                if condition:
                    texts[2] += "\n"
                try:
                    rules = list(dict.fromkeys(resolve(texts, scope, users)))
                except ValueError as error:
                    sys.exit(f"{group['source']}:{line}: {error}. Simplify the rule or choose another library.")
                if rules:
                    print(*rules, sep="\n", file=out)
                elif line:
                    print(f"Left out {group['source']}:{line}. It names no class of the library, "
                          "its dependencies or its users.")
        if provider:
            print("-keep class exact.android.app." + (src / "consumer-marker").read_text(), file=out)


if sys.argv[1] != "--kotlin":
    src, provider, kotlin = map(Path, sys.argv[1:4])
    graph = json.loads((src / "ExactLibraries.json").read_bytes())
    render(src, graph, [*src.glob("*.jar"), provider, kotlin], provider)
