# CLDC 1.1 library surface and runtime coverage

This page records the baseline API type identities and the current runtime
boundary. It is not a CLDC conformance claim. API member signatures are **not
yet inventoried exhaustively**: 23 targeted primary API pages have been
reviewed member by member; the other 58 baseline types remain unreviewed at that
level. See the rights and revision notes below.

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

The class-name inventory above is not a substitute for per-type declarations.
The supporting [member inventory](cldc-library-members.tsv) records the
declared public/protected fields, constructors and methods of the 23
CLDC 1.1 primary pages below, with JVM descriptors, declared throws clauses,
constant values where present, and distinct backend/guest statuses. Inherited
members are excluded. There are 291 declaration entries, not 291 supported
guest APIs. All 23 types currently lack guest bindings. `backend=none`
means no dedicated backend; other backend labels describe only the relevant
calculation/content helper, with object allocation, dispatch, null checks and
exception mapping still pending. The access column records visibility/static
and observed final/abstract declarations, not every class-file flag. The
applicable monitor requirements for Random and IO are discussed below.

| Reviewed CLDC 1.1 primary page | Fields | Constructors | Methods |
| --- | ---: | ---: | ---: |
| [Character](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Character.html) | 4 | 1 | 10 |
| [Integer](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Integer.html) | 2 | 1 | 18 |
| [Long](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/Long.html) | 2 | 1 | 10 |
| [String](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html) | 0 | 9 | 38 |
| [Random](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/util/Random.html) | 0 | 2 | 7 |

The complete baseline `java.io` type set contributes 186 additional declared
members. This includes its two data interfaces, eleven stream/reader/writer
classes, and five exception classes; every entry has `backend=none` and
`guest=missing`. Checked throws clauses reflect declarations; the separate
error contracts may name subclasses such as EOFException.

| Reviewed CLDC 1.1 primary page | Fields | Constructors | Methods |
| --- | ---: | ---: | ---: |
| [ByteArrayInputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/ByteArrayInputStream.html) | 4 | 2 | 8 |
| [ByteArrayOutputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/ByteArrayOutputStream.html) | 2 | 2 | 7 |
| [DataInput](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataInput.html) | 0 | 0 | 14 |
| [DataInputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataInputStream.html) | 1 | 1 | 24 |
| [DataOutput](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataOutput.html) | 0 | 0 | 13 |
| [DataOutputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/DataOutputStream.html) | 1 | 1 | 14 |
| [EOFException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/EOFException.html) | 0 | 2 | 0 |
| [IOException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/IOException.html) | 0 | 2 | 0 |
| [InputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStream.html) | 0 | 1 | 9 |
| [InputStreamReader](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InputStreamReader.html) | 0 | 2 | 8 |
| [InterruptedIOException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/InterruptedIOException.html) | 1 | 2 | 0 |
| [OutputStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/OutputStream.html) | 0 | 1 | 5 |
| [OutputStreamWriter](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/OutputStreamWriter.html) | 0 | 2 | 5 |
| [PrintStream](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/PrintStream.html) | 0 | 1 | 25 |
| [Reader](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/Reader.html) | 1 | 2 | 9 |
| [UTFDataFormatException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/UTFDataFormatException.html) | 0 | 2 | 0 |
| [UnsupportedEncodingException](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/UnsupportedEncodingException.html) | 0 | 2 | 0 |
| [Writer](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/io/Writer.html) | 1 | 2 | 7 |

The [CLDC 1.1 constant-values page](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/constant-values.html)
provides the eight field values. These are original interface-fact records,
not reproduced API descriptions or implementation code. Targeted page review
does not authenticate the final CLDC VM clauses or create distribution rights.
No exhaustive member list for the remaining baseline types is claimed.
In particular, member details taken from the separately reviewed local
Javadoc artifact would be CLDC **1.1.1**, not the requested 1.1 baseline.
The Oracle-hosted 1.1 pages point to site License Terms; the legacy
link currently redirects to Oracle's general Java page. Oracle's current
[Terms of Use](https://www.oracle.com/legal/terms/) place restrictions on
redistributing site materials and automated retrieval. No automated crawl or
gated JSR download was used. Completing the member-by-member baseline requires
an applicable source and use basis for the remaining types. Do not infer that the
public-interface exception in the repository guidance resolves external
access or reuse terms.

The separately reviewed November 2007 Javadoc artifact identifies its
own pages as CLDC 1.1.1 and includes an associated
JSR 139 1.1.1 license notice. That notice distinguishes evaluation from
distribution of a compliant implementation, with full-functionality,
namespace, and TCK conditions. This partial VM cannot assume it qualifies for
that distribution grant. The archive is useful only as version-labelled API
identity evidence; it does not establish the baseline 1.1 signatures, final
1.1.1 clause wording, or rights clearance. See [licensing and provenance](licensing-and-provenance.md)
and [Issue #30](https://github.com/H3nb/J2ME-VM/issues/30).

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
  to the VM's array-copy operation. That single intrinsic does not implement
  the rest of `System`.
- The represented primitive arrays are only `int[]` and `byte[]`; this is not
  the full CLDC array/class behavior. String constants are rejected by the
  bounded `ldc` path. No CLDC `String` or `StringBuffer` guest method binding
  is present in `execution.rs` or its execution submodules.
- `java.io` and `javax.microedition.io` have no class-library bindings. The
  project-specific `SessionServices`, `PackageStreams`, `SessionClock`, and
  `SessionHost` calls are private probe hooks, not Generic Connection Framework
  implementations.
- Separate MIDP/UI experiments recognize bounded `Image`, `Graphics`,
  `Display`, `Displayable`, and `Canvas` signatures. Their
  [owning contract](graphics-lcdui-contract.md) records that partial surface;
  it does not add these types to the CLDC 1.1 baseline.

Within the baseline above, the executable guest library surface is exactly
the six constructors `Object.<init>()V`, `Throwable.<init>()V`,
`Exception.<init>()V`, `RuntimeException.<init>()V`,
`NullPointerException.<init>()V`, `IllegalMonitorStateException.<init>()V`,
and the intrinsic
`System.arraycopy(Ljava/lang/Object;ILjava/lang/Object;II)V` restricted to
the available int[]/byte[] kinds. The remaining declared baseline members
have no guest bindings. `IndexOutOfBoundsException`,
`ArrayIndexOutOfBoundsException`, `NegativeArraySizeException`,
`ArrayStoreException`, `IllegalArgumentException`, `ArithmeticException`,
and `ClassCastException` have bootstrap identities/error roles without
callable library constructors. Monitor bytecodes and the private scheduler
do not establish the Object wait/notify or Java Thread APIs.

The useful core dependency order for further library work is: stable object and
class identities; strings and modified-UTF handling; exceptions and error
objects; the primitive and reference-array rules needed by signatures; then
linking/initialization and the selected library methods. Completing the baseline
also requires numeric wrappers/`Math`, threads, collections/date-time, streams,
and the Generic Connection Framework. API identity alone does not imply runtime
support.

## Local UTF-16 String backend

[`class_library::string`](../src/class_library/string.rs) is an independently
authored Rust backend, **not a guest String binding**. Its primary API source is
the Oracle-hosted [CLDC 1.1 String member contracts](https://docs.oracle.com/javame/config/cldc/ref-impl/cldc1.1/jsr139/java/lang/String.html).
Modified UTF-8 decoding follows
[JVMS Second Edition §4.4.7](https://docs.oracle.com/javase/specs/jvms/se6/html/ClassFile.doc.html#7963).
The [historical JVMS notice](https://docs.oracle.com/javase/specs/jvms/se6/html/Copyright.doc.html)
and [CLDC 1.1 final terms](https://download.oracle.com/otndocs/jcp/7247-j2me_cldc-1.1-fr-spec-oth-JSpec/7247-j2me_cldc-1.1-fr-spec-oth-JSpec-license.html)
were inspected; the existing implementation-use/publication gate remains open.
No specification archive, implementation source, SDK runtime, or external test
suite supplies the implementation. No third-party artifact is redistributed.

| Backend operation | Implemented observable contract | Remaining guest dependency |
| --- | --- | --- |
| `from_units`, `from_units_range`, `as_units` | Copies/borrows exact u16 units, preserving NUL and unpaired surrogates | String/char[] heap payloads and constructors |
| `from_modified_utf8` | Decodes 1–3-byte units and encoded NUL; rejects raw NUL, other overlong forms, bad/truncated continuations and 4-byte UTF-8 | `ldc` String preparation/interning; parser admission is unchanged |
| `length`, `char_at`, equality, `compare_to`, `hash_code` | UTF-16 unit length/indexing, exact unsigned-unit/length difference, wrapping Java int polynomial hash | Typed receiver/reference bindings, equals type/null handling |
| `get_chars`, `substring` | Complete range checks before copying/allocation; failed getChars leaves destination unchanged | char[] and Java exception mapping |
| `starts_with`, `ends_with`, character search | Unit-based matching, signed from-index rules, no supplementary-codepoint substitution | Null checks and method dispatch |
| `index_of` | Linear-time substring search with bounded fallible prefix workspace; the start is clamped to [0,length] | Resolve the empty-needle wording conflict below before full guest binding |
| `concat`, `replace`, `trim` | Distinguishes return-receiver from new-payload outcomes; trim removes only units <= U+0020 | Atomic guest allocation and return identity |

The String API's `indexOf(String,int)` prose both describes the earliest
matching startsWith position and says an out-of-range start is clamped to the
length, followed by a blanket -1 statement. For an empty needle those statements
conflict. This backend explicitly returns the clamped index for an empty needle;
that chosen helper behavior is tested, not asserted as a resolved CLDC guest
requirement. The affected guest contract remains pending version-specific
evidence. No current-JDK implementation or later API resolves it here.

Each backend string is capped at 1,048,576 units as **local host policy**;
constructors and transformation buffers reserve fallibly. Search workspace is
at most one usize per needle unit. `StringError::IndexOutOfBounds` is a backend
range result; limit/allocation/encoding failures are explicit backend errors,
not fabricated Java exceptions. The caller must decide Java error mapping and
account for aggregate heap payload before committing an instruction. The
backend implements neither aggregate heap budgets nor guest OutOfMemoryError.

Integration requires a protected bootstrap String identity and descriptors,
pure method/constructor dispatch, literal interning with VM-owned references,
and String payload roots/GC. `StringChange::Unchanged` returns the receiver;
`New` requires an independently allocated String identity. Storage contains
no heap slot, host pointer, thread, handle, or external resource. A future
codec must bound and validate its unit count and bytes before replacing state;
String serialization/restore is not implemented by this increment. Character
case conversion, byte encodings and StringBuffer remain
absent. The original Rust [backend tests](../tests/string_backend_tests.rs)
exercise the listed behavior without claiming guest API execution or CLDC
conformance.

## Local integral formatting backend

[`class_library::integral`](../src/class_library/integral.rs) implements the
String-producing calculations for the CLDC 1.1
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

The original helper uses at most 65 stack UTF-16 units and then the String
backend's fallible allocation. It introduces no crate or host resource. The
[original Rust tests](../tests/integral_backend_tests.rs) check boundary
magnitudes, radices, invalid-radix fallback and signed/unsigned distinctions.
These are **backend-only** operations: guest Integer/Long objects and bindings,
String.valueOf bindings, parsing, Character.digit, floating-point formatting
and wrapper conversions are still absent. The same source/rights and
publication limitations apply as above.

## Local seeded Random integral backend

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

This is **backend-only**. The direct consumer is a future seeded Random guest
binding after heap payload ownership and codec integration. Core bindings
must supply the relevant guest monitor semantics: the prescribed setSeed/next
primitives synchronize on the generator, while Rust exclusive borrowing is
not Java monitor ownership. Subclass virtual next/setSeed dispatch remains
unsupported. The zero-argument constructor still needs the VM-controlled time
policy; no OS clock or entropy is consulted. Bounded nextInt, protected next
admission, float/double output and guest exception behavior are absent. No
speculative retry/continuation protocol is introduced for the rejection loop.

## java.io stream binding dependencies

The linked CLDC 1.1 API pages above own these library observations. Current core
support is bounded by the [execution contract](wp02-execution-contract.md) and
[host contract](wp04-host-feasibility-contract.md); no java.io binding is added
by this inventory.

| Library scope | Required integration before guest support |
| --- | --- |
| Byte-array streams | Trace the original BAIS byte[] reference without copying it. Keep protected buf/count/pos/mark consistent with guest-visible fields. BAOS growth and toByteArray need bounded allocation with correct distinct array identities; protected buf/count cannot be replaced by unrelated hidden Rust state for subclasses. |
| Primitive data IO | Preserve big-endian widths and signed/unsigned results: InputStream.read is 0..255 or -1, while readByte returns a signed byte. Generic B/S/C/Z method descriptors and normalization are absent from the current I/J/reference subset; existing byte[] operations or LCDUI-specific booleans do not supply them. DataOutput.writeByte/writeShort/writeChar take int parameters. Float/double methods additionally need F/D values and the specified Float/Double bit-conversion contracts. |
| Data stream wrappers and interfaces | Register the direct InputStream/OutputStream superclass identities, DataInput/DataOutput interfaces and protected in/out references. Delegate to virtual underlying stream methods, including interface dispatch for static DataInputStream.readUTF(DataInput); private package-stream probe calls are not substitutes. |
| Character streams | Add char[] and String bindings, protected Reader/Writer constructors, and a GC-traced lock reference. The custom lock object, not necessarily the stream receiver, governs guest synchronization. Named/default encodings need a version-correct encoding contract and VM policy; Rust UTF-8 decoding or a host default charset is not an established choice. |
| IO exceptions | Add IOException under Exception, with EOFException, InterruptedIOException, UnsupportedEncodingException and UTFDataFormatException beneath it. Bind constructors/messages and catch matching; InterruptedIOException.bytesTransferred is mutable guest state. Do not turn host service rejection into a guessed Java exception. |
| PrintStream | Preserve its error flag and protected setError. Its IOExceptions are recorded rather than propagated, and checkError flushes before returning status. Default encoding, String.valueOf/virtual toString and the line.separator property are dependencies; float/double overloads remain blocked by their numeric prerequisites. Its only constructor takes OutputStream and does not enable automatic flushing. |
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

Consequently, the strict class-file JavaString::from_modified_utf8 helper is
not an interchangeable DataInput.readUTF decoder. Conversely, stream decoding
must not relax class-file admission. Invalid/truncated character groups within
the declared record produce UTFDataFormatException; an underlying EOF before
the declared bytes arrive produces EOFException. Exact binding/error timing
still needs executable guest proof. The version-specific final-text and rights
gaps above remain open; no stream decoder is implemented here.

### Source conflicts and bounded next step

Keep these CLDC 1.1 API ambiguities visible before binding the affected cases:

- BAIS.reset describes using the marked position but also states that pos becomes
  zero, despite mark allowing another position. Its read(byte[],off,len)
  paragraph returns -1 at EOF before discussing a zero-length request, unlike
  InputStream's explicit zero-length rule. The offset constructor's count/range
  wording also needs final-version confirmation before invalid-range timing is
  assigned. BAOS.close says output cannot resume after closing; the primary
  page does not establish a no-op close policy for this implementation.
- DataOutput.writeLong contains a four-byte prose claim beside an eight-byte
  expression; DataOutputStream.writeLong explicitly specifies eight bytes.
  DataOutputStream's writeUTF summary says UTF-8, while the interface specifies
  modified UTF-8. DataOutput's UTFDataFormatError spelling is inconsistent with
  the actual UTFDataFormatException type; the declared throws clause is
  IOException. These wording defects do not add a new API type or method.

The declared-member set does not add Java SE FilterInputStream/FilterOutputStream,
DataInput.readLine, DataOutput.writeBytes, DataOutputStream.written/size, encoding
getters or newer print/append overloads. Inherited write(byte[]) is not a
DataOutputStream declaration.

After the allocator/GC/codec contract is implemented, a small byte-array-only
vertical slice is a useful next consumer: original guest construction,
unsigned reads or output writes, alias/copy identity, bounded state and
cross-process restore. Its accepted method set should exclude the unresolved
cases and encoding/host effects until their contracts and proof are ready.
