"""Archive metadata shared by module and app.kt staging."""
from pathlib import Path
import fnmatch, os, re, subprocess, sys, zipfile

rules = []
services = {}
origins = {}
refusals = []
classes = {}

def refuse(source, problem, remedy):
    line = f'{source}: {problem}. {remedy}.'
    refusals.append(line if line.isprintable() else repr(line))

# A rule consists of an optional condition and a class specification. The builder
# replaces the classes of both with the names that they match in the library's scope.
modifier = r'(?:allow(?:optimization|obfuscation|shrinking|accessmodification|repackage)|includecode|includedescriptorclasses)'
keep = r'-keep(?:names|classmembers|classmembernames|classeswithmembers|classeswithmembernames)?'
# A Dalvik name can hold a hyphen, as in the $-CC that desugaring adds.
pattern = r'[\w$.*?<>-]+'
kind = rf'(?:!?@{pattern}\s+|!?(?:public|final|abstract|synthetic)\s+)*!?(?:class|interface|@interface|enum)\s+'
names = rf'!?{pattern}(?:\s*,\s*!?{pattern})*(?:\s+(?:extends|implements)\s+(?:@{pattern}\s+)?{pattern})?\s*'
spec = names + r'(?:\{[\w$.*?<>@!,;()\[\]\s%-]*\})?'
class_rule = re.compile(rf'((?:{keep}|-if)(?:\s*,\s*{modifier})*\s+{kind})({spec})')

# These permit R8 to change more, adapt resources and strings to new names, or do nothing in R8.
# An @ in one of them must start an annotation: R8 reads a file for any other.
specific = r'-(?:assume[a-z]+|identifiernamestring|alwaysinline|maximumremovedandroidloglevel)\s'
spare = re.compile(rf'{specific}(?:\s*\d+\s)?\s*{kind}{names}(?:\{{[^{{}}]*\}})?|-(?:' + '|'.join((
    r'maximumremovedandroidloglevel\s+\d+',
    r'(?:keeppackagenames|adaptresourcefilenames|adaptresourcefilecontents|adaptclassstrings)(?![\w-])[\w\s$.,*?!/<>-]*',
    r'optimizations\s[\w\s,*!/]+', r'optimizationpasses\s+\d+', r'renamesourcefileattribute(?:\s+\w+)?',
    r'(?:repackageclasses|flattenpackagehierarchy)(?:\s+(?:[\w$.-]+|\'[\w$.-]*\'|"[\w$.-]*"))?',
    'allowaccessmodification|overloadaggressively|mergeinterfacesaggressively|keepparameternames|verbose',
    'dontpreverify|dontusemixedcaseclassnames|dontskipnonpubliclibraryclass(?:es|members)')) + ')', re.S)

annotations = [f'Runtime{v}isible{on}Annotations' for v in ('V', 'Inv') for on in ('', 'Parameter', 'Type')]
# The two lists hold every attribute of a class file (JVMS 4.7) except SourceFile and
# LineNumberTable. R8 writes the same lines and file names without those when it renames nothing.
attributes = ['Signature', 'InnerClasses', 'EnclosingMethod', 'Exceptions', 'MethodParameters', 'AnnotationDefault', *annotations,
              'PermittedSubclasses', 'Record', 'NestHost', 'NestMembers', 'Deprecated', 'Synthetic', 'BootstrapMethods',
              'ConstantValue', 'Code', 'Module', 'ModulePackages', 'ModuleMainClass']
other_attributes = ['SourceDebugExtension', 'LocalVariableTable', 'LocalVariableTypeTable', 'StackMapTable']

def attribute(name):
    """The attributes that a name or a pattern selects, or None if a library cannot keep one of them."""
    if name in ('*Annotation*', *attributes):
        return name
    return None if fnmatch.filter(other_attributes, name) else ','.join(fnmatch.filter(attributes, name))

def consumer(source, data):
    try:
        lines = data.decode('utf-8-sig').splitlines()
    except UnicodeError:
        refuse(source, 'invalid consumer rules', 'Supply UTF-8 text')
        return [], []
    text = '\n'.join(line.partition('#')[0] for line in lines)
    result = []
    omitted = []
    condition = None
    # R8 accepts multiple options per line. Never pass an unparsed option or
    # an @file include to the compiler, including after a closing brace.
    # It reads a hyphen after a part of a name, or after another hyphen there, as more of that name.
    part = r'(?:[^{}-]|(?<=[\w$*?>.-])-)*'
    for match in re.finditer(rf'{specific}{part}(?:\{{[^{{}}]*\}})?|-?(?:[^-]|(?<=[\w$*?>.-])-)+|-', text):
        rule = match[0].strip()
        if not rule:
            continue
        number = text.count('\n', 0, match.start() + match[0].index(rule)) + 1
        line = f'{source}:{number}'
        valid = class_rule.fullmatch(rule)
        if valid and (not condition or rule.startswith('-keep')):
            if rule.startswith('-if'):
                condition = valid.groups()
                origin = line
            else:
                result.append((*valid.groups(), condition, number))
                condition = None
            continue
        if not condition and spare.fullmatch(rule):
            # An assumption reaches subclasses and superclasses outside the library, too.
            omitted.append(line + ' ' + rule.split()[0])
            continue
        filters = re.fullmatch(r'(-dont(?:warn|note))(?:\s+([\w$.*?-]+(?:\s*,\s*[\w$.*?-]+)*))?', rule)
        kept = re.fullmatch(r'-keepattributes\s+([\w*]+(?:\s*,\s*[\w*]+)*)', rule)
        kept = kept and {name: attribute(name) for name in re.findall(r'[\w*]+', kept[1])}
        if not condition and filters:
            # These filters name missing types, which have no program class owner. An entry that
            # names nothing stands for the classes of the library, which are known at the end.
            entries = re.split(r'\s*,\s*', filters[2] or '')
            named = [name for name in entries if re.search(r'[\w$]', name)]
            if named:
                result.append((filters[1] + ' ' + ','.join(named), '', None, number))
            if len(named) < len(entries):
                result.append((filters[1], '', None, number))
        elif not condition and kept and None not in kept.values():
            names = ','.join(filter(None, kept.values()))
            if 'EnclosingMethod' in names and 'InnerClasses' not in names:
                # R8 needs both. Libraries count on Android's default rules for the second one.
                names += ',InnerClasses'
            if names:
                result.append(('-keepattributes ' + names, '', None, number))
            if '' in kept.values():
                idle = [name for name in kept if not kept[name]]
                omitted.append(f"{line} -keepattributes {','.join(idle)}")
        else:
            unsupported = ','.join(name for name in kept or () if kept[name] is None)
            refuse(line, f'unsupported consumer rule {rule.split()[0]} {unsupported}'.rstrip(), 'Remove it or use a library-scoped keep rule')
            condition = None
            for i, extra in enumerate(rule.splitlines()[1:], 1):
                if extra.lstrip().startswith('@'):
                    refuse(f'{source}:{number + i}',
                           'unsupported consumer rule ' + extra.strip(), 'Remove the file include')
    if condition:
        refuse(origin, 'unpaired -if', 'Follow it with a keep rule')
    return result, omitted

def read_text(z, entry):
    """The bytes of an entry that this script parses.

    A small archive can hold a very large entry and declare a false size for it. A refusal ends the
    reading of the archive, as damaged data does.
    """
    limit = 1 << 20
    if entry.file_size > limit:
        raise ValueError(f'{entry.filename} is {entry.file_size} bytes, more than the limit of 1 MiB')
    # Some versions of zipfile unpack data of other methods whole, whatever the limit of the read.
    if entry.compress_type not in (zipfile.ZIP_STORED, zipfile.ZIP_DEFLATED):
        raise ValueError(f'{entry.filename} has the compression method {entry.compress_type}, which Java cannot read')
    with z.open(entry) as f:
        # Without a limit, zipfile unpacks all the data before it compares the size.
        return f.read(limit)

rule_dirs = ('META-INF/proguard/', 'META-INF/com.android.tools/')
service_dir = 'META-INF/services/'
binary = re.compile(r'[a-zA-Z_$][\w$]*(?:\.[a-zA-Z_$][\w$]*)*')

def add_rules(source, data, jars):
    directives, omitted = consumer(source, data)
    if directives or omitted:
        rules.append(dict(source=source, scope=jars, directives=directives, omitted=omitted))

def targeted_rule(source, name):
    number = r'(\d+(?:\.\d+)*)'
    tag = re.fullmatch(rf'r8(?:-from-{number})?(?:-upto-{number})?', name)
    if not tag:
        if name.startswith('r8'):
            refuse(source, 'invalid R8 version folder', 'Name it r8, r8-from-<version> or r8-upto-<version>')
        return False
    if name == 'r8':
        return True
    if not version:
        jar = Path(os.environ.get('R8_JAR') or '/Applications/Android Studio.app/Contents/plugins/android/lib/r8.jar')
        if not jar.is_file():
            default = 'Library/Android/sdk' if sys.platform == 'darwin' else 'Android/Sdk'
            sdk = os.environ.get('ANDROID_HOME') or os.environ.get('ANDROID_SDK_ROOT')
            jar = Path(sdk or Path.home() / default) / 'cmdline-tools/latest/lib/r8.jar'
        found = None
        if jar.is_file():
            try:
                tool = subprocess.run(['java', '-cp', jar, 'com.android.tools.r8.R8', '--version'], capture_output=True)
                found = re.search(rb'R8 (\d+\.\d+\.\d+)', tool.stdout)
            except OSError:
                pass
            if not found:
                refuse(str(jar), 'cannot read the version of R8', 'Install a JDK or set R8_JAR to a valid R8')
        # Without R8 nothing shrinks. Every command then reads the rules for the newest one.
        version.extend(map(int, found[1].split(b'.')) if found else [float('inf')])
    low, high = tag.groups()
    return ((not low or version >= list(map(int, low.split('.'))))
            and (not high or version < list(map(int, high.split('.')))))

version = []
def metadata(z, source, jars):
    legacy = []
    targeted = []
    for e in z.infolist():
        n = e.filename
        if e.is_dir():
            continue
        if n.startswith(rule_dirs):
            if n.startswith(rule_dirs[0]):
                legacy.append(e)
            elif targeted_rule(source + '!/' + n, n.split('/')[2]):
                targeted.append(e)
        if n.startswith(service_dir):
            interface = n[len(service_dir):]
            member = source + '!/' + n
            if not binary.fullmatch(interface):
                refuse(member, 'invalid service name', 'Use a Java binary name')
                continue
            try:
                lines = read_text(z, e).decode().splitlines()
            except UnicodeError:
                refuse(member, 'invalid service descriptor', 'Supply UTF-8 text')
                continue
            for i, line in enumerate(lines, 1):
                name = line.partition('#')[0].strip()
                if not name:
                    continue
                if not binary.fullmatch(name):
                    refuse(f'{member}:{i}', 'invalid provider name', 'Use a Java binary name')
                else:
                    services.setdefault(interface, []).append(name)
                    origins[interface] = member
                    origins[name] = member
    for entry in targeted or legacy:
        add_rules(source + '!/' + entry.filename, read_text(z, entry), jars)

def scope_filters(rule):
    # R8 also takes the class that refers to a missing one. The rest of the app still reports its own.
    # It reads a hyphen right after the option as the next option, so no such class can be named here.
    own = ','.join(sorted({name for digest in rule['scope'].values() for name in classes[digest] if name[0] != '-'}))
    for i, (head, *_, line) in reversed(list(enumerate(rule['directives']))):
        if head in ('-dontwarn', '-dontnote'):
            if own:
                rule['directives'][i] = (head + ' ' + own, '', None, line)
            else:
                del rule['directives'][i]
                rule['omitted'].append(f"{rule['source']}:{line} {head}")
