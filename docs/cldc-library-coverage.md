# CLDC 1.1 library surface and runtime coverage

This page records the baseline API type identities and the current runtime
boundary. It is not a CLDC conformance claim. Member names and descriptors are
recorded for all 81 baseline types. StringBuffer still has 26 explicitly
unverified throws clauses because its official page is truncated; declaration
coverage is not complete semantic or final-edition verification. See the source
and rights limitations below.

## Baseline type inventory

The Oracle [CLDC 1.1 API overview](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/overview-summary.html)
lists five packages. The package summaries identify the following 81 public
types. Names are recorded as interface facts; descriptions and specification
prose are intentionally omitted.

| Package | Interfaces | Classes, exceptions, and errors | Count |
| --- | --- | --- | ---: |
| `java.io` | `DataInput`, `DataOutput` | `ByteArrayInputStream`, `ByteArrayOutputStream`, `DataInputStream`, `DataOutputStream`, `InputStream`, `InputStreamReader`, `OutputStream`, `OutputStreamWriter`, `PrintStream`, `Reader`, `Writer`, `EOFException`, `InterruptedIOException`, `IOException`, `UnsupportedEncodingException`, `UTFDataFormatException` | 18 |
| `java.lang` | `Runnable` | `Boolean`, `Byte`, `Character`, `Class`, `Double`, `Float`, `Integer`, `Long`, `Math`, `Object`, `Runtime`, `Short`, `String`, `StringBuffer`, `System`, `Thread`, `Throwable`, `ArithmeticException`, `ArrayIndexOutOfBoundsException`, `ArrayStoreException`, `ClassCastException`, `ClassNotFoundException`, `Exception`, `IllegalAccessException`, `IllegalArgumentException`, `IllegalMonitorStateException`, `IllegalThreadStateException`, `IndexOutOfBoundsException`, `InstantiationException`, `InterruptedException`, `NegativeArraySizeException`, `NullPointerException`, `NumberFormatException`, `RuntimeException`, `SecurityException`, `StringIndexOutOfBoundsException`, `Error`, `NoClassDefFoundError`, `OutOfMemoryError`, `VirtualMachineError` | 41 |
| `java.lang.ref` | — | `Reference`, `WeakReference` | 2 |
| `java.util` | `Enumeration` | `Calendar`, `Date`, `Hashtable`, `Random`, `Stack`, `TimeZone`, `Vector`, `EmptyStackException`, `NoSuchElementException` | 10 |
| `javax.microedition.io` | `Connection`, `ContentConnection`, `Datagram`, `DatagramConnection`, `InputConnection`, `OutputConnection`, `StreamConnection`, `StreamConnectionNotifier` | `Connector`, `ConnectionNotFoundException` | 10 |
| **Total** | **12** | **69** | **81** |

Primary package inventories: [`java.io`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/package-summary.html),
[`java.lang`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/package-summary.html),
[`java.lang.ref`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ref/package-summary.html),
[`java.util`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/package-summary.html),
and [`javax.microedition.io`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/package-summary.html).
The linked all-classes page is the cross-check for the overall type set: [CLDC 1.1 All Classes](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/allclasses-frame.html).

### Member-signature inventory status

The supporting [member inventory](cldc-library-members.tsv) records declared
public/protected fields, constructors and methods, with JVM descriptors,
observed access modifiers, declared throws clauses and constant values where
verified. Inherited members are excluded. The current 689 declaration entries
cover the groups below; counts measure interface facts, not implemented APIs.

| Package | Reviewed / baseline types | Fields | Constructors | Methods | Entries |
| --- | ---: | ---: | ---: | ---: | ---: |
| java.io | 18 / 18 | 11 | 27 | 148 | 186 |
| java.lang | 41 / 41 | 31 | 76 | 224 | 331 |
| java.lang.ref | 2 / 2 | 0 | 1 | 4 | 5 |
| java.util | 10 / 10 | 38 | 15 | 76 | 129 |
| javax.microedition.io | 10 / 10 | 3 | 2 | 33 | 38 |

StreamConnection declares no members: it inherits InputConnection and
OutputConnection. It contributes a reviewed type but no invented TSV row, so
the ledger contains 80 distinct member-owning type names for 81 type identities.

Each type's primary page is under the Oracle CLDC 1.1 API root
`https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/`, followed
by its package path and simple type name plus `.html`. The package links above
provide navigation. Examples and consequential contracts are linked in the
feature sections below. All reviewed pages identify the CLDC 1.1 API; that
label is not authentication of the full final VM specification.

`guest=partial` marks members bound within the runtime limits recorded
below, including the exact-owner Integer and Long calls. `guest=missing`
marks entries that lack a guest binding in this inventory. `backend=none`
means there is no dedicated helper. Other backend labels identify the
calculation or bounded runtime behavior provided. The access column
records observed declarations.

A blank `throws` field means no clause was present in the inspected declaration;
`?` means it could not be verified. It is not a Java exception name. The
[StringBuffer page](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/StringBuffer.html)
ends during the setLength description. Its complete summary identifies three
constructors and 30 method descriptors, but 26 later method declarations lack
retrievable detail. The four array-transfer signatures are present in that
summary. Their detailed copy and range behavior below follows the overlapping
CLDC 1.0 public API text together with the CLDC 1.1 String array-conversion
contract; the missing 1.1 detail remains an edition caveat, and does not settle
historical device differences. Other throws fields remain `?`; no Java SE or
local 1.1.1 page fills their gaps. This also leaves detailed mutation,
exception and reverse behavior unverified for those members.

The [CLDC 1.1 constant-values page](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/constant-values.html)
provides the 62 recorded primitive constant values. Java expressions such as
`0f/0f` retain the source representation. Final object-reference fields such as
Boolean.TRUE and System.out have no compile-time constant value in this ledger.
These records contain interface facts, not reproduced API descriptions or
implementation code. Complete names/descriptors do not establish complete
behavior, binary verification, conformance or distribution rights.

The Oracle-hosted pages point to site License Terms; the legacy link currently
redirects to Oracle's general Java page. Oracle's current
[Terms of Use](https://www.oracle.com/legal/terms/) restrict redistribution and
automated retrieval. No automatic crawl or gated JSR download was used.
Targeted page review and the repository's public-interface exception do not
resolve external access/use terms or establish implementation permission.

The separately reviewed November 2007 Javadoc artifact identifies itself as
CLDC 1.1.1 and includes a JSR 139 1.1.1 license notice distinguishing evaluation
from distribution of a compliant implementation, with full-functionality,
namespace and TCK conditions. It does not establish baseline 1.1 members,
missing final clauses or rights clearance. The implementation-use and final
version gaps remain open under [licensing and provenance](licensing-and-provenance.md)
and [implementation-use review](https://github.com/H3nb/Kilox/issues/43).

## CLDC 1.1.1 change-record comparison

The primary [JCP change index](https://www.jcp.org/aboutJava/communityprocess/maintenance/jsr139/139ChangeLog.html)
records Maintenance Review 1 as approved on 28 August 2007. Its linked
[change text](https://www.jcp.org/aboutJava/communityprocess/maintenance/jsr139/CHANGE_LOG.txt)
still labels itself **Proposed Change Log for CLDC 1.1.1**. The index verifies
review approval; it does not establish that every entry in that text is the
final maintenance specification wording. The local 1.1.1-labelled Javadoc
contains matching API names, which corroborates API identity only.

The change text proposes these API-surface additions or changes:

- Types: `java.lang.RuntimePermission`; `java.security.AccessControlException`,
  `AccessController`, `BasicPermission`, `Permission`, `PermissionCollection`;
  `java.util.PropertyPermission`; `java.lang.UnsupportedOperationException`,
  `IllegalStateException`; `java.util.Timer`, `TimerTask`; `javax.microedition.io.GCFPermission`,
  `CommProtocolPermission`, `DatagramProtocolPermission`, `FileProtocolPermission`,
  `HttpProtocolPermission`, `HttpsProtocolPermission`, `SocketProtocolPermission`,
  and `SSLProtocolPermission`.
- Named methods: `Thread.checkAccess()`,
  `Throwable.printStackTrace(PrintStream)`, `Math.asin(double)`, `Math.acos(double)`,
  `Math.atan(double)`, and `Math.atan2(double, double)`. The proposed `Timer`
  omits `Timer(boolean)`.
- Contract notes: add `SecurityException` conditions to
  `System.getProperty(String)`, `Runtime.exit(int)`, `System.exit(int)`,
  `Thread.interrupt()`, and `Thread.setPriority(int)`; add a security-check
  requirement to `Connector`; and clarify `Datagram.setAddress(String)` for a
  server-mode connection. These are change-record entries, not verified final
  CLDC 1.1.1 requirements.

The change record does not provide complete declaration lists for its new
types. The exact final 1.1.1 API/specification delta remains unverified; do not
retroactively add these candidates to the CLDC 1.1 baseline or treat them as
final behavior. The normative-text and implementation-rights review tracked by
Issue #30 remains separate.

## Runtime coverage: implementation evidence

`src/execution.rs` and `src/execution/*` implement a bounded guest subset, not
the CLDC class library. The distinctions below are source-level observations.

- `ClassId` and `ClassEnvironment::bootstrap` register class identities for
  `Object`, `Throwable`, `Exception`, `RuntimeException`, and selected common
  exceptions. Most have no declared library methods. The supported constructors
  below provide bounded construction/error paths, not those types' full APIs.
- `System` is not a bootstrapped class. The exact
  `System.arraycopy(Object,int,Object,int,int)` reference is specially lowered
  to the VM's [array-copy operation](wp02-execution-contract.md#local-systemarraycopy-and-wider-calls)
  for supported arrays. The exact `System.currentTimeMillis()` call reads the
  [package session's wall clock](architecture.md#11-time-replay-and-persistent-storage).
  The exact `System.gc()` call runs the VM's [collector](wp02-execution-contract.md#explicit-heap-identities).
- The represented arrays include all eight primitive kinds and
  [typed reference and nested arrays](wp02-execution-contract.md#local-reference-array-execution).
  The bounded String and StringBuffer bindings below preserve code units
  and guest identities.
- `java.io` has [byte input](#guest-byte-input), [memory-only output](#memory-only-byte-array-output),
  [data streams](#data-input) and [checked exception bindings](#checked-io-exceptions). Generic Connection
  Framework APIs remain unbound. The `SessionServices`, `PackageStreams`,
  `SessionClock`, and `SessionHost` calls are private probe hooks.
- Separate MIDP/UI experiments recognize bounded `Image`, `Graphics`,
  `Display`, `Displayable`, and `Canvas` signatures. Their
  [owning contract](graphics-lcdui-contract.md) records that partial surface;
  it does not add these types to the CLDC 1.1 baseline.

Within the baseline above, the executable guest library surface includes
the six constructors `Object.<init>()V`, `Throwable.<init>()V`,
`Exception.<init>()V`, `RuntimeException.<init>()V`,
`NullPointerException.<init>()V`, `IllegalMonitorStateException.<init>()V`,
and the intrinsic
`System.arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V` for supported arrays,
plus the String subset below. Other
declared baseline members have no guest bindings. `IndexOutOfBoundsException`,
`ArrayIndexOutOfBoundsException`, `NegativeArraySizeException`,
`ArrayStoreException`, `IllegalArgumentException`, `ArithmeticException`,
and `ClassCastException` have bootstrap identities/error roles without
callable library constructors. Monitor bytecodes and the private scheduler
do not establish the Object wait/notify or Java Thread APIs.

The useful core dependency order for further library work is: stable object and
class identities; strings and modified-UTF handling; exceptions and error
objects; primitive and reference-array rules needed by signatures and
collections; then
linking/initialization and the selected library methods. Completing the baseline
also requires numeric wrappers/`Math`, threads, collections/date-time, streams,
and the Generic Connection Framework. API identity alone does not imply runtime
support.

## Local UTF-16 String binding and backend

[`class_library::string`](../src/class_library/string.rs) is an independently
authored Rust backend used by the local guest binding in
[`execution::strings`](../src/execution/strings.rs). Its primary API source is
the Oracle-hosted [CLDC 1.1 String member contracts](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html).
Modified UTF-8 decoding follows
[JVMS Second Edition §4.4.7](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html#7963).
The [historical JVMS notice](https://docs.oracle.com/javase/specs/jvms/se6/html/Copyright.doc.html)
and [CLDC 1.1 final terms](https://download.oracle.com/otndocs/jcp/7247-j2me_cldc-1.1-fr-spec-oth-JSpec/7247-j2me_cldc-1.1-fr-spec-oth-JSpec-license.html)
were inspected; the existing implementation-use/publication gate remains open.
No specification archive, implementation source, SDK runtime, or external test
suite supplies the implementation. No third-party artifact is redistributed.

| Backend operation | Implemented observable contract | Guest binding boundary |
| --- | --- | --- |
| `from_units`, `from_units_range`, `as_units` | Copies/borrows exact u16 units, preserving NUL and unpaired surrogates | String, StringBuffer and char-array constructors |
| `from_modified_utf8` | Decodes 1–3-byte units and encoded NUL; rejects raw NUL, other overlong forms, bad/truncated continuations and 4-byte UTF-8 | `ldc`/`ldc_w` literal preparation and lazy interning |
| `length`, `char_at`, equality, `compare_to`, `hash_code` | UTF-16 unit length/indexing, exact unsigned-unit/length difference, wrapping Java int polynomial hash | Exact String-owned calls, including equals type/null handling |
| `equals_ignore_case`, `convert_case` | Default CLDC 1.1 case map for ISO Latin-1 UTF-16 units. Units outside that range retain their original values. | `equalsIgnoreCase(String)`, `toLowerCase()` and `toUpperCase()` |
| `get_chars`, `substring` | Complete range checks before copying/allocation; failed getChars leaves destination unchanged | Char-array transfer and IndexOutOfBoundsException mapping |
| `starts_with`, `ends_with`, character and substring search | Unit-based matching and signed from-index rules | startsWith/endsWith, both character overloads of indexOf/lastIndexOf, and both String overloads of indexOf |
| `from_latin1`, `latin1_bytes` | ISO-8859-1 conversion between signed guest bytes and UTF-16 units | Default byte-array constructors and getBytes() |
| `index_of` | Linear-time substring search with bounded fallible prefix workspace; the standalone helper clamps the start to [0,length], including for an empty needle | `String.indexOf(String)` uses start 0; `String.indexOf(String,int)` preserves the helper through length and returns -1 above length |
| `concat`, `replace`, `trim` | Distinguishes return-receiver from new-payload outcomes; trim removes only units <= U+0020 | concat/trim bound; replace remains backend-only |

The CLDC 1.1 `indexOf(String,int)` page defines the result as the smallest `k`
for which `this.startsWith(str, k) && k >= fromIndex`, then says a start above
the string length has the same effect as the length. Those statements differ
only for an empty needle: the `startsWith` contract accepts the empty needle at
offset `length`, while the explicit lower-bound predicate has no candidate when
`fromIndex > length`. The standalone `JavaString::index_of` helper keeps its
tested clamp behavior. The guest adapter validates the needle first (including
null), lets negative starts follow that backend's zero-clamp behavior, permits
an empty needle at `fromIndex == length`, and returns `-1` for
`fromIndex > length`, including with an empty needle. This is the local guest
choice based on the API's explicit predicate and result; the historical device
ambiguity is not claimed resolved.

Each backend string is capped at 1,048,576 units as **local host policy**;
constructors and transformation buffers reserve fallibly. Search workspace is
at most one usize per needle unit. `StringError::IndexOutOfBounds` is a backend
range result; limit/allocation/encoding failures are explicit backend errors,
not fabricated Java exceptions. The caller must decide Java error mapping and
account for aggregate heap payload before committing an instruction. The
backend implements neither aggregate heap budgets nor guest OutOfMemoryError.

The local typed singleton and closed-bundle preparers recognize final bootstrap
String with public constructors `()V`, `(Ljava/lang/String;)V`,
`(Ljava/lang/StringBuffer;)V`, `([C)V`, `([CII)V`, `([B)V` and `([BII)V`.
Exact String-owned virtual calls bind length, charAt, equals,
equalsIgnoreCase, toLowerCase, toUpperCase, compareTo, hashCode, getChars,
getBytes(), both character overloads of indexOf and lastIndexOf, both String
overloads of indexOf, both substring forms, concat, replace, regionMatches, trim,
intern, toString, toCharArray, both startsWith forms and endsWith. Character and boolean results use the JVM
computational int type. This binding resolves calls symbolically owned by
String.

`ldc` and `ldc_w` preserve original modified-UTF8 code units, including NUL and
unpaired surrogates. Preparation retains immutable literal data without heap
allocation. The first executed load returns or creates the canonical guest
identity, shared across class constant pools and explicit intern calls.
Constructor launch reserves receiver ID 1 first. `new String` always creates
a distinct identity. Char arrays and StringBuffers are copied. The buffer copy
takes place in one VM instruction, so another guest thread cannot mutate the
contents during the copy. A null buffer throws NullPointerException.
`substring` creates a distinct String even for a full or empty slice.
Empty-argument concat, unchanged trim and toString retain their specified
receiver identity. replace returns the receiver when the old unit is absent
and otherwise creates a new String. regionMatches checks ranges without
integer overflow and compares UTF-16 units using the same Latin-1 case map
when case is ignored.
A null receiver produces NullPointerException. Both equality methods return
false for a null argument, and equals(Object) also returns false for objects of
other types. Case-insensitive equality maps paired Latin-1 letters and compares
other UTF-16 units directly. `toLowerCase()` and `toUpperCase()` apply the
default CLDC 1.1 ISO Latin-1 mapping one UTF-16 unit at a time. Other units,
including unmatched surrogates, retain their original values. Kilox reuses
the receiver when conversion leaves the contents unchanged.
[CLDC 1.1 String](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html)
[CLDC 1.1 Character](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Character.html)

Invalid character ranges and invalid byte spans raise IndexOutOfBoundsException.
Failed getChars leaves its destination unchanged.

Kilox uses ISO-8859-1 as its default encoding for byte-array construction
and getBytes(). Constructors copy bytes from the whole array or a validated
span and widen each unsigned byte to its corresponding UTF-16 unit.
getBytes() returns a fresh byte array, replacing each unmappable character
and each unpaired surrogate with `?`. The encoding and replacement are
platform choices. The encoding-name overloads and the corresponding system
property remain pending. Character searches compare the int argument
directly with individual unsigned UTF-16 units.

Canonical membership is a flag on each String heap record. These records are
strong GC roots with unique interned contents; there is no second host pool.
The heap charges a separate 1 MiB aggregate UTF-16-byte budget, including
canonical records, within the existing 64-live-record limit. Resource exhaustion
is an explicit host StringLimitExceeded, not guest OutOfMemoryError. Constructor
wrappers call Object's existing partial constructor before installing payloads;
only needed wrappers are prepared. Caught String constructor failures trigger
the shared full-root collector at safe boundaries so unreachable incomplete
records do not permanently block snapshots. Live/in-progress construction
remains unsupported for checkpointing. The closed-bundle field subset admits
static String `ConstantValue` values, resolves them through the canonical
literal table, and assigns them before `<clinit>`; a separate original guest
fixture covers initializer ordering and fresh-process restore. Class
initializers follow the
[execution contract](wp02-execution-contract.md#local-class-initialization).

String bodies, canonical membership and monotonic IDs are restored through the
[bounded codec](wp04-host-feasibility-contract.md#string-capability). Original
[guest tests](../tests/guest_string_tests.rs) cover identities, original UTF-16,
allocation-pressure and incomplete-record cleanup, hostile decode, constructor
launch, and core/session continuations in different processes. The byte
conversion fixture also restores a native byte-array result kept through an
Object field in a fresh process. The static valueOf bindings cover boolean,
char, char arrays and array ranges, int, long, float, and double. Array
conversions copy the selected units into a new String. Closed class bundles
also bind `String.valueOf(Object)`. It returns `"null"` for a null input and
otherwise returns the result of the argument's virtual `toString()` call.
An original fixture restores that call in a fresh process after a guest
override updates a field. The [backend tests](../tests/string_backend_tests.rs) cover additional
content helpers only. This is unpublished local execution research under the
existing rights gate, not CLDC conformance.

## Mutable StringBuffer

Guest execution binds all three constructors, `length()`, `capacity()`,
`ensureCapacity(int)`, `setLength(int)`, `toString()`, `insert(int, String)`, and the
Object, String, char, boolean, int and long overloads of `append`. The no-argument constructor
starts with room for 16 UTF-16 code units. An explicit capacity may start at zero. The String
constructor copies the UTF-16 contents and starts with 16 extra units of
capacity. A negative capacity throws `NegativeArraySizeException`, and a
null constructor String throws `NullPointerException`.

`ensureCapacity` leaves the length and contents intact. If growth is needed,
it chooses the larger of the requested capacity and twice the old capacity
plus two. A nonpositive request has no effect. `setLength` truncates or pads with
NUL code units. Truncation preserves capacity. A negative length throws
`IndexOutOfBoundsException` before changing the buffer. Append grows the buffer
as needed and returns the receiver. A null String appends `"null"`.
Closed bundles bind `append(Object)` through virtual `toString()`, using the
same text for a null argument or null return. The instance monitor protects
the conversion and append. A guest exception from conversion propagates
before append and releases the monitor. A fixture restores the suspended
conversion in a fresh process and checks a reentrant append and exception
unwind. A char contributes
one UTF-16 unit, including NUL or an isolated surrogate. Boolean values use
`"true"` or `"false"`, and int and long use signed decimal text. The String
insertion accepts a UTF-16 offset from zero through the current length and
returns the receiver. Inserting a null String contributes `"null"`. An
offset outside the range throws `StringIndexOutOfBoundsException` before
changing the buffer. `insert(int, char)` has the same offset bounds and
inserts exactly one UTF-16 unit.
The long overload inserts signed decimal text at the same offsets.
`charAt` and `setCharAt` read or replace one UTF-16 code unit. `deleteCharAt`
removes one code unit and `delete` removes a half-open range, clipping the
end to the buffer length. Edits preserve capacity and leave previously
returned String values independent. Invalid indices fail before mutation.
The `append(char[])` and `insert(int, char[])` overloads copy the array's code
units into the buffer; null arrays throw `NullPointerException`. The ranged
append validates a nonnegative offset and count and the complete source range
before mutation, then returns the receiver. `getChars` copies the requested
half-open buffer range into the destination array at the requested offset.
Null destinations throw `NullPointerException`; invalid source or destination
ranges throw `IndexOutOfBoundsException`, and validation completes before any
destination unit changes. These range/copy details use the overlapping CLDC
1.0 StringBuffer declarations and CLDC 1.1 String char-array contracts because
the CLDC 1.1 StringBuffer detail page is truncated.
Each `toString()` produces a separate immutable String. The bound instance
methods synchronize on the receiver. The CLDC 1.0 API documents the
overlapping method behavior whose detail is missing from the available
CLDC 1.1 page.
[CLDC 1.1 StringBuffer](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/StringBuffer.html),
[CLDC 1.0 API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.0/cldcapi.pdf)

Kilox caps aggregate live buffer capacity at 1 MiB of UTF-16 storage.
Core checkpoint version 30 and scheduler version 43 carry the logical
capacity and contents. The scheduler restores an `append(long)` blocked
at the receiver's monitor and preserves the wide argument. Original fixtures
also restore a mutable buffer, a previously produced String, zero and explicit
capacities, and caught constructor and insertion faults in a fresh process.
The insertion test also restores a pending call while it holds the monitor
and has both arguments on its operand stack. Additional overloads and
mutations remain open.
[StringBuffer tests](../tests/string_buffer_tests.rs) ·
[Constructor and capacity tests](../tests/string_buffer_capacity_tests.rs) ·
[Object append test](../tests/string_buffer_object_tests.rs)

## Guest Byte, Integer and Long

[`class_library::integral`](../src/class_library/integral.rs) implements the
String-producing calculations and signed parsing for the CLDC 1.1
[`Byte`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Byte.html),
[`Integer`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Integer.html)
and [`Long`](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Long.html)
formatting member contracts. Signed values use lowercase radix 2–36 digits,
minus followed by magnitude for negatives, and decimal when the supplied radix
is outside that range. The CLDC 1.1
[Character constants](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/constant-values.html#java.lang.Character.MIN_RADIX)
establish the radix endpoints. Minimum int/long values retain their complete magnitude.
Integer hexadecimal/octal/binary formatting reinterprets exactly 32 bits as
unsigned; it does not emit a sign or redundant leading zeroes. Zero emits one
zero digit. Long unsigned-format methods are not imported from Java SE.

The formatter uses at most 65 stack UTF-16 units before allocating the String.
The [backend tests](../tests/integral_backend_tests.rs) check boundary magnitudes,
radices, invalid-radix fallback and signed/unsigned distinctions.

Closed bundles bind the CLDC-declared `Byte` surface: construction, the
`MIN_VALUE`/`MAX_VALUE` constants, `byteValue`, equality, hashing, decimal
`toString`, and both `parseByte` overloads. `Byte` extends `Object` directly;
it has no `Number` conversions or `valueOf` overloads. Parsed values must fit
the signed range -128 through 127. The shared signed parser handles the radix
and syntax, and the Byte binding applies the byte range before returning.

Closed bundles also bind constructors, numeric conversions, equality, hashing,
signed formatting, parsing and the bounds constants for `Integer` and
`Long`. Integer also binds binary, octal and hexadecimal formatting and
both `valueOf(String, ...)` overloads. Each successful `valueOf` returns
a newly allocated Integer. All three final wrappers use immutable primitive
fields in the ordinary heap and the existing instance checkpoint encoding.
Byte values use the signed computational integer representation for the JVM's
byte type; `hashCode` returns that signed value as an int, a project choice
because the CLDC 1.1 method contract does not prescribe a formula.

Parsing uses the default CLDC Latin-1 digit repertoire, allows an optional
leading minus and checks the signed range of the destination type.
Null, invalid syntax, invalid radix and overflow raise
`NumberFormatException`. The [guest fixtures](../tests/boxed_integral_tests.rs)
restore boxed values through Object and wrapper-array references and preserve
a caught parse fault with its trace across processes.

Equality and hashing also dispatch through `Object` to the Byte, Integer and Long
overrides. `String.valueOf(int)` and `String.valueOf(long)` use the same
decimal representation as their boxed counterparts.

## Object identity and virtual equality

In closed bundles, the base `Object.equals` uses reference identity. The base
`hashCode` uses the same stable VM identity as `System.identityHashCode`.
Virtual calls reach guest overrides and the bound String, Byte, Integer and Long
overrides. Inherited methods work on ordinary objects and arrays, including
typed and nested arrays. Explicit superclass calls reach the base methods.
An original fixture restores a pending virtual String equality call in a
fresh process and checks null-receiver exceptions and virtual hashing.

[CLDC 1.1 Object](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Object.html)
� [Object guest test](../tests/object_methods_guest.rs)

Default `Object.toString()` combines the runtime binary class name, `@`, and
the unsigned hexadecimal result of virtual `hashCode()`. Calls through Object
reach user overrides and the bound String, StringBuffer, Byte, Integer, Long,
Class, and Throwable descriptions. The [original fixture](../tests/object_string_guest.rs)
recovers while an overridden hash is active and checks array names and
explicit superclass dispatch. Collection and Thread descriptions remain
unbound.

## Scalar Double conversion

The typed and closed-bundle paths bind static `Double.parseDouble(String)`
and `Double.toString(double)`. Parsing validates the CLDC decimal literal
grammar before rounding to binary64. Boundary whitespace uses the CLDC
`String.trim()` rule, which removes units up to U+0020. The CLDC Double
contract describes ignoring whitespace without specifying that set. Invalid
text throws `NumberFormatException`, a subtype of
`IllegalArgumentException`. A null argument throws `NullPointerException`.
[CLDC 1.1 Double](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Double.html)
[CLDC 1.1 String](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html)
[CLDC 1.1 NumberFormatException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/NumberFormatException.html)

Formatting produces a guest String with CLDC notation, signed zero and
special-value spellings. Finite values use Rust's shortest round-trip
digits. When more than one shortest output satisfies the contract, the
choice can differ from a specific JDK. The scheduler can recover a
formatted String and a caught parse failure with its guest trace. Boxed
Double remains outside this slice.

## Scalar Float formatting

The typed and closed-bundle paths bind `Float.toString(float)` and
`String.valueOf(float)`. CLDC 1.1 specifies the latter's representation as
exactly the former's. The formatter receives binary32 bits and uses its f32
path directly; it does not widen the value to binary64. It emits the CLDC
special values and signed zero, uses decimal notation from 10^-3 through values
below 10^7, and uses normalized scientific notation outside that range. Finite
outputs use the shortest f32 formatting supported by the shared Rust formatter.

The CLDC contract requires enough fractional digits to identify the nearest
float and selects an even significand when an exact decimal is halfway between
neighbors. The original fixture checks distinct neighbors around 1.0 and
decimal literals exactly halfway between adjacent floats, plus thresholds,
subnormal and extreme values. The Float page's exponent sentence is internally
inconsistent: its bound `10^n <= m < 1` conflicts with its following `1 < a <
10`. This implementation interprets the exponent as the unique normalized
range `10^n <= m < 10^(n+1)`, matching the coherent CLDC 1.1 Double contract;
that is an explicit inference from the same-edition contracts. The host
formatter's shortest-candidate choice is not proven identical to every device
JDK for every binary32 input.
[CLDC 1.1 Float](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Float.html)
[CLDC 1.1 String](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html)

### Scalar Float and Double bit conversion

The CLDC 1.1 static `Float.floatToIntBits(float)` and
`Float.intBitsToFloat(int)`, plus `Double.doubleToLongBits(double)` and
`Double.longBitsToDouble(long)`, are also guest-bound. Conversion to bits
preserves infinity and signed zero and returns the specified positive
canonical NaN encoding for every NaN. Conversion from bits maps the IEEE 754
encoding to its corresponding value; every NaN encoding denotes Java's single
NaN value, and positive and negative zero remain distinct. The original guest
fixture checks finite/subnormal values, both infinities, both zero signs, and
distinct positive and negative NaN encodings. Float wrapper-object behavior
remains outside this binding.

[CLDC 1.1 Float](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Float.html)
[CLDC 1.1 Double](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Double.html)

Closed bundles admit the zero-argument NumberFormatException constructor.
It uses the IllegalArgumentException superclass chain and captures a guest
trace before the object can be thrown. An original fixture constructs and
catches the exception, then restores it in another process using a program
with no floating-point operations. The message constructor remains outside
the current binding.
[CLDC 1.1 NumberFormatException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/NumberFormatException.html)

## Local seeded Random backend and guest binding

[`class_library::random`](../src/class_library/random.rs) supplies the
calculations for exactly `Random(long)`, `setSeed(long)`, `nextInt()` and
`nextLong()` of the [CLDC 1.1 Random API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Random.html).
That API explicitly mandates the default generator's portable algorithms.
The independently authored Rust implementation reduces its state modulo
2^48, transforms user seeds separately from raw recurrence state, and composes
nextLong from two signed int draws. In particular, the low draw is
sign-extended before addition; concatenating two unsigned halves is incorrect.

The payload is one bounded integer with no guest reference, allocation, pointer
or host resource. `from_state_bits` rejects values above 48 bits and does not
apply the user-seed transformation again. This helper supplies no snapshot
format or restore transaction. The [original tests](../tests/random_backend_tests.rs)
use vectors derived independently from the prescribed mathematics, including
reset, minimum state, high seed bits and mixed int/long calls; no other VM
implementation or test suite was used as an oracle or design source.

The closed-bundle guest binding in [`execution::random`](../src/execution/random.rs)
supplies both public constructors, protected synchronized `next(int)`,
synchronized `setSeed(long)`, and the five public generation methods. Convenience
methods call `next(int)` virtually, and both constructors invoke `setSeed(long)`
virtually so subclasses can override those hooks. `Random()` obtains its seed
from the VM's injected `System.currentTimeMillis()` value; no host clock or
entropy source is consulted. `nextInt(int)` uses the prescribed rejection
loop and maps nonpositive bounds to guest `IllegalArgumentException`.
Random is registered only when a closed bundle references its type or the
binary class name. It is excluded from the baseline typed-array component list;
Random array types are added through descriptor or `anewarray` admission so
bundles with no Random use keep their prior array identities.

The generated synchronized primitives enter and exit the guest object's
monitor; single-threaded execution uses the existing VM no-op monitor policy.
During `Random(long)`, monitor entry is allowed for the same receiver only after
the delegating constructor has called its superclass constructor. This narrow
rule supports the virtual `setSeed` constructor call while still rejecting
monitor access to arbitrary incomplete objects. Checkpointing active constructor
frames remains unsupported. The PRNG's private raw 48-bit state is a guest long
field, so normal heap tracing and checkpoint codecs retain it; restore validates
that raw state is in range before applying the image. Constructor receiver
aliases remain VM-owned object references.

The generated fixture in `tests/fixtures/random-guest-48_0.jar` covers seeded
integer/long sequences, reset, bounded values and invalid bounds, on-demand
`Random[]` admission, virtual `next`/`setSeed` overrides, both synchronized
calls blocking across guest threads, guest-clock seeding, and fresh-process
checkpoint restore. These are original behavior probes, not conformance tests. CLDC 1.1
specification-use and distribution questions remain subject to the existing
project rights gate. The binding is limited to closed bundles and does not
claim complete library certification.

## Memory-only byte-array output

[`class_library::byte_array_output`](../src/class_library/byte_array_output.rs)
and the [guest binding](../src/execution/byte_io.rs) derive from the baseline
[ByteArrayOutputStream API](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/ByteArrayOutputStream.html),
version 12/17/01 (CLDC 1.1), and the
[OutputStream write contract](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/OutputStream.html).

The closed-bundle guest subset is BAOS's two constructors, protected buf/count,
write(int), write(byte[],int,int), size, reset and toByteArray, plus OutputStream's
constructor, abstract write(int) dispatch and both default byte-array writes.
Ordinary subclass fields own storage/count; aliases, low-eight-bit writes,
reset reuse, overlap and fresh copy identities are observable guest behavior.
size returns raw count even if a subclass left inconsistent storage; reset only
sets count to zero. The backend size helper separately validates storage for
native copying/writing. Typed but inconsistent fields can be checkpointed
between guest updates; native copy/write then fails explicitly with host
UnsupportedClassOperation rather than inventing Java exception timing.

OutputStream's default range method checks source/range before a recoverable
VM loop which rereads the source and virtually dispatches each byte. Its array
method delegates virtually to the range overload. Selected BAOS implementations
use atomic native buffer operations; invoking through a base symbolic owner
does not skip an override. Native negative-capacity/null/range faults map to
IllegalArgumentException, NullPointerException and IndexOutOfBoundsException.
Default-loop guest failures preserve partial writes and linked fault traces.

Growth retains the old bytes/identity for aliases and commits a new buffer plus
count together. The 1 MiB per-buffer limit, bounded doubling and existing
4 MiB aggregate array/64-object bounds are project resource policy. Allocation
failure remains an explicit host error, not guest OutOfMemoryError. The shared
collector traces ordinary stream fields and all existing frame/static/monitor/UI
roots before retrying allocation; there is no allocator-local collection.
[Execution contract](wp02-execution-contract.md#memory-only-guest-byte-output)
owns definition contexts, protected access, checkpoint semantics and limits.

[Backend tests](../tests/byte_array_output_backend_tests.rs),
[original guest fixtures](../tests/fixtures/README.md#cldc-byte-array-output-stream-fixture)
and [guest tests](../tests/byte_array_output_guest.rs) cover alias/growth/copy,
protected fields, virtual delegation, source mutation, partial failure and
fresh-process continuation. The guest limit test fills a buffer and also
keeps other arrays live to exercise aggregate-budget rejection. Both rejected
writes preserve the backing identity, count and byte contents.
Compile-only API declarations are excluded from
the packaged fixture. The default `OutputStream.flush()` and
`OutputStream.close()` are no-ops. `ByteArrayOutputStream.close()` preserves
the bytes already written and rejects subsequent writes with `IOException`.
Its closed state is a private, checkpointed instance field. Charset
conversion and external I/O remain unbound. The existing
specification-use/publication gate remains open.

## Guest byte input

Closed bundles bind `InputStream` defaults and `ByteArrayInputStream`.
An application subclass supplies `read()`. The default bulk loop invokes it
virtually and propagates a first `IOException`. After a successful read the
same exception ends the transfer and returns the bytes already written.
Default skip uses a reusable guest array inside its stepped loop. The
scheduler can suspend these wrappers between guest instructions.

Byte-array input retains the original guest `byte[]`. Its protected
`buf`, `pos`, `mark` and `count` use normal field access, collection and
checkpoint validation. Reads expose unsigned bytes, and a bulk read into
the same array preserves overlapping-copy semantics. The in-memory stream
has no host resources to release on close.

Kilox uses initial mark zero even in the offset constructor. Reset follows
the saved mark. The direct ranged read returns -1 at EOF, including for a
zero requested length, while the inherited whole-array read returns zero
for an empty destination. Invalid constructor ranges fail before installing
stream state. These choices follow the constructor, mark, and read contracts
above where the public pages disagree or leave error timing open. The
[guest tests](../tests/byte_array_input_guest.rs) recover a marked stream in
a fresh process and restore a default read suspended inside skip.
[CLDC 1.1 InputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStream.html),
[CLDC 1.1 ByteArrayInputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/ByteArrayInputStream.html)

## Checked I/O exceptions

Closed bundles bind the zero-argument and String constructors of
`IOException`, `EOFException` and `UTFDataFormatException`. Guest classes can
extend `IOException`. Catch selection follows the checked hierarchy through
`IOException`, `Exception` and `Throwable`. `Throwable.getMessage()`
returns the original guest String reference or null. The private message
slot uses the existing instance layout, garbage collector and checkpoint
validation. `Throwable.toString()` uses the actual runtime class name; for a
non-null message it appends `": "` and the result of a virtual
`getMessage()` call. A null message returns only the class name. The
[execution test](../tests/checked_exception_tests.rs) checks null, empty and
nonempty messages, a guest `getMessage()` override, and fresh-process restore
while that override is suspended before its side effect.
[CLDC 1.1 IOException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/IOException.html),
[CLDC 1.1 EOFException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/EOFException.html),
[CLDC 1.1 Throwable](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Throwable.html)

## Data input

`DataInputStream` retains its underlying guest `InputStream` in the protected
`in` field. Ordinary reads, availability, skip and lifecycle operations
dispatch to that stream. Calls through the `DataInput` interface use the same
linked receiver types. Integer and floating-point reads consume big-endian
bytes and preserve signed, unsigned and IEEE 754 representations. The
closed-bundle method descriptor parser represents byte, short and char
as JVM int stack values. The library wrappers apply the corresponding
signed or unsigned conversion.

`readFully` retains bytes written before an exception. A short stream throws
`EOFException`. `skipBytes` returns the accumulated count at EOF.
`readUTF` consumes a 16-bit length and uses the stream modified UTF-8
decoder below. The static overload dispatches through the supplied
`DataInput`. A fresh process resumes a suspended primitive read with its
accumulated bytes and the original underlying stream. [Guest data input tests](../tests/data_input_guest.rs)
[CLDC 1.1 DataInput](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataInput.html),
[CLDC 1.1 DataInputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataInputStream.html)

## Data output

`DataOutputStream` retains its underlying `OutputStream` in the protected
`out` field. Ordinary writes and flush dispatch to that stream. Close invokes
the wrapper's flush before delegating close. Primitive writes emit big-endian
bytes. Floating-point writes preserve signed zero and canonicalize NaN bits
according to the CLDC conversions. The `DataOutput` interface uses the same
linked dispatch.

`writeChars` emits two bytes per UTF-16 code unit. `writeUTF` emits the
16-bit encoded-byte count and canonical modified UTF-8. It rejects oversized
values before writing. The [guest tests](../tests/data_output_guest.rs) resume
`writeInt` after its first byte in a fresh process, verify the output through
`DataInputStream`, and restore a closed buffer before testing a later write.
[CLDC 1.1 DataOutput](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataOutput.html),
[CLDC 1.1 DataOutputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataOutputStream.html),
[CLDC 1.1 ByteArrayOutputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/ByteArrayOutputStream.html)

## PrintStream and standard output

`System.out` and `System.err` bind to distinct open PrintStream objects over
VM-owned byte-array streams. A host can inspect their bytes via
`standard_output()` and `standard_error()` on the machine or session
scheduler. The bytes and the stream identities are checkpoint state.

`PrintStream(OutputStream)` retains the destination. Writes, flush and close
dispatch to that guest stream. The wrapper catches `IOException`, records its
error state, and exposes it through `checkError` and protected `setError`.
`checkError` flushes while the stream is open. Close flushes before closing the
destination and subsequent close calls return without another delegation.
The default constructor policy leaves writes unflushed.

Primitive values, character arrays and Strings are printable. Characters use
the existing ISO-8859-1 conversion and lines end with LF. Integral formatting
and binary32/binary64 decimal formatting share the numeric conversion paths.
`print(Object)` and `println(Object)` depend on guest Object string conversion.
[CLDC 1.1 PrintStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/PrintStream.html) ·
[CLDC 1.1 System](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html)

The [guest fixture](../tests/print_stream_tests.rs) resumes a custom wrapped
stream after its first byte in a fresh process. It checks both standard
streams, virtual writes, the latched error, and close after a failed flush.

The local `Throwable.printStackTrace()` slice writes its first line from the
virtual `toString()` result, then renders the Throwable's stored creation trace
through the guest `System.err.println(String)` path. Trace frames appear from
throw site outwards as `\tat <binary-name>.<method>(pc <n>)`; source/line info
is not retained in this fixture. CLDC 1.1 leaves backtrace format
implementation-dependent. The two streams and their bounded output buffers
keep distinct identities and bytes through checkpoint/restore; the VM does
not write to host stderr.

## System properties and identity

`System.getProperty` exposes Kilox's emulated platform name, CLDC-1.1,
and the ISO-8859-1 default encoding. In a MIDlet runtime, the emulated profile
property is MIDP-2.1 even when the package requests MIDP-2.0. A bare CLDC
machine has no profile property. Unknown keys and the unspecified locale
return null. The lookup uses exact UTF-16 keys and does not consult the host
OS or environment. Null and empty arguments throw NullPointerException and
IllegalArgumentException respectively.

`System.identityHashCode` derives its int result from the VM-owned object ID
and returns zero for null. It uses the same ID after collection and restore
in a new process. Collisions are allowed. These properties and identity
policy use the state and profile already carried by the prepared program.
[CLDC 1.1 System](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html) ·
[CLDC 1.1 §6.2.10](https://vsis-www.informatik.uni-hamburg.de/oldServer/teaching/ws-06.07/dbms/materialien/j2me/CLDCSpecification1.1.pdf) ·
[MIDP system properties](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html)

## Guest Reader

Guest subclasses can invoke either protected `Reader` constructor. The
protected `lock` field is an ordinary traced guest reference to the reader
or the object supplied by the subclass. The JVM resolves the abstract
`read(char[], int, int)` and `close()` calls to subclass methods. Inherited
`read()` and `read(char[])` call the same virtual ranged read. The
single-character form uses a one-unit guest array and returns that UTF-16
code unit as an unsigned int.

The inherited `ready()` and `markSupported()` return false. The inherited
`mark(int)` and `reset()` raise `IOException`. The subclass owns its stream
state and can override these defaults. A [guest fixture](../tests/reader_guest.rs)
checks both constructors, UTF-16 reads, EOF, and I/O exceptions. A separate
process restores a suspended call with both the inherited method and the
guest override on the stack.
`Reader.skip(long)` rejects negative counts with `IllegalArgumentException`,
returns zero without reading for a zero count, and otherwise calls virtual
`read(char[], int, int)` in bounded chunks until the request is met, EOF, or a
zero-length transfer. It holds the protected `lock` monitor across reads and
releases it on both return and guest exception. The fixture checkpoints and
restores while the virtual read is pending under that monitor.
[CLDC 1.1 Reader](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/Reader.html)

## Guest InputStreamReader

`InputStreamReader(InputStream)` binds a byte stream to the existing `Reader`
dispatch. Kilox currently chooses ISO-8859-1 as its default: every unsigned
byte returned by the guest stream becomes the same UTF-16 code unit. This is
the project default policy, not a claim that CLDC mandates ISO-8859-1. The
adapter does not buffer or read ahead; a ranged read calls virtual
`InputStream.read()` repeatedly until the request is full, EOF, or an I/O
exception. A later `IOException` returns the partial character count, while an
exception before any character is transferred propagates; this partial-count
rule is the adapter's behavior. Calls hold the underlying stream as
`Reader.lock`, and suspended guest calls restore through ordinary frames and
fields.

`ready()` uses virtual `InputStream.available() > 0` under that same lock. For
this one-byte/one-character mapping, positive availability guarantees that a
next read can obtain a character without blocking; zero availability returns
false without predicting whether a read will block. `close()` delegates once,
and later reads or `ready()` calls throw `IOException`. The one-argument
constructor, single-character and ranged reads, `ready()`, and `close()` are
bound. Named encodings are not bound, and the adapter has no decoder buffer or
read-ahead. `markSupported()` remains false, while `mark` and `reset` retain
the inherited `Reader` behavior of throwing `IOException`; this increment adds
no mark state.

The [original guest fixture](../tests/input_stream_reader_guest.rs) checks
bytes `00`, `80`, and `ff`, virtual stream dispatch, zero-length and invalid
ranges, EOF, `ready`, close behavior, partial I/O failure, and null input. It
also restores while a guest `InputStream.read()` is pending in a fresh
process. The CLDC 1.1 API permits a read invocation to consume one or more
underlying bytes; the present adapter chooses repeated one-byte dispatch with
no decoder state.
[CLDC 1.1 InputStreamReader](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStreamReader.html) ·
[CLDC 1.1 InputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStream.html)

## Guest Writer

Guest subclasses can invoke either protected `Writer` constructor. The
protected `lock` field is an ordinary traced guest reference to the writer or
the supplied object. The base `write(int)`, `write(char[])`, `write(String)`
and `write(String,int,int)` methods delegate to virtual overloads, ending at
the subclass's `write(char[],int,int)`. Integer writes retain the low 16 bits;
String offsets and lengths count UTF-16 code units, and the String range is
copied to a temporary guest `char[]` before virtual dispatch. Null and invalid
String ranges raise guest exceptions; the fixture also checks exception
identity from subclass `write`, `flush` and `close` implementations.

The abstract ranged write, `flush` and `close` remain subclass-owned. A
subclass uses `lock` for its critical section; the base convenience methods
do not add their own monitor wrapper. The original fixture synchronizes the
guest override on the configured lock and checks fresh-process checkpoint
restore while both generated `Writer.write(String,int,int)` and that locked
override are active. Guest heap fields and generated frames carry this state;
there is no native writer resource. No `OutputStreamWriter`, named-encoding,
buffering or external-output behavior is included.

[CLDC 1.1 Writer](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/Writer.html) ·
[original guest fixture](../tests/writer_guest.rs)

## java.io stream binding dependencies

The linked CLDC 1.1 API pages above own these library observations. Current core
support is bounded by the [execution contract](wp02-execution-contract.md) and
[host contract](wp04-host-feasibility-contract.md). The memory-only output
subset above is bound; the remaining dependencies below are unimplemented.

| Library scope | Required integration before guest support |
| --- | --- |
| Byte-array streams | Memory input and output are bound as described above. BAOS character conversion needs the platform's default charset. |
| Character streams | Reader includes inherited skip; InputStreamReader binds its one-argument constructor with Kilox's ISO-8859-1 default policy; Writer binds lock constructors and convenience writes through subclass ranged-write dispatch. OutputStreamWriter, named encodings, and incremental conversion remain open. |
| IO exceptions | InterruptedIOException and UnsupportedEncodingException remain unbound. InterruptedIOException.bytesTransferred needs mutable guest state. Host failures need explicit, operation-specific mapping. |
| PrintStream object overloads | Object string conversion requires virtual `toString` dispatch. |
| External streams and restore | Any blocking read/write needs an explicit VM continuation and partial-transfer state. Persist guest references, cursors, marks, buffers, error/closed state and supported decoder state; never serialize host descriptors or native stacks. Output/flush/close may affect external resources and need explicit host replay/recovery policy before restore can claim to reproduce them. |

Default InputStream bulk reads invoke read repeatedly: a first IOException
propagates, while a later one yields the partial count. DataInput.readFully may
modify part of its destination before EOFException; skipBytes can return a short
count without EOFException. Range/null checks and partial-transfer behavior
therefore need separate treatment. A blanket all-or-nothing stream operation
would change these contracts. Reader.skip rejects a negative count, whereas
InputStream.skip skips zero bytes for a negative count.

### Data UTF is a separate decoding boundary

DataInput.readUTF Method Detail specifies a two-byte unsigned **encoded-byte**
length followed by character groups. Its single-byte branch includes raw 00.
Its two/three-byte masks contain no minimum-value checks; accepting overlong
forms follows by applying that stated decoding algorithm, rather than an
explicit sentence about overlong encodings. DataOutput.writeUTF specifies
canonical encoding ranges, including C0 80 for NUL, and limits encoded length
to 65,535 bytes. UTF-16 unit count is not that byte count.

The stream decoder follows those grouping rules and the class-file decoder
retains its stricter rules. Invalid or truncated character groups within the
declared record produce UTFDataFormatException. Underlying EOF before the
declared byte count produces EOFException.

### Source conflicts and bounded next step

Keep these CLDC 1.1 API ambiguities visible before binding the affected cases:

- The public BAIS reset and zero-length read wording conflicts are described
  under [guest byte input](#guest-byte-input).
- DataOutput.writeLong contains a four-byte prose claim beside an eight-byte
  expression; DataOutputStream.writeLong explicitly specifies eight bytes.
  DataOutputStream's writeUTF summary says UTF-8, while the interface specifies
  modified UTF-8. DataOutput's UTFDataFormatError spelling is inconsistent with
  the actual UTFDataFormatException type; the declared throws clause is
  IOException. These wording defects do not add a new API type or method.

The java.io declared-member set does not add Java SE FilterInputStream/FilterOutputStream,
DataInput.readLine, DataOutput.writeBytes, DataOutputStream.written/size, encoding
getters on Reader/Writer bridges or newer print/append overloads. Inherited write(byte[]) is not a
DataOutputStream declaration.

After the allocator/GC/codec contract is implemented, a small byte-array-only
vertical slice is a useful next consumer: original guest construction,
unsigned reads or output writes, alias/copy identity, bounded state and
cross-process restore. Its accepted method set should exclude the unresolved
cases and encoding/host effects until their contracts and proof are ready.

## Class reflection and suite resources

Closed bundles bind `Object.getClass`, `Class.forName`, `getName`,
`isArray`, `isInterface`, `isInstance`, `isAssignableFrom` and the
direct `Class.toString` call. A VM-owned Class object identifies a class
in the prepared environment, including supported array classes and interfaces.
Equal represented types share one live guest Class identity. Restore validates
the represented type and rejects duplicate identities before installing state.
Type queries can read the runtime class of an ordinary guest reference after
the superclass constructor returns, including when the constructor calls
Object.toString(). Frame verification still restricts uninitialized references.
[JVMS Second Edition, section 4.8.2](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html)
`forName` resolves types already present in the closed environment and raises
`ClassNotFoundException` for absent names. This lookup stays inside the closed
bundle and leaves class initialization to active use.

`Class.newInstance()` checks the caller's class and constructor access, then
uses the VM's ordinary class initialization, allocation and no-argument
constructor instructions. A constructor-thrown exception reaches the caller.
Arrays, interfaces, abstract classes and guest classes without a no-argument
constructor raise `InstantiationException`. Denied access raises
`IllegalAccessException`. Preparation includes accessible guest factories and
the supported bootstrap constructors for `Object`, the String classes, and
selected exceptions. Package MIDlet creation remains owned by the launcher.
The [execution test](../tests/reflective_construction_tests.rs) resumes a
reflective call suspended in class initialization in a fresh process. Active
constructor frames remain outside the checkpoint boundary.
[CLDC 1.1 Class.newInstance](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Class.html#newInstance--)

Closed bundles support explicit construction of `InstantiationException` and
`IllegalAccessException` with either no arguments or a String detail message.
Both extend `Exception` and use the shared `Throwable.getMessage()` slot.
The [execution test](../tests/checked_exception_tests.rs) restores both caught
types, their traces and the detail String identity in a fresh process.
The same fixture recovers an explicitly constructed NoClassDefFoundError
caught as Error, including the shared detail message and trace. Both Error
types support the no-argument and detail String constructors in closed
bundles. This binding leaves loader error timing unchanged.
[CLDC 1.1 NoClassDefFoundError](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/NoClassDefFoundError.html)
[CLDC 1.1 InstantiationException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/InstantiationException.html),
[CLDC 1.1 IllegalAccessException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/IllegalAccessException.html)

In a package session, `Class.getResourceAsStream` resolves relative paths
from the represented class's package and absolute paths from the suite JAR
root. Dot segments are normalized within that namespace and class file
entries are excluded. A missing entry yields `null`. The existing archive
reader bounds expansion and verifies integrity. Each open creates an
`InputStream` with its own cursor and mark. Live streams for the same entry
share immutable backing under the archive's 16 MiB per-entry and 64 MiB total
expanded-size limits. The stream supports bulk reads, skip, available and
mark/reset. Close is a no-op, preserving the behavior of the previous
memory-backed streams. Guest arrays retain their separate limits.
Scheduler runtime version 50 stores each stream's canonical package path,
length, cursor and mark. Version 52 also preserves the Canvas viewport when
both features are prepared. Restore reopens the entry from the package bound to
the session digest, verifies the length and integrity, then installs the
validated candidate. Checkpoints from resource-using programs with the old
byte-array stream binding require their original runtime. Other programs keep
their existing checkpoint version and format.

Sources are the [CLDC 1.1 Class contract](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Class.html)
and the [CLDC 1.1 InputStream contract](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStream.html).
Suite path resolution follows [MIDP Application Resource Files](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/java/lang/package-summary.html#package_description).

## Scalar Math

`java.lang.Math` binds all CLDC 1.1 numeric signatures. Integral `abs` uses
Java wrapping for the minimum `int` and `long`. Floating `min` and `max`
propagate NaN and order negative zero below positive zero. Generated NaNs
follow the VM's canonical representation. `ceil` and `floor` preserve
input NaN bits. Direct `getstatic` reads resolve immutable binary64 `E`
and `PI`.

The double-precision functions use Rust's floating-point operations.
Transcendental results may differ in their last bits across host platforms.
The [guest fixture](../tests/guest_math_tests.rs) restores integer bounds,
signed zero and the `Math` class mirror in a fresh process before exercising
the floating operations. [CLDC 1.1 Math](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Math.html)

## java.lang and reference binding dependencies

| Scope / primary API | Required behavior and current integration boundary |
| --- | --- |
| [Object](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Object.html) / [Class](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Class.html) | The local [Class binding](#class-reflection-and-suite-resources) provides type queries, closed-bundle lookup, no-argument construction and packaged resources. Additional platform constructors, static synchronization and object identity contracts still need integration. |
| [Throwable](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Throwable.html) and errors/exceptions | Closed bundles bind getMessage and toString. The checked I/O exceptions, InstantiationException and IllegalAccessException have String constructors. `printStackTrace()V` writes virtual `toString()` and the stored creation trace through the distinct guest `System.err` PrintStream; frame formatting is deterministic project policy because CLDC 1.1 leaves it implementation-dependent. An original guest test checkpoints after the first line and resumes in a fresh process. Other Throwable constructors and most error types remain absent, including guest OutOfMemoryError on host allocation exhaustion. |
| [Thread](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Thread.html) / [Runnable](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Runnable.html) | Associate VM contexts with live guest Thread identities, targets, names, priorities and lifecycle; preserve them through GC/restore. start must reject repeat starts and dispatch run virtually. Object wait/notify need ownership checks, complete monitor release/reacquisition and interrupt handling; sleep retains monitors. Private scheduler operations are prerequisites, not these guest methods. See the [concurrency contract](wp05-concurrency-contract.md). |
| [System](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/System.html) / [Runtime](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Runtime.html) | Package sessions bind currentTimeMillis through the [session clock](architecture.md#11-time-replay-and-persistent-storage). System.gc runs the VM collector. See [System properties and identity](#system-properties-and-identity) and [standard output](#printstream-and-standard-output) for the bound services. Runtime object methods, memory accounting and profile-specific exit behavior remain pending. |
| [Float](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Float.html) / [Double](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Double.html) | Scalar floating execution, [Math](#scalar-math), static Float and Double text conversion, and the four static CLDC bit conversions are bound. Float/Double wrapper object methods, including equality and hashing, remain outside the current binding. |
| [StringBuffer](#mutable-stringbuffer) | Constructors, capacity operations, append, char[] transfer, String insertion and conversion preserve UTF-16 content, per-instance ordering and independent String results. Additional primitive and object conversions and other mutations remain. |
| [Reference](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ref/Reference.html) / [WeakReference](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/ref/WeakReference.html) | CLDC 1.1 `WeakReference(Object)`, `get()` and `clear()` are bound. At each collector safepoint, only the inherited referent slot is omitted from strong tracing; a retained reference whose target is outside the strong closure is cleared before reclaimed records are removed. Other subclass fields remain strong. The referent identity is encoded and validated during checkpoint restore. `Reference` cannot be directly subclassed, while `WeakReference` remains subclassable. This baseline has no `ReferenceQueue` or enqueue API; clearing is observed at explicit `System.gc()` or collection under allocation pressure. |

This baseline declares no Object.clone/finalize, System.in, Thread name setter,
join timeout overload, sleep nanos overload, interrupt-status query, daemon or
ThreadGroup surface. It has no Throwable cause/stack-array API and no newer
Math methods merely because they exist in Java SE or maintenance candidates.
The ledger records the actual primitive-wrapper surface, including Float's
float and double constructors and Double's double constructor; it does not
import Java SE Number or primitive Class TYPE fields.

Remaining source limitations need resolution before affected behavior is claimed:
Float.toString's scientific-notation exponent sentence has inconsistent
inequalities. Its implementation interpretation is recorded above and comes
from the same-version Double contract, not a later JDK. Thread.sleep's page
documents InterruptedException but does not settle every invalid-time failure;
its signature and the private scheduler's timer checks do not establish all
guest error behavior. The truncated StringBuffer detail remains a separate
source-artifact gap beyond the array-transfer behavior cross-checked against
the older public edition. None is filled by implementation code or by a
final-CLDC certification claim.

## java.util binding dependencies

The member inventory covers ten CLDC 1.1 utility types. The Random binding
uses the seeded generator and recoverable guest state described above.

Closed bundles admit the two `Enumeration` interface methods and dispatch
them to guest implementations. `NoSuchElementException` extends
`RuntimeException` and its constructors use the shared Throwable message
field. An original fixture restores a guest cursor, a caught exhaustion
exception and its message reference in a fresh process. Collection-backed
enumerations depend on the corresponding collection bindings.
[CLDC 1.1 Enumeration](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Enumeration.html) ·
[CLDC 1.1 NoSuchElementException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/NoSuchElementException.html) ·
[Enumeration tests](../tests/enumeration_tests.rs)

### Guest Vector

Closed bundles bind all three constructors and positional access, insertion,
replacement, deletion, copying, size and capacity operations. The protected
`elementData`, `elementCount`, and `capacityIncrement` are ordinary guest
fields. The backing `Object[]` is traced by the VM and stays visible to
subclasses. Growth uses the array and object budgets. Shrinking or removing
elements clears the discarded references. The default constructor starts at
ten slots, and a zero increment doubles capacity when growth is required.

Generated methods acquire the receiver monitor and release it on ordinary
return or guest exceptions. The original fixture resumes inside a pending
insertion while the receiver monitor is held in a fresh process. It also
checks protected-field access, growth and array aliases, inserted nulls,
copied arrays and guest exceptions.

`contains`, both `indexOf` and `lastIndexOf` overloads, and
`removeElement` compare non-null keys through virtual guest `equals`.
A null key matches a null component. Backward search starts at the supplied
index, and an index at or beyond the current size raises
`IndexOutOfBoundsException`. The cursor and candidate live in the guest
frame. After a guest callback changes the current component, the search
checks the new component before returning its index or removing it.
The search fixture exercises explicit bounds, lock release on a guest
exception, and fresh-process restore with a guest equality callback active.
`elements()` creates independent, live cursors that retain their Vector
through collection. Each read observes the current backing storage at the
cursor's position. It can return null, and exhaustion raises
`NoSuchElementException`. The cursor and its source are ordinary guest heap
fields, so they survive fresh-process restore. Vector text conversion remains
open.
[CLDC 1.1 Vector](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Vector.html)
· [Storage fixture](../tests/vector_guest.rs) � [Search fixture](../tests/vector_search_guest.rs)
� [Enumeration fixture](../tests/vector_enumeration_guest.rs)


### Guest Stack

Stack inherits Vector's guest-visible storage and binds its constructor,
`empty`, `peek`, `pop`, `push` and `search`. Searches use the inherited
backward search and return the one-based distance from the top. Push uses
virtual `addElement` and returns the supplied reference, including null.
Empty peek and pop raise `EmptyStackException`, whose zero-argument
constructor initializes a null detail message. An original fixture exercises
a subclass override and resumes a search after fresh-process restore while
the Stack and its nested Vector call hold the same monitor.

[CLDC 1.1 Stack](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Stack.html)
� [CLDC 1.1 EmptyStackException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/EmptyStackException.html)
� [Stack fixture](../tests/stack_guest.rs)

| Scope / primary API | Required integration and limits |
| --- | --- |
| [Vector](#guest-vector) | Complete text conversion. Stack inherits this remaining Vector method. |
| [Hashtable](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Hashtable.html) | Closed bundles bind both constructors, key lookup and mutation, `size`, `isEmpty`, `clear`, and protected `rehash`. The VM stores buckets and entries in guest arrays. An [original fixture](../tests/hashtable_guest.rs) verifies guest hash/equality dispatch, reentrant mutation, a rehash override, and fresh-process continuation during equality. Value lookup, `keys`, `elements`, and `toString` remain open. |
| [Calendar](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Calendar.html) | Supply a concrete implementation of the abstract field conversions. Its protected fields[] and isSet[] require guest int[] and boolean[] identities, alongside time and time-zone state. The existing byte[] representation does not supply boolean[]. Index validation and conversion/normalization rules need executable proof. |
| [Date](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Date.html) / [TimeZone](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/TimeZone.html) | Share VM-controlled epoch time with System and define default zone behavior. TimeZone's API requires GMT as minimum support and permits unknown IDs to fall back to GMT; do not assume a complete host zone database. getAvailableIDs returns String[], requiring reference arrays. Offset/daylight behavior and Date text formatting need version-correct contracts. |

These pages do not establish all synchronization and mutation-during-enumeration
behavior merely by resembling later Vector/Hashtable APIs. Resolve those
contracts before a concurrent binding claim. Vector's single-capacity constructor
page does not document the same negative-capacity failure stated for its
capacity/increment constructor; that missing case is not filled from Java SE.
The ledger does not add List, Map, Collection, Iterator, Dictionary or newer
calendar/collection members. No util backend, clock source, locale or time-zone
implementation is added by this inventory.

## Generic Connection Framework binding dependencies

The ten baseline [javax.microedition.io types](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/package-summary.html)
contribute 38 declarations. Most remain missing backend and guest bindings.
An experimental MIDP 2.0 HTTP GET subset binds Connector and the stream/content
interfaces it needs; this does not complete the CLDC GCF inventory. Datagram
inherits DataInput/DataOutput; stream interfaces inherit their parent connection
members. Those inherited declarations are not duplicated.

| Scope / primary API | Required integration and limits |
| --- | --- |
| [Connector](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/Connector.html) | The experimental MIDP HTTP slice accepts bounded absolute ASCII `http://` URLs with DNS or bracketed IPv6 hosts, in READ or READ_WRITE mode, and creates a checkpointable guest identity. A request is issued only through an explicitly attached synchronous host adapter; no adapter means denial. The adapter receives a fixed 10-second deadline and 1 MiB body limit. Other GCF protocols, convenience stream methods, and full protocol permission handling remain unsupported. |
| [Datagram](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/Datagram.html) / [DatagramConnection](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/DatagramConnection.html) | Model byte[] data, offsets, length, address and data-input/output cursor with bounded validation and documented sharing/copy behavior. Concrete protocol/address syntax is profile-defined; declaration availability does not implement any transport. Inherited DataInput/DataOutput contracts, including data UTF, still apply. |
| [InputConnection](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/InputConnection.html) / [OutputConnection](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/OutputConnection.html) / [ContentConnection](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/ContentConnection.html) | The HTTP slice buffers a bounded response body and checkpoints its guest input stream and cursor. It supports status code/message, URL components, GET, body length, and input-stream reads. Only the `GET`, `HEAD`, `POST` string constants and `HTTP_OK` status constant are bound. Calls for request properties, response headers/dates, content type/encoding, and output streams are rejected during preparation; no synthetic header or content metadata is returned. Other request methods are outside this slice. The stream/content binding remains incomplete outside that slice. |
| [StreamConnectionNotifier](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/StreamConnectionNotifier.html) / [Connection](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/javax/microedition/io/Connection.html) | acceptAndOpen and receive can block. Stream/send/close operations can produce external effects. Define suspension, partial transfer, cancellation/timeout and host recovery/replay before claiming checkpoint continuation. Native connections/OS descriptors are not durable guest identities. |

The baseline Connector page already documents SecurityException for prohibited
handler access. That does not add the permission classes proposed in the
1.1.1 maintenance record or settle the final maintenance mechanism. Checked
clauses name IOException; subclasses such as ConnectionNotFoundException and
unchecked security failures do not contradict that declaration. Protocol
support and access rights require their own applicable profile/host contracts.
This experimental MIDP 2.0 slice follows the public [HttpConnection API](https://docs.oracle.com/javame/config/cldc/ref-impl/midp2.0/jsr118/javax/microedition/io/HttpConnection.html)
for its selected methods; the host adapter's opt-in is project policy, not the
MIDP suite permission system. It does not add SocketConnection, file APIs, or a
1.1.1 permission surface to the CLDC 1.1 inventory.
