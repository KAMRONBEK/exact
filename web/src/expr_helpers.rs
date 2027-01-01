//! JavaScript helpers selected by the expressions that reach them.
use super::{function, Checked, Disposition, Plan, Stdlib, Value};

macro_rules! range_source {
    ($args:literal, $limit:literal, $body:literal) => {
        concat!(
            "const $range=",
            $args,
            "=>{if(!(n>=0&&n%1===0))throw Error('RangeCount');",
            $limit,
            $body,
            "};",
        )
    };
    ($mapped:expr, $limit:literal) => {
        if $mapped {
            range_source!(
                "(n,f=i=>i)",
                $limit,
                "const a=Array(n);for(let i=0;i<n;i++)a[i]=f(i,i);return a"
            )
        } else {
            range_source!("n", $limit, "return Array.from({length:n},(_,i)=>i)")
        }
    };
}

fn range_source(mapped: bool, limited: bool) -> &'static str {
    if limited {
        range_source!(mapped, "if(n>$rangeLimit)throw Error('IterationLimit');")
    } else {
        range_source!(mapped, "")
    }
}

// Ordinary lists start at depth zero. A page joins an existing list one level down.
macro_rules! measure_value {
    () => {
        concat!(
            "function measure(v,depth){if(depth>maxDepth)throw Error('ValueTooDeep');",
            "if(++nodes>maxNodes)throw Error('ValueTooLarge');",
            "if(Array.isArray(v)){for(const part of v)measure(part,depth+1);return}",
            "if(typeof v!=='string')return;if(bytes+v.length>maxBytes)throw Error('ValueTooLarge');",
            "if(/^[\\x00-\\x7f]*$/.test(v))bytes+=v.length;",
            "else for(const c of v){const n=c.codePointAt(0);bytes+=n<128?1:n<2048?2:n<65536?3:4;",
            "if(bytes>maxBytes)throw Error('ValueTooLarge')}}"
        )
    };
}

// Declaration order is also the order of definitions in the published script.
macro_rules! helpers {
    ($($name:ident => $source:expr,)+) => {
        #[derive(Clone, Copy)]
        pub(crate) enum Helper {
            $($name,)+
        }

        impl Helper {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$name,)+];

            pub(crate) fn source(self) -> &'static str {
                match self {
                    $(Self::$name => $source,)+
                }
            }
        }
    };
}

helpers! {
    Equal => "const equal=(a,b)=>a===b||(Array.isArray(a)&&Array.isArray(b)&&a.length===b.length&&a.every((v,i)=>equal(v,b[i])));",
    RouteCall => concat!(
        "function $routeCall(move,op,router,arg,decode){",
        "try{return move(op,router,arg,decode?.(arg))}",
        // The router matches a path before commit checks its syntax. Without a fallback,
        // a path that starts with two slashes misses the table.
        "catch(error){if(error.reason==='Syntax'&&arg.startsWith('//'))",
        "error={reason:'UnknownRoute',detail:arg.split(/[?#]/,1)[0],fix:'open a URL the app declares'};",
        "if(error.reason!=='UnknownRoute')throw error;console.error(error);return router}}",
    ),
    DeriveWork => "const $wd=(i,d=$work.derives)=>d[i]=(d[i]||0)+1;",
    CountScalars => "const $scalars=s=>{let n=0;for(const c of s)n++;return n};",
    // Unicode's grapheme boundaries are the same in every locale.
    Clusters => "const $clusters=new Intl.Segmenter('en');",
    FirstGraphemes => concat!(
        "const $graphemes=(s,n)=>{n=Math.trunc(n);let i=0;",
        "for(const c of $clusters.segment(s))if(!(i++<n))return s.slice(0,c.index);return s};",
    ),
    Locale => include_str!("canonical-locale.js"),
    Graphemes => "const $segments=s=>Array.from($clusters.segment(s),c=>[c.segment,c.index]);",
    // A page holds well-formed text, so removing a mark never joins two surrogate halves.
    FoldLatinAccents => "const $foldLatinAccents=s=>s.normalize('NFD').replace(/(\\p{Script=Latin})\\p{Mn}+/gu,'$1').normalize();",
    FoldAccents => "const $foldAccents=s=>s.replace(/[^\\uac00-\\ud7a3]+/g,p=>p.normalize('NFD').replace(/\\p{Mn}/gu,''));",
    Slice => "const $slice=(v,a,b)=>typeof v=='string'?v.slice(a,b).toWellFormed():v.slice(a,b);",
    Number => "const $num=s=>{s=s.trim();if(!/^[+-]?(\\d+\\.?\\d*|\\.\\d+)([eE][+-]?\\d+)?$/.test(s))return null;const n=+s;return isFinite(n)&&(n||!/[1-9]/.test(s.split(/e/i)[0]))?n:null};",
    Parsed => include_str!("number-rows.js"),
    MsunNotice => "/* Copyright (C) 1993 by Sun Microsystems, Inc. All rights reserved. Developed at SunPro / SunSoft, a Sun Microsystems, Inc. business. Permission to use, copy, modify, and distribute this software is freely granted, provided that this notice is preserved. */",
    High => include_str!("math-high.js"),
    ExpKernel => include_str!("exp-kernel.js"),
    Cbrt => include_str!("cbrt.js"),
    Atan2 => include_str!("atan2.js"),
    Exp => include_str!("exp.js"),
    Log => include_str!("log.js"),
    Pow => include_str!("pow.js"),
    Trig => include_str!("trig.js"),
    Sin => concat!(
        "function $sin(x){const {H,kS,kC,red}=$trig,h=H(x);",
        "if(h<=0x3fe921fb)return h<0x3e500000?x:kS(x,0,0);",
        "if(h>=0x7ff00000)return NaN;",
        "const[n,a,b]=red(x,h),v=n&1?kC(a,b):kS(a,b,1);return n&2?-v:v}"
    ),
    Cos => concat!(
        "function $cos(x){const {H,kS,kC,red}=$trig,h=H(x);",
        "if(h<=0x3fe921fb)return h<0x3e46a09e?1:kC(x,0);",
        "if(h>=0x7ff00000)return NaN;",
        "const[n,a,b]=red(x,h),v=n&1?-kS(a,b,1):kC(a,b);return n&2?-v:v}"
    ),
    Fixed => "const $fixed=(n,d)=>isFinite(n)?n.toFixed(d):'';",
    // A count past 2**53 prints every digit of its exact value.
    Units => concat!(
        "const $units=(n,d)=>{if(!Number.isInteger(n))return'';",
        "const s=BigInt(n<0?-n:n).toString().padStart(d+1,'0'),i=s.length-d;",
        "return(n<0?'-':'')+s.slice(0,i)+(d?'.'+s.slice(i):'')};",
    ),
    Decimal => concat!(
        "const $group=Intl.NumberFormat('en-US').format;",
        "const $decimal=n=>Number.isFinite(n)?$group(n):'';",
    ),
    // Style and currency or digit count are literals, so each page bounds its own cache.
    Styled => concat!(
        "const $formats=Object.create(null);",
        "const $styled=(n,s,c)=>Number.isFinite(n)?($formats[s+c]??=Intl.NumberFormat('en-US',",
        "s==='compact'?{notation:s,roundingMode:'trunc',signDisplay:'negative'}:",
        "s==='currency'?{style:s,currency:c}:",
        // An omitted percent precision is the empty string, which converts to zero.
        "{style:s,minimumFractionDigits:+c,maximumFractionDigits:+c}).format)(n):'';",
    ),
    Range => range_source(false, false),
    RangeLimit => range_source(false, true),
    // Short lists and infrequent probes cost less to scan than to hash.
    Membership => concat!(
        "function $membership(a){let n=0,s;",
        "return x=>a.length<64||n++<16?a.includes(x):(s??=new Set(a)).has(x)}"
    ),
    // A development page stops where the native hosts stop. It counts each outermost
    // list call with what its callback does, so it never stops at work that they accept.
    ListSteps => include_str!("list-steps.js"),
    // A component call appends its step to the parent's key, a JSON array. The first step has no comma.
    UseKey => "function $uk(k,u){return(k?.length>2?k.slice(0,-1)+',':'[')+'[\"u\",'+u+']]'}",
    RecordUpdate => "function $ru(b,n,...p){const r=b.slice(0,n);for(let i=0;i<p.length;i+=2)r[p[i]]=p[i+1];return r}",
    // Each takes the counter of its turn, charges the steps of one list call and answers as the call does.
    // The comparison cannot refuse or spend steps. Charge even the rows after the match.
    ActionFind => "function $af(s,a,f){s(a.length);for(let i=0;i<a.length;i++)if(f(a[i],i))return a[i]}",
    // -1 requests the last match. A field requests the first projected value,
    // but its map still costs one step per match after all predicates finish.
    CountedLookup => concat!(
        "function $pick(s,a,k,g){let at=-1,n=0;for(let i=0;i<a.length;i++){s(1);",
        "if(g(a[i],i)){if(!n||k<0)at=i;n++}}if(!n)return null;",
        "if(k<0)return a[at]??null;s(n);return a[at][k]??null}"
    ),
    CountedRange => "function $cr(s,a){if(Number.isInteger(a)&&a>=0)s(a);return $range(a)}",
    CountedJoin => "function $cj(s,a,b,l){s(a.length);return $checkedJoin(a,b,l)}",
    CountedSum => "function $cm(s,a){s(a.length);return a.reduce((t,x)=>t+x,0)}",
    CountedConcat => "function $cc(s,a,b){s(a.length+b.length);return a.concat(b)}",
    CountedFlat => "function $cf(s,a){s(a.length);for(const x of a)s(x.length);return a.flat()}",
    CountedSplit => "function $cp(s,a,b,l){const p=a.split(b,l);s(p.length);return p.map(x=>x.toWellFormed())}",
    CountedGraphemes => "function $cg(s,a){const p=$segments(a);s(p.length);return p}",
    CountedSlice => concat!(
        "function $cs(s,a,b,c){if(typeof a==='string')return a.slice(b,c).toWellFormed();",
        "const i=n=>{n=Math.trunc(n)||0;return n<0?Math.max(a.length+n,0):Math.min(n,a.length)};",
        "s(Math.max(0,i(c)-i(b)));return a.slice(b,c)}"
    ),
    CountedIncludes => concat!(
        "function $ci(s,a,b){if(typeof a==='string')return a.includes(b);",
        "for(const x of a){s(1);if(x===b||x!==x&&b!==b)return true}return false}"
    ),
    CountedIndexOf => concat!(
        "function $cx(s,a,b){if(typeof a==='string')return a.indexOf(b);",
        "for(let i=0;i<a.length;i++){s(1);if(a[i]===b)return i}return -1}"
    ),
    ListBudget => "function $budget(left){return n=>{if((left-=n)<0)throw Error('IterationLimit')}}",
    ListMap => concat!(
        "function $map(step,items,filter,fn){const kept=[];",
        "for(let i=0;i<items.length;i++){step(1);const v=fn(items[i],i);",
        "if(!filter||v)kept.push(filter?items[i]:v)}return kept}"
    ),
    // Adding a day to a positive remainder can round a fractional offset up to the next minute.
    Time => "const $time=(t,o,s)=>{const w=Math.trunc(t)+o*6e4;if(!(Math.abs(o)<=1080&&w>=-621355968e5&&w<=253402300799999))return'';const m=(w%864e5+(w<0?864e5:0))%864e5/6e4|0,h=m/60|0,d=h%12||12;return(s=='2-digit'&&d<10?'0':'')+d+':'+String(m%60).padStart(2,'0')+(h<12?' AM':' PM')};",
    Sort => "const $sort=(a,k,d)=>{const c=(x,y)=>(x=x!==x?0:x,y=y!==y?0:y,x<y?-1:x>y?1:0);return a.map((_,i)=>i).sort((i,j)=>d?c(k[j],k[i]):c(k[i],k[j])).map(i=>a[i])};",
    EscapeHtml => concat!(
        r#"const $entities={'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'};"#,
        "const $escapeHtml=s=>{if(s.length*6>$htmlLimit){",
        "let bytes=0;for(const c of s){const n=c.codePointAt(0);",
        "bytes+=$entities[c]?.length??(n<128?1:n<2048?2:n<65536?3:4);",
        "if(bytes>$htmlLimit)throw Error('StringTooLong')}}",
        r#"return s.replace(/[&<>"']/g,c=>$entities[c])};"#,
    ),
    StringExtent => concat_limit(),
    CheckedConcat => "const $concat=(a,b,limit)=>{if(!$fits(a,b,limit))throw Error('StringTooLong');return a+b};",
    CheckedText => "const $checkedText=(v,limit)=>{if(!$fits(v,'',limit))throw Error('StringTooLong');return v};",
    CheckedJoin => concat!(
        "function $checkedJoin(items,sep,limit){if(!items.length)return '';",
        "const gaps=items.length-1,size=s=>{let n=0;for(const c of s){const v=c.codePointAt(0);n+=v<128?1:v<2048?2:v<65536?3:4}return n};",
        "let n=gaps*sep.length;for(const s of items)n+=String(s).length;",
        "if(n*3>limit){if(n>limit)throw Error('StringTooLong');n=gaps*size(sep);",
        "for(const s of items){n+=size(String(s));if(n>limit)throw Error('StringTooLong')}}return items.join(sep)};"
    ),
    CheckedList => concat!(
        "function $checkedList(value,maxBytes,maxNodes,maxDepth){let bytes=0,nodes=0;",
        measure_value!(),
        "measure(value,0);return value};"
    ),
    InvalidLength => concat!(
        "function $invalidLength(p){const e=Error('Invalid '+p+'. Bind a number or choose literal lengths');",
        "let handled=false;e.handleLength=()=>{handled=true};",
        "queueMicrotask(()=>{if(!handled)reportError(e)});throw e;}"
    ),
    Finite => include_str!("finite.js"),
    FiniteParts => include_str!("finite-parts.js"),
    Data => include_str!("dataset.js"),
    Custom => include_str!("custom-properties.js"),
    UtcOffsetAt => include_str!("utc-offset-at.js"),
    TimestampAt => include_str!("timestamp-at.js"),
    NamedTimestampAt => "const $namedTimestampAt=(d,t,z)=>$timestampAt(d,t,z,$namedOffset);",
    ZoneNames => r"function $namedOffset(ms,z){return /^[a-z0-9_+\/-]+$/i.test(z)&&$zones.has(z.toLowerCase())?$utcOffsetAt(ms,z):null}",
    PressRole => concat!(
        "function $pressRole(role,index){",
        r"const r=(role||'').split(/[ \t\n\r\f]+/).find(t=>$knownRole.test(t))?.toLowerCase();",
        "const a={role,'data-exact-press':r==='link'?'link':''};",
        "if(index)a.tabindex=$tabStop.test(r)?0:null;return a}",
    ),
    CalendarAdd => include_str!("calendar-add.js"),
    CalendarDiff => include_str!("calendar-diff.js"),
    Shortcut => include_str!("format-shortcut.js"),
    Date => include_str!("format-date.js"),
    DateRange => include_str!("format-date-range.js"),
    Weekday => concat!(
        "function $weekday(v,o,s){const key=$date(v,o,'iso');if(!key)return '';",
        "const name=['Sunday','Monday','Tuesday','Wednesday','Thursday','Friday','Saturday'][new Date(key).getUTCDay()];",
        "return s==='weekday'?name:s==='weekday-short'?name.slice(0,3):name[0]}",
    ),
    Month => "if(style==='month')return month;if(style==='month-short')return month.slice(0,3);",
    FullDate => "if(style==='full')return ['Sunday','Monday','Tuesday','Wednesday','Thursday','Friday','Saturday'][d.getUTCDay()]+', '+month+' '+d.getUTCDate()+', '+year;",
    // `formats::table` prints this one.
    Names => "",
    DateName => concat!(
        "function $dateName(v,o,s,l){const key=$date(v,o,'iso');if(!key)return '';",
        "const d=new Date(key);return $names[l][s][s[0]==='m'?d.getUTCMonth():d.getUTCDay()]}",
    ),
    Fill => include_str!("local-fill.js"),
    LocalDate => concat!(
        "function $localDate(v,o,s,l){const key=$date(v,o,'iso'),all=$names[l],[form,...names]=all[s];",
        "return key&&$fill(all,form,names,Date.parse(key))}",
    ),
    LocalRange => concat!(
        "function $localRange(a,b,s,l){const from=$date(a,0,'iso'),to=$date(b,0,'iso');if(!from||!to)return '';",
        "const same=n=>from.slice(0,n)===to.slice(0,n),all=$names[l],[form,...names]=all[s];",
        "const pair=!same(10)&&all.ranges[s][same(7)?0:same(4)?1:2]||['',form];",
        "return pair.map((form,i)=>$fill(all,form,names,Date.parse(i?to:from))).join('')}",
    ),
    LocalTime => concat!(
        "const $wall=(t,o)=>{const w=Math.trunc(t)+o*6e4;",
        "return Math.abs(o)<=1080&&w>=-621355968e5&&w<=253402300799999?Math.floor(w):NaN};",
        "function $localTime(t,o,s,l){const w=$wall(t,o),all=$names[l],[form,...periods]=all.times[s];",
        "return w===w?$fill(all,form,[],w,periods):''}",
    ),
    LocalDay => include_str!("local-day.js"),
    LocalNumber => include_str!("local-number.js"),
    Bytes => include_str!("file-size.js"),
    FileSize => concat!(
        "const $fileSize=n=>$bytes(n,(x,i)=>$decimal(x)+' '+",
        "(i?' KMGTP'[i]+'B':Math.abs(x)===1?'byte':'bytes'));",
    ),
    // A fraction takes the first form of its unit, a whole number that of its plural category.
    LocalForm => concat!(
        "const $localForm=(x,letters,[other,words],l)=>{const n=Math.abs(x);",
        "return (words?.[n%1?'':letters[n<200?n:100+n%100]]??other).replace('{#}',()=>$localNumber(x,'decimal','',l))};",
    ),
    LocalFileSize => "const $localFileSize=(n,l)=>$bytes(n,(x,i)=>$localForm(x,$names[l].file[0],$names[l].file[i+1],l));",
    Elapsed => include_str!("duration.js"),
    Duration => concat!(
        "const $duration=(ms,style,units)=>$elapsed(ms,units,(parts,minus)=>(minus?'-':'')+parts.map(([n,i])=>",
        "$decimal(n)+' '+(style==='long'?['hour','minute','second'][i]+(n===1?'':'s'):",
        "['hr','min','sec'][i])).join(style==='long'?', ':' '));",
    ),
    LocalDuration => include_str!("local-duration.js"),
    Relative => include_str!("relative-time.js"),
    RelativeTime => concat!(
        "const $relativeTime=(ms,unit)=>$relative(ms,unit,(n,i,name,past)=>{if(!n)return 'now';",
        "const text=$decimal(n)+' '+(n===1?name.slice(0,-1):name);",
        "return past?text+' ago':'in '+text});",
    ),
    LocalRelativeTime => concat!(
        "const $localRelativeTime=(ms,unit,l)=>$relative(ms,unit,(n,i,name,past)=>{",
        "const [letters,now,...forms]=$names[l].relative;",
        "return $localForm(n,letters,n?forms[i+(past?6:0)]:now,l)});",
    ),
    Day => include_str!("format-day.js"),
    SelectIds => include_str!("select-ids.js"),
    SlotGroup => include_str!("derive-slots.js"),
    ResourceField => "function $rf(i,j){return resources[i].value?.[j]}",
}

impl Helper {
    pub(crate) fn published(self) -> std::borrow::Cow<'static, str> {
        use Helper::*;
        match self {
            SlotGroup | Trig | High | ExpKernel | Cbrt | Atan2 | Exp | Log | Pow => {
                crate::events::compact_script(self.source()).into()
            }
            StringExtent => self
                .source()
                .replace("MAX_STRING", &exact_plan::strings::MAX_STRING.to_string())
                .into(),
            _ => self.source().into(),
        }
    }

    pub(crate) const fn measure_value() -> &'static str {
        measure_value!()
    }

    pub(crate) fn require(self, plan: &Plan) {
        let bits = &plan.facts.expr_helpers;
        bits.set(bits.get().with(self));
    }

    pub(crate) fn needed(self, plan: &Plan) -> bool {
        plan.facts.expr_helpers.get().has(self)
    }
}

/// The printed form of a call, given the arguments the build knows.
pub(crate) fn call_form(
    f: Stdlib,
    known: impl Fn(usize) -> Option<Value>,
) -> (Disposition, Option<Helper>) {
    use Helper::*;
    let is_text = |i: usize, text: &str| known(i).is_some_and(|v| v.as_str() == Some(text));
    // A day key is the same in every language.
    if f.localized()
        && !is_text(f.arity() - 1, "")
        && !(f == Stdlib::FormatDate && is_text(2, "iso"))
    {
        let style = known(2);
        let style = style.as_ref().and_then(Value::as_str).unwrap_or_default();
        let (form, helper) = match f {
            Stdlib::FormatDate if crate::formats::standalone(style) => {
                ("$dateName({0},{1},{2},{3})", DateName)
            }
            Stdlib::FormatDate => ("$localDate({0},{1},{2},{3})", LocalDate),
            Stdlib::FormatDateRange => ("$localRange({0},{1},{2},{3})", LocalRange),
            Stdlib::FormatTime => ("$localTime({0},{1},{2},{3})", LocalTime),
            Stdlib::FormatDay => ("$localDay({0},{1},{2},{3},{4})", LocalDay),
            Stdlib::FormatDuration => ("$localDuration({0},{1},{2},{3})", LocalDuration),
            Stdlib::RelativeTime => ("$localRelativeTime({0},{1},{2})", LocalRelativeTime),
            Stdlib::FormatNumber if is_text(1, "file") => {
                ("$localFileSize({0},{3})", LocalFileSize)
            }
            _ => ("$localNumber({0},{1},{2},{3})", LocalNumber),
        };
        return (Disposition::Lowered(form), Some(helper));
    }
    if f == Stdlib::FormatDate {
        if is_text(2, "month") || is_text(2, "month-short") {
            return (function(f), Some(Month));
        }
        if is_text(2, "full") {
            return (function(f), Some(FullDate));
        }
        if known(2).is_some_and(|v| v.as_str().is_some_and(|s| s.starts_with("weekday"))) {
            return (Disposition::Lowered("$weekday({0},{1},{2})"), Some(Weekday));
        }
    }
    if f == Stdlib::FormatNumber && is_text(1, "file") {
        return (Disposition::Lowered("$fileSize({0})"), Some(FileSize));
    }
    if f == Stdlib::FormatNumber && !(is_text(1, "decimal") && is_text(2, "")) {
        return (Disposition::Lowered("$styled({0},{1},{2})"), Some(Styled));
    }
    // The compiler fills in the largest double for an end the call omits.
    if f == Stdlib::Slice && known(2) == Some(Value::Number(f64::MAX)) {
        return (Disposition::Lowered("$slice({0},{1})"), Some(Slice));
    }
    if matches!(f, Stdlib::UtcOffsetAt | Stdlib::TimestampAt) {
        let reverse = f == Stdlib::TimestampAt;
        let Some(zone) = known(f.arity() - 1) else {
            return if reverse {
                (
                    Disposition::Lowered("$namedTimestampAt({0},{1},{2})"),
                    Some(NamedTimestampAt),
                )
            } else {
                (
                    Disposition::Lowered("$namedOffset({0},{1})"),
                    Some(ZoneNames),
                )
            };
        };
        let names = contract_lower::formats::TZ_NAMES;
        if !zone
            .as_str()
            .is_some_and(|z| names.iter().any(|name| name.eq_ignore_ascii_case(z)))
        {
            let form = if reverse {
                "({0},{1},null)"
            } else {
                "({0},null)"
            };
            return (Disposition::Lowered(form), None);
        }
    }
    let helper = match f {
        Stdlib::Cbrt => Some(Cbrt),
        Stdlib::Atan2 => Some(Atan2),
        Stdlib::Exp => Some(Exp),
        Stdlib::Log => Some(Log),
        Stdlib::Pow => Some(Pow),
        Stdlib::Sin => Some(Sin),
        Stdlib::Cos => Some(Cos),
        Stdlib::Slice => Some(Slice),
        Stdlib::FirstGraphemes => Some(FirstGraphemes),
        Stdlib::CanonicalLocale => Some(Locale),
        Stdlib::FoldLatinAccents => Some(FoldLatinAccents),
        Stdlib::FoldAccents => Some(FoldAccents),
        Stdlib::Graphemes => Some(Graphemes),
        Stdlib::ParseNumber => Some(Number),
        Stdlib::ToFixed => Some(Fixed),
        Stdlib::FormatDecimal => Some(Units),
        Stdlib::FormatNumber => Some(Decimal),
        Stdlib::Range => Some(Range),
        Stdlib::CalendarAdd => Some(CalendarAdd),
        Stdlib::CalendarDiff => Some(CalendarDiff),
        Stdlib::FormatTime => Some(Time),
        Stdlib::UtcOffsetAt => Some(UtcOffsetAt),
        Stdlib::TimestampAt => Some(TimestampAt),
        Stdlib::FormatDate => Some(Date),
        Stdlib::FormatShortcut if known(0).is_some() => None,
        Stdlib::FormatShortcut => Some(Shortcut),
        Stdlib::FormatDateRange => Some(DateRange),
        Stdlib::FormatDay => Some(Day),
        Stdlib::FormatDuration => Some(Duration),
        Stdlib::RelativeTime => Some(RelativeTime),
        Stdlib::SortBy => Some(Sort),
        Stdlib::EscapeHtml => Some(EscapeHtml),
        _ => None,
    };
    (function(f), helper)
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Helpers {
    bits: u128,
    mapped: bool,
    uncounted: bool,
}

impl Helpers {
    pub(crate) fn with(mut self, helper: Helper) -> Self {
        use Helper::*;
        self.bits |= 1 << helper as u32;
        match helper {
            Sin | Cos => self.with(Trig),
            FirstGraphemes | Graphemes => self.with(Clusters),
            Trig => self.with(MsunNotice),
            Atan2 | Log => self.with(MsunNotice).with(High),
            Exp | Pow => self.with(High).with(ExpKernel),
            Parsed => self.with(Number),
            CheckedConcat | CheckedText => self.with(StringExtent),
            CountedRange => self.with(Range),
            CountedJoin => self.with(CheckedJoin),
            CountedGraphemes => self.with(Graphemes),
            Day => self.with(Date).with(Time),
            ZoneNames | TimestampAt => self.with(UtcOffsetAt),
            NamedTimestampAt => self.with(TimestampAt).with(ZoneNames),
            Weekday | Month | FullDate | DateRange => self.with(Date),
            DateName => self.with(Date).with(Names),
            Fill | LocalNumber => self.with(Names),
            LocalDate | LocalRange => self.with(Date).with(Fill),
            LocalTime => self.with(Fill),
            LocalDay => self.with(LocalTime),
            FileSize => self.with(Bytes).with(Decimal),
            Duration => self.with(Elapsed).with(Decimal),
            LocalDuration => self.with(Elapsed).with(LocalForm),
            RelativeTime => self.with(Relative).with(Decimal),
            LocalRelativeTime => self.with(Relative).with(LocalForm),
            LocalForm => self.with(LocalNumber),
            LocalFileSize => self.with(Bytes).with(LocalForm),
            _ => self,
        }
    }

    pub(crate) fn with_mapped_range(mut self) -> Self {
        self.mapped = true;
        self.with(Helper::Range)
    }

    pub(crate) fn with_uncounted_steps(mut self) -> Self {
        self.uncounted = true;
        self.with(Helper::ListSteps)
    }

    pub(crate) fn has(self, helper: Helper) -> bool {
        self.bits & (1 << helper as u32) != 0
    }

    pub(crate) fn union(self, other: Self) -> Self {
        Self {
            bits: self.bits | other.bits,
            mapped: self.mapped || other.mapped,
            uncounted: self.uncounted || other.uncounted,
        }
    }

    pub(crate) fn definitions(
        self,
        plan: &Plan,
        development: bool,
        has_equality: bool,
    ) -> Checked<String> {
        use Helper::*;
        let mut definitions = String::new();
        for &helper in Helper::ALL {
            if !self.has(helper) {
                continue;
            }
            match helper {
                Shortcut => {
                    let keys: std::collections::BTreeMap<_, _> =
                        exact_stdlib::shortcut::KEYS.iter().copied().collect();
                    definitions.push_str(&format!(
                        "const $keys={};",
                        serde_json::to_string(&keys).unwrap()
                    ));
                    definitions.push_str(helper.source());
                }
                Names => definitions.push_str(&crate::formats::table(plan)),
                Month | FullDate => {
                    use crate::events::Template;
                    definitions.before("if(style==='month-year')", helper.source())?;
                }
                ZoneNames => {
                    let names = contract_lower::formats::TZ_NAMES
                        .join(" ")
                        .to_ascii_lowercase();
                    definitions.push_str(&format!("const $zones=new Set('{names}'.split(' '));"));
                    definitions.push_str(helper.source());
                }
                Data => {
                    let mut data = super::dataset::definitions();
                    if self.has(Custom) {
                        use crate::events::Template;
                        data.before("name.length-5", "name.startsWith('--')?name.length:")?;
                    }
                    definitions.push_str(&data);
                }
                PressRole => definitions.push_str(&crate::press_keys::live_role()),
                Range => {
                    let limited = self.has(RangeLimit);
                    if limited {
                        definitions.push_str(&format!(
                            "const $rangeLimit={};",
                            exact_plan::bytecode::MAX_LIST_STEPS
                        ));
                    }
                    definitions.push_str(range_source(self.mapped, limited));
                }
                RangeLimit => (),
                ListSteps => definitions.push_str(&crate::control_emission::select_template(
                    helper.source(),
                    "uncounted",
                    self.uncounted,
                )),
                EscapeHtml => definitions.push_str(&format!(
                    "const $htmlLimit={};{}",
                    exact_plan::strings::MAX_STRING,
                    EscapeHtml.source(),
                )),
                Equal if has_equality => (),
                Number if development => {
                    definitions.push_str(&crate::turn_work::number(Number.source())?)
                }
                _ => definitions.push_str(&helper.published()),
            }
        }
        Ok(definitions)
    }
}

fn concat_limit() -> &'static str {
    concat!(
        "const $fits=(a,b,limit=MAX_STRING)=>{const length=a.length+b.length;",
        "if(length*3<=limit)return true;if(length>limit)return false;",
        "let bytes=0;for(const s of [a,b])for(const c of s){const n=c.codePointAt(0);",
        "bytes+=n<128?1:n<2048?2:n<65536?3:4;if(bytes>limit)return false}return true};",
    )
}

pub(crate) fn concat_fits(left: &str, right: &str) -> String {
    format!("$fits({left},{right})")
}

pub(crate) fn checked_concat(left: &str, right: &str) -> String {
    format!("$concat({left},{right})")
}
