
# Read each winner's metadata at the R8 version of this build, even on a cache hit.
input_file = Path(sys.argv[2])
inputs = json.loads(input_file.read_bytes())
artifacts = inputs["artifacts"]
tracked = {path for artifact in artifacts for path in artifact["jars"]}
for path in inputs["paths"]:
    if path not in tracked:
        artifacts.append(dict(coordinate="", jars=[path], rules=[]))
for artifact in artifacts:
    source = artifact["coordinate"]
    prefix = source + "!/" if source else ""
    jars = {}
    try:
        for path in artifact["rules"]:
            member = prefix + Path(path).name
            add_rules(member, Path(path).read_bytes(), jars)
        for path in artifact["jars"]:
            member = prefix + re.sub(r"^dep-\d+-", "", Path(path).name)
            with zipfile.ZipFile(path) as jar:
                metadata(jar, member, jars)
                jars[path] = path
                classes[path] = [n[:-6].replace("/", ".") for n in jar.namelist()
                                 if class_entry(n)]
    except (OSError, ValueError, zipfile.BadZipFile) as error:
        sys.exit(f"{member}: {error}. Rebuild the Kotlin dependencies.")
if refusals:
    sys.exit("\n".join(refusals))
for rule in rules:
    scope_filters(rule)
    rule["scope"] = list(rule["scope"])
render(input_file.parent, dict(classes=classes, rules=rules), inputs["paths"], kotlin_app=True)
